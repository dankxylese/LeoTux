# Documentation

Two sets: the runtime's own documentation (larp's, authoritative for settings and behaviour), and
our engineering queue and decision record.

## Runtime documentation (larp)

| Document | What it covers |
|---|---|
| [setup-and-quickstart.md](setup-and-quickstart.md) | Install, the runtime folder, choosing `series-s`/`series-x`, first launch. |
| [environment-variables.md](environment-variables.md) | Every `LARP_*` switch: display, upscaling, frame generation, memory, pipelines, input. |
| [troubleshooting-and-crashes.md](troubleshooting-and-crashes.md) | Known crashes and their fixes, including the AMD crash and cache deletion. |
| [faq.md](faq.md) | Ray tracing and resolution defaults, the 8 GB crash fix, UMA notes. |
| [releases.md](releases.md) | Channels (NVIDIA, AMD test, Linux/Proton), FULL vs UPDATE zips, cache labels, checksums. |
| [backlog-maintenance.md](backlog-maintenance.md) | The maintainers' backlog rules: who may post, claims, merging duplicates, how an issue is closed, posting rules. |
| [dstorage-submit-benchmark.md](dstorage-submit-benchmark.md) | The ignored pending-command (`Lanes::submit`) capacity benchmark: how to run it and how to read what it reports. |
| [controls-and-input.md](controls-and-input.md), [controls.example.ini](controls.example.ini) | Keyboard, mouse and pad bindings; `controls.ini`. |
| [launchers/](launchers/) | The Windows launcher scripts. |
| [linux.md](linux.md) | The Linux/Proton track in full: build, prefix setup, d3dcompiler, running, environment. |
| [larp-README.md](larp-README.md) | The runtime project's own README (credits, features, lineage), kept for attribution. |

The Linux track is in [../README-LINUX.txt](../README-LINUX.txt) and [../linux/](../linux/).

## Ours

| Document | What it covers |
|---|---|
| [knowledge-base/TODO.md](knowledge-base/TODO.md) | The queue: now, instruments to port, stutters, later, and what closed with the model change. |
| [knowledge-base/run-performance-tracker.md](knowledge-base/run-performance-tracker.md) | Every accepted run: conditions, frame split, verdict. The measurement record. |
| [knowledge-base/2026-12-06-rebase-to-larp.md](knowledge-base/2026-12-06-rebase-to-larp.md) | Why this tree, the comparison that decided it, what carries over, what was closed. |
| [knowledge-base/parallel-development.md](knowledge-base/parallel-development.md) | Lanes, queue states, test-first handoff, verifier rules, run approval. |
| [knowledge-base/logs/](knowledge-base/logs/) | Per-session logs from this base onward. |

The old tree's documentation, 98 session logs and its 48-ticket queue are preserved on the
`old-leotux-base` branch; they are not maintained here.
