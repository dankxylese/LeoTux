//! Diagnostics builds: what the storage requests are and where their time
//! goes, printed with the GPU side's report every five seconds
//! (`larp_gpu::on_report`). Requests by kind (zlib, BCPack by BC format,
//! both, plain) with their destination bytes, destination sizes, the
//! sources (file or memory), each request's time by phase (exclusive:
//! the phase a stretch is in when it ends is charged it alone, the detile
//! that lands a read in its buffer among them), the waits (in the queue
//! before a worker takes the request, and the longest of them; from the
//! title's Submit to the status entry it polls), the queue's depth, the
//! staging refusals, the bytes read and the rate they came at per worker,
//! and the decoded-result store's counts. A release build keeps the same
//! calls, which do nothing.
//!
//! Every build, release included, also keeps [`Store`]: the queue's depth,
//! the workers busy and the source read's rate, printed as one INFO line a
//! second under `LARP_STORE_STATS` (`larp_gpu::on_second`) so a playable run
//! — which the diagnostics build is not — can price the streaming it slows
//! down in. It is fed under the pool's own lock and times nothing: the
//! switch off costs the read path one predictable test of a field.

use super::StagingFrom;

/// Where a worker's time goes while it runs a request.
#[derive(Clone, Copy)]
pub(super) enum Phase {
    /// Reading the source file (or a memory source into a buffer).
    Read,
    Inflate,
    /// BCPack.
    Unpack,
    /// Writing the destination: everything in `into_destination` outside
    /// the decode it runs (page arrays, views, a buffer's copy).
    Write,
    /// Looking up and reading the decoded-result store, and copying a
    /// decoded result for it.
    Store,
    /// Landing the read in its destination: the detile of the buffer it
    /// completes, and the copies it queues (`larp_gpu::mips::landed`).
    Land,
}

/// How a request was served.
#[derive(Clone, Copy)]
pub(super) enum Served {
    /// No decoding: read (or copied) into the destination.
    Plain,
    /// Inflated and/or unpacked.
    Decoded,
    /// Its decoded bytes came from the store.
    Stored,
    Failed,
}

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

#[cfg(feature = "diagnostics")]
pub(super) use on::*;

#[cfg(not(feature = "diagnostics"))]
pub(super) use off::*;

#[cfg(not(feature = "diagnostics"))]
mod off {
    use super::{Phase, Served};

    /// When a request or status entry was submitted (nothing kept).
    #[derive(Clone, Copy)]
    pub(crate) struct Stamp;

    impl Stamp {
        pub(crate) fn now() -> Stamp {
            Stamp
        }
    }

    pub(crate) fn timed<T>(_: Phase, f: impl FnOnce() -> T) -> T {
        f()
    }
    pub(crate) fn started(_: Stamp) {}
    /// The longest a request waited in a queue before a worker took it.
    pub(crate) fn oldest(_: Stamp) {}
    pub(crate) fn finished(_: &super::super::Request, _: Served) {}
    pub(crate) fn status_written(_: Stamp) {}
    pub(crate) fn depth(_: usize) {}
    pub(crate) fn refused() {}
    /// Bytes a read asked its source for.
    pub(crate) fn read_bytes(_: u64) {}
}

