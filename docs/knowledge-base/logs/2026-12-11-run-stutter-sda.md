# Run `stutter-sda` — the game dump on a second SSD (2026-12-11)

Same candidate as `stutter-cpu2` (master `cdfc16b0`, `larp.exe` `9be062a2…`), same switches
(`LARP_STORE_STATS=1 LARP_STALL_S=1 LARP_CARD_TIMES=1`), same save and route. **The one change is
outside the tree**: the title's data was copied to the SanDisk SSD and the launcher pointed at it
(`./play.sh --game /run/media/manse/Misiats/GTA6.Xbox.v1.0.2.1-CYBERLEEK`), so the 209 GB dump no longer
shares `sdd` with root and the 13–17 GB of swap. Log `stutter-sda.stdout`, probe
`threads-stutter-sda.log`; `/proc/diskstats` sampling missed the bursts (started after them) and is not
used below.

## The comparison

| | on `sdd` (`stutter-cpu2`) | on `sda` (this run) |
|---|---|---|
| in-world samples | 16 | 12 |
| **median** | **15.7 fps** | **27.9 fps** |
| worst sample | 7.7 fps | **14.5 fps** |
| p10 | 9.0 fps | **16.8 fps** |
| reads | 1,054/s | 977/s |
| source | 33 MB/s | 36 MB/s |
| mean read | 30.4 KB | 35.5 KB |
| **µs a read** | **3,765** | **3,002** |
| pool occupancy | 0.40 | 0.29 |
| worker CPU | 4 % | 4 % |
| process CPU | 418 % of a core | 600 % of a core |
| phase share | read 63 %, inflate 25 % | read 58 %, inflate 29 % |

**The move is worth roughly +78 % on the median and nearly doubles the worst case.** At quiet seconds a
read now costs 110–142 µs instead of the 2.6–8 ms it cost on the shared device — the read path itself is
fast when nothing else is on the disk. But the pool still spends 29 % of its wall inside the phases and
uses 4 % of that wall as CPU, so **the bursts are still I/O-bound**; the shared resource is now the one
SSD that serves both the title's own streaming and the layer's reads, because they read the same
archives.

The worst second of this run (14.5 fps): 485 reads, 566 ms in `read`, 1,218 ms in `inflate` (54 %), worker
busy 3 %, process 5.4 of 16 cores. The worst of the previous run (7.7 fps) was 2.7 s of phases with the
same near-idle CPU.

## What this establishes

1. **The device matters, and the read path is not intrinsically slow**: 110–142 µs a read when the disk
   is quiet, against 2.4–8 ms under the combined load. That gap is queueing, not the code.
2. **The remaining stutter is the same class, one layer down**: two readers on one SATA SSD. Splitting
   root/swap from the dump helped; splitting the title's streaming from the layer's reads is not possible
   in hardware on this box (no NVMe; `sdb`/`sdc` are spinning disks).
3. **The levers left are about read volume, not speed**: the layer's store exists to avoid re-decoding,
   and `LARP_DSTORAGE_CACHE_GB` / `LARP_KEPT_MIPS_MB` set how much of that it keeps. Fewer reads is the
   only way to need less device.

## Next, and what it must measure

1. **Device saturation during a burst.** The `/proc/diskstats` sampler must start **at launch**, not
   mid-run (this run's missed the bursts by two minutes). If `sda` reads ~100 % busy with a queue while
   `read` latency is 2.4 ms, the device is saturated and only fewer reads help; if it is partly idle with
   high latency, the cost is elsewhere (page faults, our own queue).
2. **Fewer reads**: `LARP_KEPT_MIPS_MB=1024` (the store was at its 512 MiB ceiling, evicting 28–41 a
   frame in the earlier arm) on this route — the first arm that attacks volume rather than width.
3. **Or more memory**: the page cache can hold only a fraction of 209 GB on 31 GB of RAM, and 13–17 GB of
   swap is in use; that is a hardware answer, not a code one.
