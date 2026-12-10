# Note — a paused session dies when the display sleeps (2026-12-09)

Not a layer bug, and not an idle title: the play session `play-2026-12-09` was paused at the menu
and the monitor's power saving took the session down. The whole chain is in the logs:

- **03:35:46** — udev reports a DRM change on `card1` with `prop_hotplug: 1` (connector 413);
  PowerDevil logs `Resume from sleep detected by BOOTTIME/MONOTONIC`; plasmashell then reports
  `requesting unexisting screen available rect 1` and `screen geometry 1` — a screen vanished from
  its view. That is the display waking from DPMS, not a system suspend (the game's log has no
  timestamp gap above 6 s anywhere in its 114 minutes).
- **03:35:58** — the game was alive and rendering: the pause menu at 60 fps, 82 draws/frame,
  16,960 MB of a 16,368 MB budget.
- **~03:36:00** — Wine's X11 side: `X Error of failed request: BadWindow … X_UnmapWindow`, then
  `Some threads failed to suspend before timeout reached. Continuing with shutdown.` Xlib's default
  error handler prints and exits the process, so the game went away between two frame prints.
- **03:36:02** — kwin logs the same BadWindow (`SHAPE`, resource 39845889).
- The unit exited **0**; no unhandled fault, no device removal, no OOM, no crash dump.

Cause: the paused game kept its X window, the monitor slept, the connector hotplug on wake made
KWin reconfigure outputs, and Wine's unmap of a window that no longer existed hit Xlib's fatal
error path. A run left paused for longer than the display's power-saving timeout therefore ends
by itself, and reads as "the game disappeared".

**Fix in the harness** (not the runtime): `run-dirs/leotux-645cc19/launch-run.sh` now wraps the
launcher in

```sh
systemd-inhibit with idle, sleep and lid-switch holds (who and why set for the log)
```

which keeps the session awake for the run's life. If a future session still dies this way, check
the PowerDevil display-off timeout (the inhibitor covers idle and suspend; a display that sleeps
regardless needs its timeout raised) and look for the same four markers above.

**For the records:** `play-2026-12-09` stands as a valid world run — 917 in-world samples over
4,669 s, median 31.7 ms / 31.5 fps — its sample population was complete before the display slept.
The ending is not a clean-shutdown witness, and the run should not be counted against the layer's
stability. The earlier `u4-rebaseline` ending had no `title: ending (suspended)` line either, but
its stdout had none of these X errors, so it remains unexplained separately.

## The second shape of the same exposure: `BadRRCrtc` (2026-12-10)

The F3 long run died after 4h17m with a different Xlib fatal error, same family:

```
X Error of failed request:  BadRRCrtc (invalid Crtc parameter)
  Major opcode of failed request:  140 (RANDR)
  Minor opcode of failed request:  20 (RRGetCrtcInfo)
  Crtc id in failed request: 0x2462
[larp exited with code 1]
```

Wine's X11/RandR path queried a CRTC that no longer existed - a display-configuration change, not
idle sleep: the `systemd-inhibit` idle/sleep holds do not cover a connector/CRTC change. The layer
was healthy at the last frame line (`41-45 fps` at ~2.9k draws, VRAM 13.15 GB of 15.15, RSS
plateaued at ~7.3 GB). Mitigation for long runs is the same in spirit as before: keep the output
configuration stable for the session's duration (no input switching, no monitor power cycling, no
resolution change), and read an exit of 1 with an X error in the stdout as this, not as a layer
fault.