/// Whether the pool's streaming figures are printed (`LARP_STORE_STATS`),
/// read once — the switch of the release line ([`store_line`]). A test build
/// may force it either way ([`set_on_for_test`]), as `texsend`'s counts do,
/// so a wiring test reads its own figures and nobody else's.
pub(super) fn store_stats() -> bool {
    #[cfg(test)]
    match ON_TEST.load(Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_STORE_STATS").is_ok_and(|v| !v.is_empty() && v != "0"))
}

/// 0: the environment's, 1: on, 2: off (tests only).
#[cfg(test)]
static ON_TEST: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
fn set_on_for_test(on: Option<bool>) {
    ON_TEST.store(
        match on {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        },
        Relaxed,
    );
}

/// A clean slate for a test of the module's globals: the switch. Nothing else
/// here outlives a test.
#[cfg(test)]
fn reset_for_test() {
    ON_TEST.store(0, Relaxed);
}

/// The module's globals, clean for one test and clean again after it —
/// panics included — so no test's figures depend on the order the harness ran
/// them in. One test at a time on them.
#[cfg(test)]
struct Clean(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl Clean {
    fn take() -> Clean {
        static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset_for_test();
        Clean(one)
    }
}

#[cfg(test)]
impl Drop for Clean {
    fn drop(&mut self) {
        reset_for_test();
    }
}

/// How many workers the pool started: what "per worker" divides by. Written
/// once, where the pool starts, in every build.
static WORKERS: AtomicU64 = AtomicU64::new(0);

/// How many workers the pool started.
pub(super) fn workers(n: usize) {
    WORKERS.store(n as u64, Relaxed);
}

/// [`workers`] as the lines read it.
pub(super) fn started_workers() -> u64 {
    WORKERS.load(Relaxed)
}

/// Bytes as the lines print them: MB, decimal.
fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}

/// MB/s per worker: `bytes` read over `seconds` by `workers` workers. Zero
/// for no bytes, no workers or no elapsed time — a report with nothing to
/// divide by must not print `NaN` or `inf` MB/s.
fn read_rate(bytes: u64, seconds: f64, workers: u64) -> f64 {
    if bytes == 0 || workers == 0 || seconds <= 0.0 || seconds.is_nan() {
        return 0.0;
    }
    bytes as f64 / 1e6 / seconds / workers as f64
}

/// The per-phase line: what each class of request cost, and the read's rate
/// per worker beside the workers' occupancy. `bytes` is what `read_into`
/// was asked to fill (source bytes), not the destination bytes the classes
/// print, so the two are not the same number and the line says which.
#[cfg(any(feature = "diagnostics", test))]
fn phase_line(busy: f64, bytes: u64, seconds: f64, workers: u64, served: &str) -> String {
    format!(
        "dstorage time per request, ms by phase (workers busy on average {busy:.2}, source read \
         {:.0} MB at {:.0} MB/s per worker of {workers}; read_into only, store hits excluded): \
         {served}",
        mb(bytes),
        read_rate(bytes, seconds, workers)
    )
}

/// The release line (`LARP_STORE_STATS`): the queue's depth, the workers busy
/// and the source read's rate per worker over `seconds` — the three figures
/// the diagnostics report's per-phase line carries, where a playable run can
/// read them.
///
/// `running` is the pool's count at the reading, not the time-weighted
/// average the diagnostics line computes: that average needs a clock in
/// every read's start and end, and this line will not put one on the read
/// path. Taken every second it says what the average would — whether the
/// pool is saturated — and `waiting` beside it says the same from the
/// queue's side.
pub(super) fn store_line(
    seconds: f64,
    waiting: usize,
    running: usize,
    workers: u64,
    bytes: u64,
) -> String {
    format!(
        "dstorage streaming (LARP_STORE_STATS), last {seconds:.1} s: queue {waiting} waiting, \
         {running} running; {running} of {workers} workers busy now; source read {:.0} MB at \
         {:.0} MB/s per worker (a read's file source, store hits excluded)",
        mb(bytes),
        read_rate(bytes, seconds, workers)
    )
}

/// The pool's start, once a run and in every build (`LARP_STORE_STATS` or
/// not): the staging buffer it runs with and where that size came from, and
/// the workers it started and whether the arm set them.
///
/// The two arms had no line that could prove them: `LARP_DSTORAGE_STAGING_MB`
/// was applied and logged at **debug** only — and logged as what the title
/// asked for, not what was in force — and `LARP_DSTORAGE_WORKERS` was on no
/// line at all, so a release A/B could not say whether either took.
pub(super) fn start_line(staging: u64, from: StagingFrom, workers: u64, workers_from_env: bool) -> String {
    let staging_from = match from {
        StagingFrom::Environment => "LARP_DSTORAGE_STAGING_MB",
        StagingFrom::Title => "the title's request",
        StagingFrom::Default => "the console's default (the title set none)",
    };
    let workers_from = if workers_from_env { "LARP_DSTORAGE_WORKERS" } else { "this machine's default" };
    format!(
        "dstorage pool start (once a run): staging {:.1} MiB from {staging_from}; \
         {workers} workers from {workers_from}",
        staging as f64 / 1_048_576.0
    )
}

/// What the release line reads: the reads running and the source bytes they
/// read since the last line. Kept in the pool's own struct (`Lanes`), so
/// every figure here is a plain field written under a lock the scheduler
/// already holds — no clock, no atomic, nothing per byte. With the switch off
/// the fields are never written and the read path pays one test of the
/// `on` field.
pub(super) struct Store {
    /// The switch, read once when the pool is made.
    on: bool,
    /// Reads running: a worker takes one until it has run it.
    running: usize,
    /// Source bytes the reads that finished in the interval read: a file
    /// source each, counted whole as `read_into` asks for it (a read that
    /// failed part-way counted).
    bytes: u64,
    /// When a line last took the interval: its start.
    at: Option<Instant>,
}

impl Default for Store {
    fn default() -> Store {
        Store { on: store_stats(), running: 0, bytes: 0, at: None }
    }
}

impl Store {
    /// Whether the figures are kept: the switch as the pool took it.
    pub(super) fn on(&self) -> bool {
        self.on
    }

    /// A worker takes a read.
    pub(super) fn started(&mut self) {
        if self.on {
            self.running += 1;
        }
    }

    /// A worker has run a read of `source` bytes: `read` is whether it read
    /// its file — a store hit and a memory source read nothing.
    pub(super) fn finished(&mut self, source: u64, read: bool) {
        if self.on {
            self.running = self.running.saturating_sub(1);
            if read {
                self.bytes = self.bytes.saturating_add(source);
            }
        }
    }

    /// The line for the interval ending at `now`, or nothing where there is
    /// none: the first print has no interval behind it, and a second that
    /// read nothing and waits for nothing is no finding.
    pub(super) fn line(&mut self, now: Instant, waiting: usize, workers: u64) -> String {
        if !self.on {
            return String::new();
        }
        let Some(seconds) = self.at.replace(now).map(|before| now.duration_since(before)) else {
            return String::new();
        };
        let bytes = std::mem::take(&mut self.bytes);
        if bytes == 0 && waiting == 0 && self.running == 0 {
            return String::new();
        }
        store_line(seconds.as_secs_f64(), waiting, self.running, workers, bytes)
    }
}

#[cfg(feature = "diagnostics")]
mod on {
    use std::cell::Cell;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;

    use super::super::{BCPACK, MEMORY_SOURCE, Request, ZLIB, store};
    use super::{Phase, Served, mb, phase_line};

    /// When a request or status entry was submitted.
    #[derive(Clone, Copy)]
    pub(crate) struct Stamp(Instant);

    impl Stamp {
        pub(crate) fn now() -> Stamp {
            Stamp(Instant::now())
        }
    }

    const PHASES: usize = 6;
    /// Plain, decoded, stored (failed requests are counted, not timed).
    const SERVED: usize = 3;
    /// Kinds: plain, zlib, BCPack by BC format (2 + format), zlib then
    /// BCPack (18 + format).
    const KINDS: usize = 34;
    /// Destination sizes: up to 4 KiB, 16, 64, 256 KiB, 1, 4, 16 MiB, more.
    const SIZES: usize = 8;

    static REQUESTS: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
    static BYTES: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
    static BY_SIZE: [AtomicU64; SIZES] = [const { AtomicU64::new(0) }; SIZES];
    /// File and memory sources.
    static SOURCES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static FAILED: AtomicU64 = AtomicU64::new(0);
    static SERVED_N: [AtomicU64; SERVED] = [const { AtomicU64::new(0) }; SERVED];
    static SERVED_BYTES: [AtomicU64; SERVED] = [const { AtomicU64::new(0) }; SERVED];
    static PHASE_NS: [[AtomicU64; PHASES]; SERVED] =
        [const { [const { AtomicU64::new(0) }; PHASES] }; SERVED];
    static REFUSED: AtomicU64 = AtomicU64::new(0);
    static DEPTH: AtomicU64 = AtomicU64::new(0);
    /// Microseconds: the longest wait any request had in a queue before a
    /// worker took it.
    static OLDEST_US: AtomicU64 = AtomicU64::new(0);
    /// Bytes `read_into` was asked to fill: file sources and memory sources
    /// alike, counted as the read starts, so a read that fails part-way
    /// counts its whole source (the requests line's `failed` says whether
    /// any did). Destination bytes and the store's hits are not in it.
    static READ_BYTES: AtomicU64 = AtomicU64::new(0);
    /// Microseconds: each request's wait in the queue, each status entry's
    /// from its Submit.
    static QUEUE_US: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static STATUS_US: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

    thread_local! {
        /// The phase this worker is in and since when, and the nanoseconds
        /// charged to each phase of its request so far.
        static NOW: Cell<(Option<Phase>, Option<Instant>)> = const { Cell::new((None, None)) };
        static SPENT: Cell<[u64; PHASES]> = const { Cell::new([0; PHASES]) };
    }

    /// Charges the stretch since the last boundary to the phase it was in;
    /// `next` is the phase from now.
    fn boundary(next: Option<Phase>) -> Option<Phase> {
        let now = Instant::now();
        let (phase, since) = NOW.get();
        if let (Some(phase), Some(since)) = (phase, since) {
            let mut spent = SPENT.get();
            spent[phase as usize] += now.duration_since(since).as_nanos() as u64;
            SPENT.set(spent);
        }
        NOW.set((next, Some(now)));
        phase
    }

    /// Runs `f` in `phase`; a phase inside it takes its own stretch.
    pub(crate) fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
        let outer = boundary(Some(phase));
        let result = f();
        boundary(outer);
        result
    }

    /// A worker takes a request submitted at `queued`.
    pub(crate) fn started(queued: Stamp) {
        push(&QUEUE_US, queued.0.elapsed().as_micros());
        SINCE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
    }

    /// A worker takes a request submitted at `queued`: keeps the longest a
    /// request has waited in a queue. It is the same sample the in-queue
    /// list is given above (equal in all 30 windows of run12 that had a
    /// wait), kept as its own number because the waits line printed it that
    /// way and a run has to stay comparable with run12's.
    pub(crate) fn oldest(queued: Stamp) {
        let us = queued.0.elapsed().as_micros();
        OLDEST_US.fetch_max(us.min(u128::from(u64::MAX)) as u64, Relaxed);
    }

    /// Bytes a read asked its source for (`read_into`), before it runs.
    pub(crate) fn read_bytes(n: u64) {
        READ_BYTES.fetch_add(n, Relaxed);
    }

    fn push(list: &Mutex<Vec<u32>>, us: u128) {
        list.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(us.min(u128::from(u32::MAX)) as u32);
    }

    /// A worker has run `request`.
    pub(crate) fn finished(request: &Request, served: Served) {
        boundary(None);
        let spent = SPENT.replace([0; PHASES]);
        let options = request.options;
        let bc = ((options & BCPACK) >> 1) as usize;
        let kind = match (options & ZLIB != 0, bc) {
            (false, 0) => 0,
            (true, 0) => 1,
            (false, bc) => 2 + bc,
            (true, bc) => 18 + bc,
        };
        let bytes = u64::from(request.destination_size);
        REQUESTS[kind].fetch_add(1, Relaxed);
        BYTES[kind].fetch_add(bytes, Relaxed);
        let size = (bytes.saturating_sub(1).max(1).ilog2().saturating_sub(10) as usize / 2).min(SIZES - 1);
        BY_SIZE[size].fetch_add(1, Relaxed);
        SOURCES[usize::from(options & MEMORY_SOURCE != 0)].fetch_add(1, Relaxed);
        let served = match served {
            Served::Plain => 0,
            Served::Decoded => 1,
            Served::Stored => 2,
            Served::Failed => {
                FAILED.fetch_add(1, Relaxed);
                return;
            }
        };
        SERVED_N[served].fetch_add(1, Relaxed);
        SERVED_BYTES[served].fetch_add(bytes, Relaxed);
        for (sum, ns) in PHASE_NS[served].iter().zip(spent) {
            sum.fetch_add(ns, Relaxed);
        }
    }

    pub(crate) fn status_written(submitted: Stamp) {
        push(&STATUS_US, submitted.0.elapsed().as_micros());
    }

    /// Requests waiting for a worker after a submission.
    pub(crate) fn depth(waiting: usize) {
        DEPTH.fetch_max(waiting as u64, Relaxed);
    }

    /// A start waited for staging space.
    pub(crate) fn refused() {
        REFUSED.fetch_add(1, Relaxed);
    }

    fn take(a: &AtomicU64) -> u64 {
        a.swap(0, Relaxed)
    }

    /// Median, 99th percentile and worst, in ms, and how many.
    fn spread(list: &Mutex<Vec<u32>>) -> String {
        let mut us = std::mem::take(&mut *list.lock().unwrap_or_else(|e| e.into_inner()));
        if us.is_empty() {
            return "none".into();
        }
        us.sort_unstable();
        let at = |q: f64| f64::from(us[((us.len() - 1) as f64 * q) as usize]) / 1e3;
        format!(
            "median {:.2} ms, 99% {:.1}, worst {:.1} ({})",
            at(0.5),
            at(0.99),
            at(1.0),
            us.len()
        )
    }

    /// The lines, every five seconds while requests run. An interval
    /// starts at the first request after an idle one, else at the last
    /// report.
    pub(crate) fn report() {
        let mut interval = SINCE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(since) = interval.take() else {
            return;
        };
        let requests: [u64; KINDS] = std::array::from_fn(|k| take(&REQUESTS[k]));
        if requests.iter().sum::<u64>() > 0 {
            *interval = Some(Instant::now());
        }
        drop(interval);
        let seconds = since.elapsed().as_secs_f64();
        let bytes: [u64; KINDS] = std::array::from_fn(|k| take(&BYTES[k]));
        let name = |k: usize| match k {
            0 => "plain".to_string(),
            1 => "zlib".to_string(),
            2..18 => format!("BC{}", k - 2),
            _ => format!("zlib+BC{}", k - 18),
        };
        let kinds: Vec<String> = (0..KINDS)
            .filter(|&k| requests[k] > 0)
            .map(|k| format!("{} {} ({:.1} MB)", name(k), requests[k], mb(bytes[k])))
            .collect();
        let sources = SOURCES.each_ref().map(take);
        tracing::debug!(
            "dstorage requests, last {seconds:.1} s: {} ({:.1} MB of destination; file sources {}, memory {}), \
             failed {}; by kind: {}",
            requests.iter().sum::<u64>(),
            mb(bytes.iter().sum()),
            sources[0],
            sources[1],
            take(&FAILED),
            kinds.join(", ")
        );
        let sizes = BY_SIZE.each_ref().map(take);
        tracing::debug!(
            "dstorage destination sizes: to 4 KiB {}, 4-16 KiB {}, 16-64 KiB {}, 64-256 KiB {}, 256 KiB-1 MiB {}, \
             1-4 MiB {}, 4-16 MiB {}, over 16 MiB {}",
            sizes[0], sizes[1], sizes[2], sizes[3], sizes[4], sizes[5], sizes[6], sizes[7]
        );
        let mut busy = 0;
        let served: Vec<String> = ["plain", "decoded", "from the store"]
            .iter()
            .enumerate()
            .map(|(s, what)| {
                let n = take(&SERVED_N[s]);
                let b = take(&SERVED_BYTES[s]);
                let ns = PHASE_NS[s].each_ref().map(take);
                busy += ns.iter().sum::<u64>();
                let per = |p: usize| ns[p] as f64 / 1e6 / n.max(1) as f64;
                format!(
                    "{what} {n} ({:.1} MB): read {:.2}, inflate {:.2}, unpack {:.2}, write {:.2}, store {:.2}, \
                     land {:.2} ({:.1} s in all)",
                    mb(b),
                    per(0),
                    per(1),
                    per(2),
                    per(3),
                    per(4),
                    per(5),
                    ns.iter().sum::<u64>() as f64 / 1e9
                )
            })
            .collect();
        tracing::debug!(
            "{}",
            phase_line(
                busy as f64 / 1e9 / seconds,
                take(&READ_BYTES),
                seconds,
                super::started_workers(),
                &served.join("; ")
            )
        );
        let (waiting, running) = super::super::depth_now();
        tracing::debug!(
            "dstorage waits: in the queue {}; Submit to status entry {}; oldest unstarted {:.1} ms; queue now \
             {waiting} waiting, {running} running, most waiting after a Submit {}; staging refusals {}",
            spread(&QUEUE_US),
            spread(&STATUS_US),
            take(&OLDEST_US) as f64 / 1e3,
            take(&DEPTH),
            take(&REFUSED)
        );
        store::report();
    }
}

