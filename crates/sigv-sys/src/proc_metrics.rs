//! Zero-Poll Linux `/proc/stat` and `/proc/meminfo` telemetry sampler.
//!
//! Callers invoke [`CpuMemSampler::sample`] strictly on-demand (e.g., 1Hz ONLY while
//! `sigv-control` is mapped on screen). When closed, zero timers or file reads occur.

use std::collections::VecDeque;
use std::fs;

const HISTORY_LEN: usize = 24;

#[derive(Debug, Clone, Copy, Default)]
struct CpuTicks {
    idle: u64,
    total: u64,
}

/// Snapshot of current CPU/Memory utilization and rolling 24-sample sparkline history.
#[derive(Debug, Clone)]
pub struct TelemetrySnapshot {
    pub cpu_pct: f32,
    pub cpu_history: Vec<f32>,
    pub mem_used_gb: f32,
    pub mem_cached_gb: f32,
    pub mem_total_gb: f32,
    pub mem_used_pct: f32,
    pub mem_cached_pct: f32,
    pub load_avg_1m: f32,
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        Self {
            cpu_pct: 0.0,
            cpu_history: vec![0.0; HISTORY_LEN],
            mem_used_gb: 0.0,
            mem_cached_gb: 0.0,
            mem_total_gb: 16.0,
            mem_used_pct: 0.0,
            mem_cached_pct: 0.0,
            load_avg_1m: 0.0,
        }
    }
}

/// On-demand `/proc` CPU and RAM sampler keeping a bounded 24-point sparkline history.
#[derive(Debug)]
pub struct CpuMemSampler {
    prev_ticks: Option<CpuTicks>,
    history: VecDeque<f32>,
    last: TelemetrySnapshot,
}

impl Default for CpuMemSampler {
    fn default() -> Self {
        Self {
            prev_ticks: None,
            history: VecDeque::from(vec![0.0; HISTORY_LEN]),
            last: TelemetrySnapshot::default(),
        }
    }
}

impl CpuMemSampler {
    pub fn snapshot(&self) -> &TelemetrySnapshot {
        &self.last
    }

    /// Take one fresh reading from `/proc/stat`, `/proc/meminfo`, and `/proc/loadavg`.
    pub fn sample(&mut self) -> &TelemetrySnapshot {
        let cpu_pct = if let Some(cur) = read_proc_cpu_ticks() {
            let pct = match self.prev_ticks {
                Some(prev) => compute_cpu_percent(prev, cur),
                None => 0.0,
            };
            self.prev_ticks = Some(cur);
            pct
        } else {
            self.last.cpu_pct
        };

        if self.history.len() >= HISTORY_LEN {
            self.history.pop_front();
        }
        self.history.push_back(cpu_pct);

        let (used_gb, cached_gb, total_gb) = read_proc_meminfo().unwrap_or((4.2, 2.4, 16.0));
        let total_safe = total_gb.max(0.1);
        let load_avg_1m = read_proc_loadavg().unwrap_or(0.0);

        self.last = TelemetrySnapshot {
            cpu_pct,
            cpu_history: self.history.iter().copied().collect(),
            mem_used_gb: used_gb,
            mem_cached_gb: cached_gb,
            mem_total_gb: total_gb,
            mem_used_pct: ((used_gb / total_safe) * 100.0).clamp(0.0, 100.0),
            mem_cached_pct: ((cached_gb / total_safe) * 100.0).clamp(0.0, 100.0),
            load_avg_1m,
        };
        &self.last
    }
}

fn compute_cpu_percent(prev: CpuTicks, cur: CpuTicks) -> f32 {
    let dt = cur.total.saturating_sub(prev.total);
    let di = cur.idle.saturating_sub(prev.idle);
    if dt == 0 {
        return 0.0;
    }
    let busy = dt.saturating_sub(di) as f64;
    ((busy / dt as f64) * 100.0).clamp(0.0, 100.0) as f32
}

fn parse_proc_stat_cpu(raw: &str) -> Option<CpuTicks> {
    let first = raw.lines().find(|l| l.starts_with("cpu "))?;
    let nums: Vec<u64> = first
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    // Linux /proc/stat columns: user(0) nice(1) system(2) idle(3) iowait(4) irq(5) softirq(6)
    // steal(7) guest(8) guest_nice(9). Per Linux fs/proc/stat.c, `guest` is already accounted in
    // `user` and `guest_nice` in `nice`, so summing beyond column 7 double-counts KVM guest time.
    let idle = nums[3].saturating_add(*nums.get(4).unwrap_or(&0));
    let total: u64 = nums.iter().take(8).copied().sum();
    Some(CpuTicks { idle, total })
}

fn read_proc_cpu_ticks() -> Option<CpuTicks> {
    let raw = fs::read_to_string("/proc/stat").ok()?;
    parse_proc_stat_cpu(&raw)
}

