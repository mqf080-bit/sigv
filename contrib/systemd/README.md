# SIGV `systemd --user` unit

`sigv-daemon.service` is an **asset**, not installed by the build. Enable it only inside a real
Niri session, after installing the SIGV binaries into `PATH`:

```bash
mkdir -p ~/.config/systemd/user
cp contrib/systemd/sigv-daemon.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now sigv-daemon.service
```

The unit resolves `sigv-daemon` from `~/.local/bin`, `/usr/local/bin`, and `/usr/bin`, and depends
on Niri's `graphical-session.target` + `WAYLAND_DISPLAY`. If your Niri build does not start that
target, prefer Niri's `spawn-at-startup` snippet from `contrib/niri/sigv-session.kdl` rather than
forcing `default.target`.

There is deliberately **no separate `sigv-idle-lock.service`**: `sigv-daemon` owns logind sleep/lid
inhibition and post-lock suspend, while `sigv-idle` wraps `swayidle` (`ext-idle-notify-v1`) and is
automatically hot-reloaded by `sigv-daemon` whenever `~/.config/sigv/power.toml` changes.