#[cfg(test)]
mod line_tests {
    use std::time::{Duration, Instant};

    use super::super::StagingFrom;
    use super::{Clean, Store, phase_line, read_rate, set_on_for_test, start_line, store_line, store_stats};

    /// Nothing to divide by: a report with no elapsed time, no bytes read or
    /// no worker reads nothing at any rate (never a NaN or an infinity in
    /// the log).
    #[test]
    fn read_rate_reports_nothing_without_time_or_bytes_or_workers() {
        assert_eq!(read_rate(1_000_000, 0.0, 4), 0.0);
        assert_eq!(read_rate(1_000_000, -1.0, 4), 0.0);
        assert_eq!(read_rate(1_000_000, f64::NAN, 4), 0.0);
        assert_eq!(read_rate(0, 5.0, 4), 0.0);
        assert_eq!(read_rate(1_000_000, 5.0, 0), 0.0);
    }

    /// MB/s per worker: the bytes over the interval, shared between the
    /// workers that read them, so twice the pool at the same bytes and time
    /// is half the rate each.
    #[test]
    fn read_rate_divides_the_bytes_by_the_time_and_the_workers() {
        assert_eq!(read_rate(10_000_000, 1.0, 1), 10.0);
        assert_eq!(read_rate(10_000_000, 1.0, 10), 1.0);
        assert_eq!(read_rate(10_000_000, 2.0, 4), 1.25);
        assert_eq!(read_rate(10_000_000, 1.0, 2), read_rate(10_000_000, 1.0, 1) / 2.0);
    }

