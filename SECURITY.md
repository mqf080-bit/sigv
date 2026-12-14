# Security Policy

## Supported Versions

Security fixes are released on the latest `v0.1.x` minor/patch release on `main`.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security-sensitive bugs (for example: lock-screen authentication bypasses, D-Bus privilege/pairing issues, shell-injection flaws, or installer integrity bypasses).

Instead, report vulnerabilities privately via **GitHub Security Advisories** on this repository:

- <https://github.com/mqf080-bit/sigv/security/advisories/new>

Include a clear description, reproduction steps, and affected version/commit. We aim to acknowledge reports within 72 hours and coordinate a fix before public disclosure.

## Security Boundaries & Design

SIGV is designed with explicit privilege and isolation boundaries:

- **Workspace-wide `#![deny(unsafe_code)]`**: enforced via `[workspace.lints.rust]`.
- **Screen Lock (`sigv-lock`)**: authenticates via the system PAM `unix_chkpwd` helper with `nonull` (empty-password accounts cannot unlock).
- **Bluetooth Pairing (`BlueZ Agent1`)**: uses a scoped, non-default agent strictly bound to the target device selected in `sigv-settings`, rejecting unrelated pairing requests.
- **Installer & Self-Update (`install.sh`, `bootstrap-arch-vm.sh`)**: fail-closed SHA-256 verification against release `sha256sums.txt` (or explicit `--sha256`), atomic script replacement, and `sudo`-free updates (`sigv update`).
- **Process Execution**: launcher commands, file opening, and CLI wrappers invoke executables directly with argv arrays without `sh -c` interpolation.
- **Sandbox Isolation**: setting `SIGV_ISOLATED=1` blocks host hardware mutations, portal `gsettings` writes, and host self-updates during nested development sessions.