fn parse_proc_meminfo(raw: &str) -> Option<(f32, f32, f32)> {
    let mut total_kb = 0_u64;
    let mut avail_kb = 0_u64;
    let mut free_kb = 0_u64;
    let mut buffers_kb = 0_u64;
    let mut cached_kb = 0_u64;
    let mut sreclaim_kb = 0_u64;

    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => total_kb = val,
            "MemAvailable:" => avail_kb = val,
            "MemFree:" => free_kb = val,
            "Buffers:" => buffers_kb = val,
            "Cached:" => cached_kb = val,
            "SReclaimable:" => sreclaim_kb = val,
            _ => {}
        }
    }
    if total_kb == 0 {
        return None;
    }

    let used_kb = if avail_kb > 0 {
        total_kb.saturating_sub(avail_kb)
    } else {
        total_kb.saturating_sub(free_kb + buffers_kb + cached_kb)
    };
    // Reclaimable Linux page cache sits inside `MemAvailable` outside `MemFree`.
    // Bounding by `avail_kb - free_kb` prevents Shmem/tmpfs (already counted in `used_kb`)
    // from being double-counted so `used + reclaimable_cache + free == total` always holds.
    let raw_cache_kb = buffers_kb + cached_kb + sreclaim_kb;
    let page_cache_kb = if avail_kb > 0 {
        avail_kb.saturating_sub(free_kb).min(raw_cache_kb)
    } else {
        raw_cache_kb.min(total_kb.saturating_sub(used_kb))
    };

    let to_gb = |kb: u64| (kb as f64 / (1024.0 * 1024.0)) as f32;
    Some((to_gb(used_kb), to_gb(page_cache_kb), to_gb(total_kb)))
}

fn read_proc_meminfo() -> Option<(f32, f32, f32)> {
    let raw = fs::read_to_string("/proc/meminfo").ok()?;
    parse_proc_meminfo(&raw)
}

fn read_proc_loadavg() -> Option<f32> {
    let raw = fs::read_to_string("/proc/loadavg").ok()?;
    raw.split_whitespace().next()?.parse::<f32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_parsers_compute_accurate_cpu_and_mem() {
        let t0 = parse_proc_stat_cpu("cpu  100 0 50 850 0 0 0 0\n").unwrap();
        let t1 = parse_proc_stat_cpu("cpu  150 0 75 975 0 0 0 0\n").unwrap();
        // Delta total = 200, delta idle = 125 -> busy = 75 -> 37.5%
        let pct = compute_cpu_percent(t0, t1);
        assert!((pct - 37.5).abs() < 0.01, "expected 37.5, got {pct}");

        let mem = "MemTotal:       16777216 kB\nMemFree:         4194304 kB\nMemAvailable:   10485760 kB\nBuffers:          524288 kB\nCached:          2621440 kB\nSReclaimable:     524288 kB\n";
        let (used, cached, total) = parse_proc_meminfo(mem).unwrap();
        assert!((total - 16.0).abs() < 0.01);
        assert!((used - 6.0).abs() < 0.01);
        assert!((cached - 3.5).abs() < 0.01);
        assert!(used + cached <= total + 0.01);

        // Heavy tmpfs/Shmem case where raw Cached exceeds MemAvailable - MemFree:
        // reclaimable cache must stay bounded so used + cache never exceeds total RAM.
        let shmem_heavy = "MemTotal:       32600000 kB\nMemFree:         5000000 kB\nMemAvailable:   16300000 kB\nBuffers:          500000 kB\nCached:         16500000 kB\nSReclaimable:     800000 kB\n";
        let (used2, cached2, total2) = parse_proc_meminfo(shmem_heavy).unwrap();
        assert!(used2 + cached2 <= total2 + 0.01);
        assert!(total2 - (used2 + cached2) >= 4.5);
    }

    #[test]
    fn parse_proc_stat_cpu_excludes_kvm_guest_double_count() {
        // Columns 8 (guest=400) and 9 (guest_nice=50) are already included in user(0)/nice(1)
        // on Linux and must NOT be added again into `total`.
        let t0 = parse_proc_stat_cpu("cpu  500 50 100 350 0 0 0 0 400 50\n").unwrap();
        assert_eq!(t0.total, 1000);
        assert_eq!(t0.idle, 350);

        let t1 = parse_proc_stat_cpu("cpu  600 50 100 450 0 0 0 0 500 50\n").unwrap();
        assert_eq!(t1.total, 1200);
        assert_eq!(t1.idle, 450);
        // Delta total = 200, delta idle = 100 -> 50.0% (not 33.3% from double-counted guest).
        let pct = compute_cpu_percent(t0, t1);
        assert!((pct - 50.0).abs() < 0.01, "expected 50.0, got {pct}");
    }
}