    /// The per-phase line carries the bytes read, the rate each worker got
    /// and the pool they were shared between, in that order: bytes and rate
    /// both `{:.0}` and both plausible, so a swap of the two reads as a
    /// different line (`40 MB at 2 MB/s ... of 10` here, not `2 MB at 40`).
    #[test]
    fn the_phase_line_puts_the_bytes_before_the_rate_and_its_worker_count() {
        assert_eq!(
            phase_line(7.75, 40_000_000, 2.0, 10, "plain"),
            "dstorage time per request, ms by phase (workers busy on average 7.75, source read \
             40 MB at 2 MB/s per worker of 10; read_into only, store hits excluded): plain"
        );
        // One worker: the whole rate is its own, and the served classes
        // follow the rate's clause unchanged.
        assert_eq!(
            phase_line(1.0, 40_000_000, 2.0, 1, "decoded 3 (0.1 MB): read 1.48"),
            "dstorage time per request, ms by phase (workers busy on average 1.00, source read \
             40 MB at 20 MB/s per worker of 1; read_into only, store hits excluded): decoded 3 \
             (0.1 MB): read 1.48"
        );
    }

    /// The release line says the pool's three figures in their own places,
    /// each with the unit it is measured in: the queue's depth (waiting and
    /// running), the workers busy of the pool they run on, and the source
    /// read's rate per worker over the interval. Asserted whole, so a swap
    /// of waiting↔running, of the rate↔the bytes, or of one pool's count for
    /// another's is a different string.
    #[test]
    fn the_store_line_puts_the_queue_the_busy_workers_and_the_rate_in_their_places() {
        assert_eq!(
            store_line(1.0, 3, 8, 10, 400_000_000),
            "dstorage streaming (LARP_STORE_STATS), last 1.0 s: queue 3 waiting, 8 running; \
             8 of 10 workers busy now; source read 400 MB at 40 MB/s per worker (a read's file \
             source, store hits excluded)"
        );
        // Five seconds at one worker: the same bytes come at a fifth of the
        // rate over the interval, and all of it to the one worker (400 MB at
        // 80 MB/s, not at 40).
        assert_eq!(
            store_line(5.0, 0, 1, 1, 400_000_000),
            "dstorage streaming (LARP_STORE_STATS), last 5.0 s: queue 0 waiting, 1 running; \
             1 of 1 workers busy now; source read 400 MB at 80 MB/s per worker (a read's file \
             source, store hits excluded)"
        );
    }

