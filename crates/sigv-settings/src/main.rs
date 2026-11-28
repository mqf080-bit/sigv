//! SIGV on-demand Full Desktop Control Center (`sigv-settings`).
//!
//! Per Option A (`docs/ARCHITECTURE.md` §6), the GUI toolkit selection (Slint / iced / sigv-render)
//! is intentionally deferred to M6 while consuming the exact same headless Core Crates.

use sigv_chroma::ChromaPalette;
use sigv_config::{SigvConfig, config_dir, runtime_dir};
use sigv_motion::MotionSpec;

fn main() {
    let cfg_dir = config_dir();
    let rt_dir = runtime_dir();
    let cfg = SigvConfig::load_from_dir(&cfg_dir).unwrap_or_default();
    let palette = ChromaPalette::default();
    let motion = MotionSpec::sigv_expo();

    println!(
        "sigv-settings (M0 placeholder — UI deferred to M6)\n  config_dir : {}\n  runtime_dir: {}\n  polarity   : {:?} ({:?})\n  bar_edge   : {:?}\n  sig_vivid  : {}\n  motion     : {:?} ({}ms / {}ms)",
        cfg_dir.display(),
        rt_dir.display(),
        cfg.theme.polarity,
        cfg.theme.material,
        cfg.bar.edge,
        palette.sig_vivid.to_hex(),
        motion.personality,
        motion.enter_ms,
        motion.exit_ms
    );
}
