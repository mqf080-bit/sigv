//! `sigv update` — delegate to the installed release-bundle updater.
//!
//! The network download, checksum verification, installation, and daemon restart all
//! live in `update.sh`/`install.sh`, so the CLI and the standalone script can never
//! drift into different update behavior.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn run(check: bool, force: bool, no_restart: bool) -> Result<i32, String> {
    let script = locate_update_script()?;
    let mut cmd = Command::new("bash");
    cmd.arg(&script);
    if check {
        cmd.arg("--check");
        if force {
            cmd.arg("--force");
        }
    } else {
        cmd.arg("--latest");
        if force {
            cmd.arg("--force");
        }
        if !no_restart {
            cmd.arg("--restart");
        }
    }
    cmd.stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let status = cmd
        .status()
        .map_err(|err| format!("failed to run {}: {err}", script.display()))?;
    Ok(status.code().unwrap_or(1))
}

fn locate_update_script() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("SIGV_UPDATE_SCRIPT") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!(
            "SIGV_UPDATE_SCRIPT points to a missing file: {}",
            path.display()
        ));
    }

    let exe = env::current_exe()
        .map_err(|err| format!("cannot resolve the running sigv binary: {err}"))?;
    let candidates = script_candidates(&exe);
    if let Some(path) = candidates.iter().find(|path| path.is_file()) {
        return Ok(path.clone());
    }
    let tried = candidates
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "SIGV update script not found (looked for: {tried}); reinstall from a release bundle or set SIGV_UPDATE_SCRIPT"
    ))
}

fn script_candidates(exe: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    // Installed layout: <prefix>/bin/sigv + <prefix>/share/sigv/scripts/update.sh.
    if let Some(prefix) = exe.parent().and_then(Path::parent) {
        candidates.push(prefix.join("share/sigv/scripts/update.sh"));
    }
    // Development layout: <repo>/target/{debug,release}/sigv + <repo>/contrib/install/update.sh.
    if let Some(target_dir) = exe.parent().and_then(Path::parent)
        && target_dir.file_name().is_some_and(|name| name == "target")
        && let Some(repo) = target_dir.parent()
    {
        candidates.push(repo.join("contrib/install/update.sh"));
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_cover_installed_and_repository_layouts() {
        assert_eq!(
            script_candidates(Path::new("/home/user/.local/bin/sigv")),
            vec![PathBuf::from(
                "/home/user/.local/share/sigv/scripts/update.sh"
            )]
        );
        assert_eq!(
            script_candidates(Path::new("/repo/target/release/sigv")),
            vec![
                PathBuf::from("/repo/target/share/sigv/scripts/update.sh"),
                PathBuf::from("/repo/contrib/install/update.sh"),
            ]
        );
    }
}