    /// The figures are a switch's (`LARP_STORE_STATS`), forced either way
    /// here, as `texsend`'s counts test does: off, a read taken and finished
    /// adds nothing and no line comes of it; on, the same calls are the
    /// interval's figures, and a read that read nothing (a store hit, a
    /// memory source) adds no bytes. The first print has no interval behind
    /// it and says nothing either way.
    #[test]
    fn the_store_line_is_off_with_the_switch_off_and_on_with_it() {
        let _clean = Clean::take();
        let now = Instant::now();
        set_on_for_test(Some(false));
        assert!(
            !store_stats(),
            "the override is off; a latch here would make the next phase a lie"
        );
        let mut store = Store::default();
        assert!(!store.on, "the store took the switch that was off");
        store.started();
        store.finished(1_000_000, true);
        assert_eq!(store.line(now, 0, 10), "", "the first print has no interval");
        assert_eq!(
            store.line(now + Duration::from_secs(1), 0, 10),
            "",
            "nothing is counted with the switch off"
        );
        assert_eq!(store.bytes, 0, "no byte lands with the switch off");
        assert_eq!(store.running, 0, "no read is counted with the switch off");

        set_on_for_test(Some(true));
        assert!(store_stats(), "the override is on");
        let mut store = Store::default();
        assert!(store.on, "the store took the switch that was on");
        store.started();
        store.started();
        store.started();
        store.finished(400_000_000, true);
        store.finished(500_000_000, false);
        assert_eq!(store.running, 1, "the read still in flight is the pool's");
        assert_eq!(store.bytes, 400_000_000, "only the read that read adds bytes");
        assert_eq!(store.line(now, 3, 10), "", "the first print has no interval");
        let text = store.line(now + Duration::from_secs(1), 3, 10);
        assert!(
            text.starts_with("dstorage streaming (LARP_STORE_STATS), last 1.0 s: "),
            "the line names its switch and its interval: {text}"
        );
        assert!(text.contains("queue 3 waiting, 1 running;"), "{text}");
        assert!(text.contains("1 of 10 workers busy now"), "{text}");
        assert!(text.contains("source read 400 MB at 40 MB/s per worker"), "{text}");
        assert_eq!(store.bytes, 0, "the line takes the interval's bytes");
    }

