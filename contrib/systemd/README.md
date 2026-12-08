# SIGV `systemd --user` unit

`sigv-daemon.service` is an **asset**, not installed by the build. Enable it only inside a real
Niri session, after installing the SIGV binaries into `PATH`:

```bash
mkdir -p ~/.config/systemd/user
cp contrib/systemd/sigv-daemon.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now sigv-daemon.service
```

The unit depends on Niri's `graphical-session.target` and on `WAYLAND_DISPLAY`. If your Niri
build does not start that target, prefer Niri's `spawn-at-startup "sigv-daemon"` snippet from
`contrib/niri/sigv-session.kdl` rather than forcing `default.target`.

There is deliberately **no separate `sigv-idle-lock.service`**: idle/lock policy is owned by
`sigv-daemon` through `ext-idle-notify-v1` + logind. Add a separate unit only if real-session
profiling proves the daemon cannot cover the policy.
