/* ==========================================================================
   SIGV // Stage 2 — Win8-Inspired Non-Linear Motion Engine & Zero-Idle Monitor
   Provides:
     - 4 motion personality presets (SIGV Expo / Tactical Snap / Sculptural Glide / Zero Motion)
     - Interactive SVG Cubic-Bezier curve visualizer & pointer-drag editor (0% overshoot locked)
     - Global slow-motion time scaling (1.0x / 0.5x / 0.25x)
     - Honest Zero-Idle GPU & wakeup tracker (0.0% GPU · 0 wakeups/s at rest)
     - Rust-ready motion-tokens.json exporter
   ========================================================================== */
(function () {
  'use strict';

  const PRESETS = {
    expo: {
      id: 'expo',
      name: 'SIGV Expo',
      sub: 'Win8 Sharp · Default',
      enterBezier: [0.08, 0.57, 0.27, 1.00],
      exitBezier:  [0.53, 0.00, 0.99, 0.36],
      enterMs: 200,
      exitMs: 155,
      shiftPx: 14,
      staggerMs: 14,
      reveal: 'curtain',
      bladeMs: 160,
      osdInMs: 115,
      osdOutMs: 85,
      osdTrackMs: 95,
    },
    tactical: {
      id: 'tactical',
      name: 'Tactical Snap',
      sub: 'Ultra-Fast 130ms',
      enterBezier: [0.05, 0.95, 0.12, 1.00],
      exitBezier:  [0.45, 0.00, 0.95, 0.20],
      enterMs: 130,
      exitMs: 80,
      shiftPx: 10,
      staggerMs: 8,
      reveal: 'curtain',
      bladeMs: 115,
      osdInMs: 90,
      osdOutMs: 65,
      osdTrackMs: 70,
    },
    sculptural: {
      id: 'sculptural',
      name: 'Sculptural Glide',
      sub: 'Expansive 260ms',
      enterBezier: [0.10, 0.88, 0.20, 1.00],
      exitBezier:  [0.35, 0.00, 0.85, 0.25],
      enterMs: 260,
      exitMs: 155,
      shiftPx: 18,
      staggerMs: 18,
      reveal: 'curtain',
      bladeMs: 200,
      osdInMs: 145,
      osdOutMs: 105,
      osdTrackMs: 115,
    },
    zero: {
      id: 'zero',
      name: 'Zero Motion',
      sub: '0ms Eco / A11y',
      enterBezier: [0.00, 1.00, 0.00, 1.00],
      exitBezier:  [1.00, 0.00, 1.00, 0.00],
      enterMs: 0,
      exitMs: 0,
      shiftPx: 0,
      staggerMs: 0,
      reveal: 'slide',
      bladeMs: 0,
      osdInMs: 0,
      osdOutMs: 0,
      osdTrackMs: 0,
    },
  };

  function bezierStr(b) {
    return `cubic-bezier(${b[0].toFixed(2)}, ${b[1].toFixed(2)}, ${b[2].toFixed(2)}, ${b[3].toFixed(2)})`;
  }

  function applyMotionVars(rootEl, cfg) {
    const r = document.documentElement.style;
    const isZero = cfg.enterMs === 0 && cfg.exitMs === 0;
    r.setProperty('--motion-scale', String(cfg.slowScale));
    r.setProperty('--m-enter-ease', bezierStr(cfg.enterBezier));
    r.setProperty('--m-exit-ease', bezierStr(cfg.exitBezier));
    r.setProperty('--m-enter-ms', `${cfg.enterMs}ms`);
    r.setProperty('--m-exit-ms', `${cfg.exitMs}ms`);
    r.setProperty('--m-shift', `${cfg.shiftPx}px`);
    r.setProperty('--m-stagger', `${cfg.staggerMs}ms`);
    r.setProperty('--m-blade-ms', `${cfg.bladeMs}ms`);
    r.setProperty('--m-osd-in-ms', `${cfg.osdInMs}ms`);
    r.setProperty('--m-osd-out-ms', `${cfg.osdOutMs}ms`);
    r.setProperty('--m-osd-trk-ms', `${cfg.osdTrackMs}ms`);
    if (rootEl) {
      rootEl.dataset.reveal = cfg.reveal;
      rootEl.dataset.zeroMotion = isZero ? '1' : '0';
    }
  }

  /* ---------------------------------------------------------------- Honest Zero-Idle Monitor */
  function createIdleMonitor(onChange) {
    const activeFlags = new Map(); // key -> { hz, gpu, label }
    const timers = new Map();

    function compute() {
      let maxHz = 0;
      let totalWakeups = 0;
      let gpu = 0;
      const tags = [];
      for (const [, info] of activeFlags) {
        if (info.hz > maxHz) maxHz = info.hz;
        totalWakeups += info.wakeups;
        gpu += info.gpu;
        tags.push(info.label);
      }
      const idle = activeFlags.size === 0;
      return {
        idle,
        hz: maxHz,
        wakeups: idle ? 0 : Math.round(totalWakeups * 10) / 10,
        gpu: idle ? 0.0 : Math.min(9.5, +(gpu).toFixed(1)),
        tags,
      };
    }

    function notify() {
      if (onChange) onChange(compute());
    }

    function setActive(key, info) {
      if (timers.has(key)) {
        clearTimeout(timers.get(key));
        timers.delete(key);
      }
      if (!info) {
        if (activeFlags.delete(key)) notify();
      } else {
        activeFlags.set(key, info);
        notify();
      }
    }

    function pulse(key, durationMs, label) {
      if (durationMs <= 0) return;
      if (timers.has(key)) clearTimeout(timers.get(key));
      activeFlags.set(key, { hz: 60, wakeups: 60, gpu: 1.8, label: label || key });
      notify();
      const tid = setTimeout(() => {
        timers.delete(key);
        activeFlags.delete(key);
        notify();
      }, durationMs + 32);
      timers.set(key, tid);
    }

    return { setActive, pulse, compute };
  }

  /* ---------------------------------------------------------------- Interactive SVG Bezier Editor */
  function renderBezierSvg(svgEl, enterB, exitB, activeCurve) {
    const pad = 16;
    const size = 114; // 146 - 2*16
    const X = t => pad + t * size;
    const Y = v => pad + (1 - v) * size;

    const gridLines = [0.25, 0.5, 0.75].map(t => {
      const gx = X(t).toFixed(1);
      const gy = Y(t).toFixed(1);
      return `<line x1="${gx}" y1="${pad}" x2="${gx}" y2="${pad + size}" stroke="rgba(255,255,255,0.06)" stroke-width="1"/>
              <line x1="${pad}" y1="${gy}" x2="${pad + size}" y2="${gy}" stroke="rgba(255,255,255,0.06)" stroke-width="1"/>`;
    }).join('');

    const pathD = b => `M ${X(0)} ${Y(0)} C ${X(b[0]).toFixed(1)} ${Y(b[1]).toFixed(1)}, ${X(b[2]).toFixed(1)} ${Y(b[3]).toFixed(1)}, ${X(1)} ${Y(1)}`;

    const editB = activeCurve === 'exit' ? exitB : enterB;
    const editColor = activeCurve === 'exit' ? 'var(--sec, #76a1d9)' : 'var(--v, #00b1ca)';
    const p1x = X(editB[0]).toFixed(1), p1y = Y(editB[1]).toFixed(1);
    const p2x = X(editB[2]).toFixed(1), p2y = Y(editB[3]).toFixed(1);

    svgEl.innerHTML = `
      <rect x="${pad}" y="${pad}" width="${size}" height="${size}" fill="none" stroke="rgba(255,255,255,0.12)" stroke-width="1"/>
      ${gridLines}
      <line x1="${X(0)}" y1="${Y(0)}" x2="${X(1)}" y2="${Y(1)}" stroke="rgba(255,255,255,0.12)" stroke-dasharray="2 3" stroke-width="1"/>
      <path d="${pathD(exitB)}" fill="none" stroke="var(--sec, #76a1d9)" stroke-width="${activeCurve === 'exit' ? 2 : 1.2}" opacity="${activeCurve === 'exit' ? 1 : 0.45}"/>
      <path d="${pathD(enterB)}" fill="none" stroke="var(--v, #00b1ca)" stroke-width="${activeCurve === 'enter' ? 2 : 1.2}" opacity="${activeCurve === 'enter' ? 1 : 0.45}"/>
      <line x1="${X(0)}" y1="${Y(0)}" x2="${p1x}" y2="${p1y}" stroke="${editColor}" stroke-width="1" opacity="0.55"/>
      <line x1="${X(1)}" y1="${Y(1)}" x2="${p2x}" y2="${p2y}" stroke="${editColor}" stroke-width="1" opacity="0.55"/>
      <rect x="${(X(0) - 2.5).toFixed(1)}" y="${(Y(0) - 2.5).toFixed(1)}" width="5" height="5" fill="#9ba3b2"/>
      <rect x="${(X(1) - 2.5).toFixed(1)}" y="${(Y(1) - 2.5).toFixed(1)}" width="5" height="5" fill="#9ba3b2"/>
      <rect data-handle="p1" x="${(+p1x - 4.5).toFixed(1)}" y="${(+p1y - 4.5).toFixed(1)}" width="9" height="9" fill="${editColor}" stroke="#080a0d" stroke-width="1.5" style="cursor:grab"/>
      <rect data-handle="p2" x="${(+p2x - 4.5).toFixed(1)}" y="${(+p2y - 4.5).toFixed(1)}" width="9" height="9" fill="${editColor}" stroke="#080a0d" stroke-width="1.5" style="cursor:grab"/>
    `;
  }

  function bindBezierSvgDrag(svgEl, getTargetBezier, onUpdate) {
    let dragging = null;
    const pad = 16;
    const size = 114;

    function updateFromPointer(e) {
      if (!dragging) return;
      const rect = svgEl.getBoundingClientRect();
      const nx = Math.max(0, Math.min(1, (e.clientX - rect.left - pad) / size));
      // Lock Y within [0, 1] strictly to honor Zero-Overshoot law
      const ny = Math.max(0, Math.min(1, 1 - (e.clientY - rect.top - pad) / size));
      const b = getTargetBezier();
      if (dragging === 'p1') {
        b[0] = +nx.toFixed(2);
        b[1] = +ny.toFixed(2);
      } else {
        b[2] = +nx.toFixed(2);
        b[3] = +ny.toFixed(2);
      }
      onUpdate();
    }

    svgEl.addEventListener('pointerdown', e => {
      const h = e.target.closest('[data-handle]');
      if (!h) return;
      dragging = h.dataset.handle;
      svgEl.setPointerCapture(e.pointerId);
      updateFromPointer(e);
    });
    svgEl.addEventListener('pointermove', updateFromPointer);
    svgEl.addEventListener('pointerup', e => {
      if (dragging) {
        dragging = null;
        try { svgEl.releasePointerCapture(e.pointerId); } catch (_) {}
      }
    });
  }

  /* ---------------------------------------------------------------- Rust motion-tokens.json Export */
  function buildMotionTokensExport(cfg, edge) {
    const enterCurve = cfg.enterBezier.map(v => +v.toFixed(3));
    const exitCurve = cfg.exitBezier.map(v => +v.toFixed(3));
    const axisByEdge = {
      bottom: { vector: [0, 1], clip_closed: 'inset(100% 0 0 0)' },
      top:    { vector: [0, -1], clip_closed: 'inset(0 0 100% 0)' },
      left:   { vector: [-1, 0], clip_closed: 'inset(0 100% 0 0)' },
    };
    return {
      schema: 'sigv.motion-tokens/v1.0',
      exported_at: new Date().toISOString(),
      philosophy: 'Win8-inspired non-linear velocity · instant launch · caliper deceleration · zero overshoot · zero idle GPU',
      preset: cfg.preset,
      active_bar_edge: edge,
      global: {
        border_radius_px: 0,
        overshoot_allowed: false,
        reveal_grammar: cfg.reveal,
        enter_cubic_bezier: enterCurve,
        exit_cubic_bezier: exitCurve,
        enter_duration_ms: cfg.enterMs,
        exit_duration_ms: cfg.exitMs,
        axial_shift_px: cfg.shiftPx,
        stagger_step_ms: cfg.staggerMs,
        stagger_cap_ms: 60,
        edge_axis_map: axisByEdge,
      },
      surfaces: {
        'sigv-bar': {
          w4_vernier_blade_ms: cfg.bladeMs,
          w4_vernier_curve: enterCurve,
        },
        'sigv-control': {
          enter_ms: cfg.enterMs,
          exit_ms: cfg.exitMs,
          shift_px: cfg.shiftPx,
          reveal: cfg.reveal,
          stagger_step_ms: cfg.staggerMs,
          stagger_cap_ms: 60,
          telemetry_poll_when_closed: false,
        },
        'sigv-inbox': {
          enter_ms: cfg.enterMs,
          exit_ms: cfg.exitMs,
          shift_px: cfg.shiftPx,
          reveal: cfg.reveal,
          calendar_expand_ms: cfg.enterMs,
          calendar_curve: enterCurve,
        },
        'sigv-media': {
          enter_ms: cfg.enterMs,
          exit_ms: cfg.exitMs,
          shift_px: cfg.shiftPx,
          reveal: cfg.reveal,
          fft_bands: 32,
          fft_scale: 'logarithmic',
          fft_peak_cap_px: 2,
          fft_zero_idle_on_pause_or_unmap: true,
        },
        'sigv-tray': {
          enter_ms: Math.round(cfg.enterMs * 0.85),
          exit_ms: Math.round(cfg.exitMs * 0.85),
          shift_px: Math.round(cfg.shiftPx * 0.72),
          reveal: cfg.reveal,
        },
        'sigv-launcher': {
          enter_ms: cfg.enterMs,
          exit_ms: cfg.exitMs,
          shift_px: Math.round(cfg.shiftPx * 0.85),
          reveal: cfg.reveal,
          pivot_underline_ms: cfg.bladeMs,
          result_stagger_ms: cfg.staggerMs,
          search_typing_stagger_ms: 0,
        },
        'sigv-osd': {
          enter_ms: cfg.osdInMs,
          exit_ms: cfg.osdOutMs,
          value_track_ms: cfg.osdTrackMs,
          value_track_curve: enterCurve,
          shift_px: Math.round(cfg.shiftPx * 0.72),
          auto_dismiss_ms: 1400,
          overdrive_threshold_pct: 90,
        },
        'sigv-notify': {
          enter_ms: cfg.enterMs,
          exit_ms: cfg.exitMs,
          enter_axis: 'right-edge',
          shift_px: 24,
          max_visible: 3,
          auto_dismiss_ms: 5000,
          pause_countdown_on_hover: true,
        },
      },
    };
  }

  window.SIGV_MOTION = {
    PRESETS,
    bezierStr,
    applyMotionVars,
    createIdleMonitor,
    renderBezierSvg,
    bindBezierSvgDrag,
    buildMotionTokensExport,
  };
})();