    /// A second in which nothing was read and nothing waits has no line: an
    /// empty figure is not a finding, and the frame line already carries the
    /// frame rate. A queue that is waiting is a finding on its own.
    #[test]
    fn a_second_that_read_nothing_and_waits_for_nothing_has_no_line() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let mut store = Store::default();
        let now = Instant::now();
        assert_eq!(store.line(now, 0, 10), "");
        assert_eq!(store.line(now + Duration::from_secs(1), 0, 10), "");
        let text = store.line(now + Duration::from_secs(2), 4, 10);
        assert!(text.contains("queue 4 waiting, 0 running;"), "{text}");
        assert!(text.contains("source read 0 MB at 0 MB/s per worker"), "{text}");
    }

    /// The pool's start, once a run and in every build: the staging buffer it
    /// runs with and where that size came from, and the workers it started and
    /// whether the arm set them. Both arms were unprovable from a release log
    /// before this line — the staging size was a DEBUG line (and the wrong one
    /// when the title's request won), and no line carried the worker count. The
    /// three states of each are different strings, so a reader cannot mistake
    /// the environment's value for the title's.
    #[test]
    fn the_start_line_names_the_staging_its_source_and_the_workers() {
        assert_eq!(
            start_line(128 << 20, StagingFrom::Environment, 16, true),
            "dstorage pool start (once a run): staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB; \
             16 workers from LARP_DSTORAGE_WORKERS"
        );
        assert_eq!(
            start_line(32 << 20, StagingFrom::Title, 12, false),
            "dstorage pool start (once a run): staging 32.0 MiB from the title's request; \
             12 workers from this machine's default"
        );
        assert_eq!(
            start_line(32 << 20, StagingFrom::Default, 8, false),
            "dstorage pool start (once a run): staging 32.0 MiB from the console's default (the \
             title set none); 8 workers from this machine's default"
        );
        // The override wins wherever the title asks: the title's 32 MiB is not
        // what the pool runs with, and the line says which did.
        assert!(start_line(16 << 20, StagingFrom::Environment, 1, false).contains("16.0 MiB from LARP_DSTORAGE_STAGING_MB"));
    }
}
