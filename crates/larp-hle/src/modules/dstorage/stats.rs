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
//! the workers busy and the source read's rate, and — when a merge ran — the
//! requests it read against the reads it cost ([`MergeCount`]). They are one
//! INFO line a second under `LARP_STORE_STATS` (`larp_gpu::on_second`), so a
//! playable run — which the diagnostics build is not — can price the
//! streaming it slows down in. It is fed under the pool's own lock and times
//! nothing: the switch off costs the read path one predictable test of a
//! field.
//!
//! Beside it, under the same switch and from the same window, the phases'
//! line ([`split_line`]): what each phase of the read path cost over that
//! second, the reads that entered it, and the microseconds a read — with the
//! read's source bytes carried from the streaming line. Read, decompression
//! and landing are the three the arms left standing and a release build could
//! not separate; this is the diagnostics report's accounting (exclusive: a
//! phase inside another takes its own stretch and the outer resumes when it
//! ends) in the units a playable run can afford, and the read path pays it
//! only under the switch.
//!
//! Under that, still the same window, the CPU line ([`cpu_line`]): the CPU the
//! OS charged the pool's worker threads (`GetThreadTimes`) against the
//! worker-seconds they could have used, and the whole process's own
//! (`GetProcessTimes`) against one core. The phases measure wall time, so a
//! read's 2.6 ms in `read` is the same figure whether the worker was computing
//! or waiting its turn on a machine the title is saturating; this is the
//! figure that separates them, once a second, and it costs the read path
//! nothing at all.

use super::{
    Handles, Merge, ResolvedSeek, SeekArm, SeekSwitch, SeekWhy, StagingFrom, WorkerPriority,
};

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

/// The phases, in [`Phase`]'s order.
const PHASES: usize = 6;

/// The phases as the release line names them ([`split_line`]), in
/// [`Phase`]'s order — the order the diagnostics report prints the same six
/// words in, so a reader comparing a release line with that report has one
/// order to hold.
const PHASE_NAMES: [&str; PHASES] = ["read", "inflate", "unpack", "write", "store", "land"];

/// A window's phase figures: the nanoseconds each phase held a worker, the
/// reads that entered it, and the reads that ran.
///
/// The release line ([`split_line`]) and the diagnostics report's per-class
/// figures are the same accounting — exclusive, the phase a stretch ends in
/// charged it alone — so a release run's phases and a diagnostics run's are
/// comparable numbers in different units.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Split {
    /// Nanoseconds charged to each phase.
    ns: [u64; PHASES],
    /// Reads that entered each phase.
    entered: [u64; PHASES],
    /// Reads that finished in the window. A request refused before it ran
    /// (a page destination, an unsupported option) entered no phase and is
    /// not a read here.
    reads: u64,
}

impl Split {
    /// Adds a read's charges to the window's.
    fn add(&mut self, other: Split) {
        for (sum, n) in self.ns.iter_mut().zip(other.ns) {
            *sum = sum.saturating_add(n);
        }
        for (sum, n) in self.entered.iter_mut().zip(other.entered) {
            *sum = sum.saturating_add(n);
        }
        self.reads = self.reads.saturating_add(other.reads);
    }
}

/// What coalescing did over a window: the requests that entered the read path,
/// the reads (preads) they cost, and the bytes a merged read brought in for more
/// than one of them. The streaming line prints all four — the ratio computed
/// here, so a reader never divides by hand.
///
/// Kept by the pool's [`Store`], written under the pool's lock once a start:
/// with the switch off (`Store::on` false) nothing is added, and a window that
/// merged nothing prints no clause at all — a line saying `0 requests into 0
/// reads` would read as a merge that fired and bought nothing.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct MergeCount {
    pub(super) requests: u64,
    pub(super) reads: u64,
    pub(super) bytes: u64,
}

impl MergeCount {
    /// Requests a read, as the line prints it: nothing to divide by is zero and
    /// never a `NaN` or an `inf`.
    fn per_read(&self) -> f64 {
        if self.reads == 0 {
            return 0.0;
        }
        self.requests as f64 / self.reads as f64
    }

    /// Whether anything went through the merge in this window.
    fn any(&self) -> bool {
        self.requests > 0
    }
}

/// The CPU the OS accounts to a thread or a process: its own user and kernel
/// time, in the 100 ns units a `FILETIME` holds.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Cpu {
    pub(super) user: u64,
    pub(super) kernel: u64,
}

impl Cpu {
    /// This figure less `before` — the window between two samples. Each
    /// counter only grows, and a stretch is charged nothing where one did not
    /// (a handle the run closed, a platform that reset its clock): a saturated
    /// difference is a figure the OS did not give, and it must not read as one
    /// that wrapped to the far end of a `u64`'s hundred nanoseconds.
    fn since(self, before: Cpu) -> Cpu {
        Cpu {
            user: self.user.saturating_sub(before.user),
            kernel: self.kernel.saturating_sub(before.kernel),
        }
    }

    /// The line's figure: user and system together, which is the workers'
    /// share the brief asks for.
    fn total(self) -> u64 {
        self.user.saturating_add(self.kernel)
    }

    fn add(&mut self, other: Cpu) {
        self.user = self.user.saturating_add(other.user);
        self.kernel = self.kernel.saturating_add(other.kernel);
    }
}

/// One window's CPU, as the OS accounted it: the pool's worker threads summed
/// over the ones whose figure could be taken, against the wall they could have
/// used, and the whole process against the machine's cores.
///
/// This is the figure the phases' line cannot give on its own. A pool whose
/// workers charge the wall they had (`97% busy`) is a read path that burns CPU
/// and the phases' `read` is where it burns it; one that charges a fraction of
/// it while the phases' occupancy is near 1 is a pool being descheduled — the
/// workers were runnable and often not running — and the lever is priority or
/// cores, not the read.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct CpuWindow {
    /// The workers' CPU over the window, user and system, summed over the
    /// threads that could be read (`measured` of `started`).
    pub(super) threads: Cpu,
    /// How many of the pool's workers a figure was taken for: the wall's
    /// multiplier, and the count the line prints.
    pub(super) measured: usize,
    /// The workers the pool started: what `measured` is of.
    pub(super) started: usize,
    /// The whole process's CPU — every thread of it, the title's included —
    /// where the query answered. `None` prints "not measured", never a zero
    /// that would read as an idle process.
    pub(super) process: Option<Cpu>,
    /// The window's length, from the sampler's own clock.
    pub(super) seconds: f64,
    /// The cores this machine has: the process's own wall is the window times
    /// them.
    pub(super) cores: f64,
}

/// The phases' clock, one stretch per worker thread: the release line's
/// window ([`Split`]) and the diagnostics report's per-request figures are
/// read from it. Nothing here runs with the switch off — a release build's
/// `timed` tests the gate first, and the gate is one word — and nothing here
/// allocates.
mod split {
    use std::cell::Cell;
    use std::time::Instant;

    use super::{PHASES, Phase, Split};

    thread_local! {
        /// The phase this worker is in, and since when.
        static NOW: Cell<(Option<Phase>, Option<Instant>)> = const { Cell::new((None, None)) };
        /// Nanoseconds charged to each phase of the read it is running.
        static SPENT: Cell<[u64; PHASES]> = const { Cell::new([0; PHASES]) };
        /// Reads that entered each phase of the read it is running.
        static ENTERED: Cell<[u64; PHASES]> = const { Cell::new([0; PHASES]) };
        /// The phases the read it is running has entered, one bit each: one
        /// request enters `Store` twice (the lookup that misses, then the
        /// keep), and the line's count is the reads that entered a phase, not
        /// the entries, so it can never read higher than the reads.
        static SEEN: Cell<u8> = const { Cell::new(0) };
    }

    /// One bit a phase in [`SEEN`].
    const _: () = assert!(PHASES <= 8);

    /// Charges the stretch since the last boundary to the phase it was in,
    /// counts the entry of `next`, and makes `next` the phase from now.
    pub(super) fn boundary(next: Option<Phase>) -> Option<Phase> {
        let now = Instant::now();
        let (phase, since) = NOW.get();
        if let (Some(phase), Some(since)) = (phase, since) {
            let mut spent = SPENT.get();
            spent[phase as usize] += now.duration_since(since).as_nanos() as u64;
            SPENT.set(spent);
        }
        if let Some(next) = next {
            let bit: u8 = 1 << next as u8;
            if SEEN.get() & bit == 0 {
                SEEN.set(SEEN.get() | bit);
                let mut entered = ENTERED.get();
                entered[next as usize] += 1;
                ENTERED.set(entered);
            }
        }
        NOW.set((next, Some(now)));
        phase
    }

    /// The read's charges, taken whole: both arrays in one go, so the
    /// microseconds of a read and the entry that earned them cannot land on
    /// opposite sides of a line — a window's figures are one population
    /// ([`Store::line`](super::Store::line) takes its bytes the same way).
    pub(super) fn take() -> Split {
        let ns = SPENT.replace([0; PHASES]);
        let entered = ENTERED.replace([0; PHASES]);
        SEEN.set(0);
        let reads = u64::from(entered.iter().any(|&n| n > 0));
        Split { ns, entered, reads }
    }

    /// Nothing charged and no phase open: a clean thread for a test.
    #[cfg(test)]
    pub(super) fn clear() {
        NOW.set((None, None));
        SPENT.set([0; PHASES]);
        ENTERED.set([0; PHASES]);
        SEEN.set(0);
    }

    /// Whether the read path times its phases (`LARP_STORE_STATS`), as the
    /// pool's store took the switch: one relaxed load, which with the switch
    /// off is the whole of what a `timed` call costs. A diagnostics build
    /// times every phase already and has no gate.
    #[cfg(not(feature = "diagnostics"))]
    static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    #[cfg(not(feature = "diagnostics"))]
    pub(super) fn on() -> bool {
        ON.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Sets the gate from the switch the pool's store took, when it is made.
    #[cfg(not(feature = "diagnostics"))]
    pub(super) fn gate(on: bool) {
        ON.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// A diagnostics build times every phase already: the gate is the pool
    /// store's own (`Store::on`) and the read path has none.
    #[cfg(feature = "diagnostics")]
    pub(super) fn gate(_: bool) {}
}

#[cfg(feature = "diagnostics")]
pub(super) use on::*;

#[cfg(not(feature = "diagnostics"))]
pub(super) use off::*;

#[cfg(not(feature = "diagnostics"))]
mod off {
    use super::{Phase, Served, Split, split};

    /// When a request or status entry was submitted (nothing kept).
    #[derive(Clone, Copy)]
    pub(crate) struct Stamp;

    impl Stamp {
        pub(crate) fn now() -> Stamp {
            Stamp
        }
    }

    /// Runs `f` in `phase`, timed only under the switch (`LARP_STORE_STATS`):
    /// off, this is `f` and one relaxed load of the gate — no clock read, no
    /// wait, nothing allocated; on, two clock reads and two thread-local
    /// updates, and the entry counted.
    pub(crate) fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
        if !split::on() {
            return f();
        }
        let outer = split::boundary(Some(phase));
        let result = f();
        split::boundary(outer);
        result
    }
    pub(crate) fn started(_: Stamp) {}
    /// The longest a request waited in a queue before a worker took it.
    pub(crate) fn oldest(_: Stamp) {}
    /// The phases this read ran and the reads that entered each, taken at its
    /// end: the window's charge, handed to the pool's store under the lock
    /// that store is written and read under. With the switch off nothing was
    /// timed and there is nothing to take.
    pub(crate) fn finished(_: &super::super::Request, _: Served) -> Split {
        if !split::on() {
            return Split::default();
        }
        split::boundary(None);
        split::take()
    }
    pub(crate) fn status_written(_: Stamp) {}
    pub(crate) fn depth(_: usize) {}
    pub(crate) fn refused() {}
    /// Bytes a read asked its source for.
    pub(crate) fn read_bytes(_: u64) {}
}

/// The pool's worker threads and the process as the OS accounts their CPU: the
/// release line's [`CpuWindow`], one sample a second at the tick.
///
/// Nothing on a read's path, deliberately. A thread's times move in steps of
/// the system's clock tick (about 15.6 ms), so a call made per read would buy a
/// figure that hundreds of consecutive reads share, 1,224 times a second, and
/// pay a syscall for each of them to learn nothing. Once a second it is eleven
/// calls — one a worker, one for the process — against 1,224 reads, and the
/// window they divide is the one the phases print.
#[cfg(windows)]
pub(super) mod cpu {
    use std::sync::Mutex;
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{FILETIME, HANDLE};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThreadId, GetProcessTimes, GetThreadTimes, OpenThread,
        THREAD_QUERY_LIMITED_INFORMATION,
    };

    use super::{Cpu, CpuWindow};

    /// The pool's workers as handles to their threads, in the order they
    /// started. Each worker opens one on itself at its start ([`started`]) and
    /// none is closed: the pool lives as long as the process, and the tick must
    /// be able to name a thread it never saw start. Held as the handle's value
    /// so the list is `Send`; cast back where it is queried.
    static HANDLES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    /// What the last sample saw, and when: a window is the difference.
    struct Last {
        /// Each worker's figure at the last sample, in [`HANDLES`]' order.
        threads: Vec<Option<Cpu>>,
        process: Option<Cpu>,
        at: Option<Instant>,
    }

    static LAST: Mutex<Last> = Mutex::new(Last { threads: Vec::new(), process: None, at: None });

    /// A worker has begun: keeps a handle to its own thread, once, so a tick
    /// can ask the OS what CPU it was charged. With the switch off nothing is
    /// opened — the pool prints no line then either, so there is nothing a
    /// handle would be kept for.
    pub(crate) fn started() {
        if !super::store_stats() {
            return;
        }
        // SAFETY: `GetCurrentThreadId` names this thread, and `OpenThread` on
        // it answers a handle this run holds (never closed, as `HANDLES` says)
        // or null, which is checked below.
        let handle =
            unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, GetCurrentThreadId()) };
        if handle.is_null() {
            // A worker whose handle cannot be had still runs: the line counts
            // it among the threads it did not measure.
            return;
        }
        HANDLES.lock().unwrap_or_else(|e| e.into_inner()).push(handle as usize);
    }

    /// A zeroed `FILETIME`, for the queries' outputs a reader does not use.
    fn zero() -> FILETIME {
        FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }
    }

    /// A `FILETIME`'s 100 ns count.
    fn time(t: FILETIME) -> u64 {
        (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
    }

    /// A thread's CPU, user and kernel; `None` where the query failed — a
    /// thread that has ended, a handle this run did not open.
    fn thread(handle: usize) -> Option<Cpu> {
        let (mut created, mut exited, mut kernel, mut user) = (zero(), zero(), zero(), zero());
        // SAFETY: the handle is one `started` opened on a worker of this pool,
        // and the four pointers are initialized `FILETIME`s.
        let ok = unsafe { GetThreadTimes(handle as HANDLE, &mut created, &mut exited, &mut kernel, &mut user) };
        (ok != 0).then(|| Cpu { user: time(user), kernel: time(kernel) })
    }

    /// The whole process's CPU, user and kernel; `None` where the query failed.
    fn process() -> Option<Cpu> {
        let (mut created, mut exited, mut kernel, mut user) = (zero(), zero(), zero(), zero());
        // SAFETY: the pseudo-handle is this process and always has the right to
        // be queried; the four pointers are initialized `FILETIME`s.
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
        (ok != 0).then(|| Cpu { user: time(user), kernel: time(kernel) })
    }

    /// This tick's window: every worker's figure and the process's, less the
    /// last sample's. `None` on the tick that sets the baseline (there is no
    /// window behind it) and where no worker's handle was kept.
    pub(crate) fn sample() -> Option<CpuWindow> {
        // Outside the pool's lock, which eleven syscalls a second are not worth
        // holding it for: the workers' queue waits for a tick on nothing.
        let handles: Vec<usize> = HANDLES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let threads: Vec<Option<Cpu>> = handles.iter().map(|&handle| thread(handle)).collect();
        let process = process();
        let now = Instant::now();
        let (at, workers, measured, before_process) = {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            let at = last.at.replace(now);
            let mut workers = Cpu::default();
            let mut measured = 0;
            // A worker that opened its handle after the last sample has no
            // figure behind it and is not measured this window: the count the
            // line prints is the threads it could see, not the ones it guesses.
            for (now, before) in threads.iter().zip(&last.threads) {
                if let (Some(now), Some(before)) = (now, before) {
                    workers.add(now.since(*before));
                    measured += 1;
                }
            }
            let before_process = std::mem::replace(&mut last.process, process);
            last.threads = threads;
            (at, workers, measured, before_process)
        };
        Some(CpuWindow {
            threads: workers,
            measured,
            started: super::started_workers() as usize,
            process: process.zip(before_process).map(|(now, before)| now.since(before)),
            seconds: now.duration_since(at?).as_secs_f64(),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f64,
        })
    }
}

/// A host build has no pool: no thread to open a handle on, and no figures to
/// sample. The line is a Windows release's.
#[cfg(not(windows))]
pub(super) mod cpu {
    use super::CpuWindow;

    /// Nothing to keep a handle for.
    pub(crate) fn started() {}

    /// No window: the line prints nothing for it.
    pub(crate) fn sample() -> Option<CpuWindow> {
        None
    }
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
pub(super) fn set_on_for_test(on: Option<bool>) {
    ON_TEST.store(
        match on {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        },
        Relaxed,
    );
}

/// A clean slate for a test of the module's globals: the switch, and the
/// phases' gate and this thread's charges with it. Nothing else here outlives
/// a test.
#[cfg(test)]
fn reset_for_test() {
    ON_TEST.store(0, Relaxed);
    split::gate(false);
    split::clear();
}

/// The module's globals, clean for one test and clean again after it —
/// panics included — so no test's figures depend on the order the harness ran
/// them in. One test at a time on them.
#[cfg(test)]
pub(super) struct Clean(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl Clean {
    pub(super) fn take() -> Clean {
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

/// A count as the streaming line prints it: thousands grouped (`1,030`), so a
/// window's request and read counts can be read at a glance rather than
/// counted digit by digit. Rust's `format!` has no grouping of its own
/// (`{:,}` is Python's and does not compile).
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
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

/// The phases' line (`LARP_STORE_STATS`), printed beside the streaming line
/// under the same switch and from the same window: the reads that ran and
/// their source bytes, the microseconds in all and the microseconds a read,
/// then each phase's own — its microseconds in the window, the same divided
/// by the window's reads (so the six add up to what one read cost) and the
/// reads that entered it.
///
/// `bytes` is the streaming line's own figure (a read's file source, store
/// hits excluded); a read that read no file still enters phases and is still
/// a read here, so a window of store hits prints its phases and no streaming
/// line. Nanoseconds are printed as whole microseconds, truncated.
fn split_line(seconds: f64, bytes: u64, split: &Split) -> String {
    let us = |ns: u64| ns / 1_000;
    let per_read = |ns: u64| match split.reads {
        0 => 0.0,
        reads => ns as f64 / 1_000.0 / reads as f64,
    };
    let phases: Vec<String> = (0..PHASES)
        .map(|p| format!("{} {}, {:.0} ({})", PHASE_NAMES[p], us(split.ns[p]), per_read(split.ns[p]), split.entered[p]))
        .collect();
    let in_all: u64 = split.ns.iter().sum();
    format!(
        "dstorage phases (LARP_STORE_STATS), last {seconds:.1} s: reads {}, source read {:.0} MB, \
         {} us in all ({:.0} us a read); by phase, us in all and us a read (reads entering): {}",
        split.reads,
        mb(bytes),
        us(in_all),
        per_read(in_all),
        phases.join("; ")
    )
}

/// The CPU line (`LARP_STORE_STATS`), printed immediately under the phases'
/// and from the same window: what the OS charged the pool's worker threads
/// against the worker-seconds they could have used, and the whole process
/// against one core.
///
/// The figure the phases cannot give. Their `us in all` divided by the
/// window's worker-seconds is how much of the wall a worker spent *inside the
/// timed spans*; this is how much CPU it was charged for the whole second. The
/// two together are the finding: charged ≈ wall, and the read path burns CPU
/// (the phases say where); charged far under the wall while the phases'
/// occupancy is near 1, and the workers were runnable and often not running —
/// priority or cores, not the read.
///
/// Nothing here prints above the wall it is measured against. A thread's times
/// move in steps of the system's clock tick, so a sample can charge a step more
/// CPU than the window holds: the workers' figure and their share are capped at
/// the wall of the threads that were measured, and the process's at the
/// window's own cores. The user/system split is a split of what was charged, so
/// it stays a split of the whole wherever the cap bites. A window with no
/// length prints zeros, never a `NaN`.
pub(super) fn cpu_line(window: &CpuWindow) -> String {
    let secs = |t: u64| t as f64 / 1e7;
    let seconds = if window.seconds.is_finite() && window.seconds > 0.0 {
        window.seconds
    } else {
        0.0
    };
    // A thread can burn one core and no more, so the wall the measured workers
    // could have used is the window over their own count — not the pool's: a
    // worker whose handle was not taken is out of both sides of the division
    // and named by the count beside it.
    let wall = seconds * window.measured as f64;
    let charged = secs(window.threads.total());
    let total = charged.min(wall);
    let busy = if wall > 0.0 { total / wall * 100.0 } else { 0.0 };
    let share = |part: u64| {
        if charged > 0.0 && wall > 0.0 {
            secs(part) / charged * 100.0
        } else {
            0.0
        }
    };
    let cores = if window.cores >= 1.0 { window.cores } else { 1.0 };
    let process = match window.process {
        Some(process) => {
            let charge = secs(process.total()).min(seconds * cores);
            let core = if seconds > 0.0 { charge / seconds * 100.0 } else { 0.0 };
            format!("process {charge:.1} s ({core:.0}% of one core)")
        }
        None => "process cpu not measured".to_string(),
    };
    format!(
        "dstorage cpu (LARP_STORE_STATS), last {seconds:.1} s: workers {total:.1} s of {wall:.1} \
         worker-seconds ({busy:.0}% busy, {} of {} threads; user {:.0}%, system {:.0}%); {process}",
        window.measured,
        window.started,
        share(window.threads.user),
        share(window.threads.kernel)
    )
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
/// read them — and, when `LARP_DSTORAGE_COALESCE` merged anything in the
/// window, what that paid (`MergeCount`).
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
    merge: MergeCount,
) -> String {
    let mut line = format!(
        "dstorage streaming (LARP_STORE_STATS), last {seconds:.1} s: queue {waiting} waiting, \
         {running} running; {running} of {workers} workers busy now; source read {:.0} MB at \
         {:.0} MB/s per worker (a read's file source, store hits excluded)",
        mb(bytes),
        read_rate(bytes, seconds, workers)
    );
    // The merge's own figures, beside the per-read ones and from the same
    // window: what the read path was asked for, what it paid, and the bytes a
    // merged read brought in. Nothing merged prints nothing.
    if merge.any() {
        line.push_str(&format!(
            "; coalesced {} requests into {} reads ({:.2} a read), {:.0} MB in merged reads",
            thousands(merge.requests),
            thousands(merge.reads),
            merge.per_read(),
            mb(merge.bytes)
        ));
    }
    line
}

/// The pool's start, once a run and in every build (`LARP_STORE_STATS` or
/// not): the staging buffer it runs with and where that size came from, the
/// workers it started and whether the arm set them, the priority the workers
/// run at, and the read-handle arm *as resolved* — which handles the files
/// were given and the answer that chose them — which is the one thing about
/// them a release log can carry (`SetThreadPriority` has no line of its own,
/// and a handle per worker is opened by the title's own file, not by a call
/// with a name). The coalescing arm closes the line for the same reason: its
/// two bounds ([`merge_source`]) are what a release A/B of
/// `LARP_DSTORAGE_COALESCE` has to be able to read back.
///
/// The two staging arms had no line that could prove them: `LARP_DSTORAGE_STAGING_MB`
/// was applied and logged at **debug** only — and logged as what the title
/// asked for, not what was in force — and `LARP_DSTORAGE_WORKERS` was on no
/// line at all, so a release A/B could not say whether either took.
/// `LARP_DSTORAGE_SEEK_PENALTY` is on it for the same reason: an arm whose
/// switch the log cannot show is not a measurement. The why is on it because
/// `auto` is two arms: a run that printed only the switch's word could not
/// say whether the device was asked, what it answered, or which arm a failed
/// query fell back to.
pub(super) fn start_line(
    staging: u64,
    from: StagingFrom,
    workers: u64,
    workers_from_env: bool,
    priority: WorkerPriority,
    seek: &SeekSwitch,
    resolved: ResolvedSeek,
    merge: Merge,
) -> String {
    let workers_from = if workers_from_env { "LARP_DSTORAGE_WORKERS" } else { "this machine's default" };
    format!(
        "dstorage pool start (once a run): staging {:.1} MiB from {}; {workers} workers from \
         {workers_from}; priority {} (LARP_DSTORAGE_PRIORITY); {}; {}",
        staging as f64 / 1_048_576.0,
        staging_source(from),
        priority.word(),
        seek_clause(seek, resolved),
        merge_source(merge)
    )
}

/// The start line's clause for the coalescing arm: whether one read serves a
/// run of contiguous requests, and the two bounds it runs with — so a release
/// log says which arm ran, what a merge may reach, and what a head that has
/// waited too long does, without a reader holding the defaults in their head.
fn merge_source(merge: Merge) -> String {
    if !merge.on() {
        return "coalesce off, one read a request (LARP_DSTORAGE_COALESCE)".to_string();
    }
    format!(
        "coalesce on: up to {} KiB a read, a head waited over {} us reads alone (LARP_DSTORAGE_COALESCE)",
        merge.bytes >> 10,
        merge.wait_us
    )
}

/// The start line's clause for the read-handle arm: which one the files were
/// given, *why* it was given (the answer it was chosen on), and the word it
/// refused if it refused one — so a release log proves which arm ran, and
/// why, without a second line. A typo reads as a refusal rather than as the
/// arm meant, and an `auto` that could not ask the volume says so instead of
/// reading as a choice nobody made.
pub(super) fn seek_clause(seek: &SeekSwitch, resolved: ResolvedSeek) -> String {
    let arm = seek.arm.word();
    let handles = match resolved.handles {
        Handles::One => "one handle for the pool",
        Handles::PerWorker => "a handle per worker",
    };
    let why = match resolved.why {
        SeekWhy::Forced => "forced",
        SeekWhy::VolumeSeekPenalty => "the volume reports a seek penalty",
        SeekWhy::VolumeNoSeekPenalty => "the volume reports no seek penalty",
        SeekWhy::DeviceRotational => "LARP_DSTORAGE_DEVICE says the store is on a spinning disk",
        SeekWhy::DeviceSolidState => "LARP_DSTORAGE_DEVICE says the store is on an SSD",
        SeekWhy::QueryFailed => "query failed",
        SeekWhy::ReaderLimit => "a handle per worker would not open (the host's handle limit)",
        SeekWhy::NotAskedYet => "no file was opened yet to ask",
    };
    match (seek.refused.as_deref(), resolved.why) {
        (Some(refused), _) => format!(
            "seek penalty {arm}, {refused:?} refused: none of auto, none, seek; {handles}, {why} \
             (LARP_DSTORAGE_SEEK_PENALTY)"
        ),
        (None, SeekWhy::Forced) if seek.arm == SeekArm::Seek => {
            format!("seek penalty {arm}, forced: {handles}, the control (LARP_DSTORAGE_SEEK_PENALTY)")
        }
        (None, SeekWhy::Forced) => format!("seek penalty {arm}, forced: {handles} (LARP_DSTORAGE_SEEK_PENALTY)"),
        (None, _) => format!("seek penalty {arm}: {handles}, {why} (LARP_DSTORAGE_SEEK_PENALTY)"),
    }
}

/// Where a staging size came from, as the lines name it.
fn staging_source(from: StagingFrom) -> &'static str {
    match from {
        StagingFrom::Environment => "LARP_DSTORAGE_STAGING_MB",
        StagingFrom::Title => "the title's request",
        StagingFrom::Default => "the console's default (the title set none)",
    }
}

/// The start line's later printing: the staging the pool now runs with and
/// where it came from, after a title changed its request once the pool was
/// running. The first line says the pool's start and the workers; a change is
/// not the start, and this line does not claim it is.
fn staging_line(staging: u64, from: StagingFrom) -> String {
    format!(
        "dstorage staging changed after the pool started: {:.1} MiB from {}",
        staging as f64 / 1_048_576.0,
        staging_source(from)
    )
}

/// What a per-second tick prints of the pool's start: the start line on the
/// first tick (`printed` is `None`), a line naming the new staging when the
/// description's `generation` has moved past the one last printed, and
/// nothing when neither. `printed` is the generation the last line named.
///
/// The line is printed once and asserted by every arm, so it must not go on
/// asserting a source the pool has left: a title's `SetStagingBufferSize`
/// after the first tick made "the title set none" false while the pool ran
/// with the title's size.
pub(super) fn start_line_for(
    printed: Option<u64>,
    generation: u64,
    staging: u64,
    from: StagingFrom,
    workers: u64,
    workers_from_env: bool,
    priority: WorkerPriority,
    seek: &SeekSwitch,
    resolved: ResolvedSeek,
    merge: Merge,
) -> Option<String> {
    match printed {
        None => Some(start_line(staging, from, workers, workers_from_env, priority, seek, resolved, merge)),
        Some(printed) if printed == generation => None,
        Some(_) => Some(staging_line(staging, from)),
    }
}

/// A tick's lines, both from one window taken once: the streaming line
/// ([`store_line`]) and the phases' beside it ([`split_line`]). Either can be
/// empty — a window with nothing to say says nothing.
pub(super) struct Lines {
    pub(super) store: String,
    pub(super) phases: String,
}

/// What the release line reads: the reads running, the source bytes they read
/// since the last line and what their phases cost. Kept in the pool's own
/// struct (`Lanes`), so every figure but the phases is a plain field written
/// under a lock the scheduler already holds — no clock, no atomic, nothing
/// per byte. With the switch off the fields are never written and the read
/// path pays one test of the `on` field, which is also the phases' gate.
pub(super) struct Store {
    /// The switch, read once when the pool is made.
    on: bool,
    /// Starts running: a worker takes one and runs every read a merge gave it
    /// before it takes another, so this is workers busy and not reads.
    running: usize,
    /// The window's coalescing figures ([`MergeCount`]), written once a start
    /// with the bytes above and from the same window.
    merge: MergeCount,
    /// Source bytes the reads that finished in the interval read: a file
    /// source each, counted whole as `read_into` asks for it (a read that
    /// failed part-way counted).
    bytes: u64,
    /// This window's phase charges: written with `bytes`, under the same
    /// lock, and taken with them ([`Store::line`]).
    split: Split,
    /// When a line last took the interval: its start.
    at: Option<Instant>,
}

impl Default for Store {
    fn default() -> Store {
        let on = store_stats();
        // The read path's own gate, from the same switch the store keeps, so
        // a `timed` call with it off is the call and one load.
        split::gate(on);
        Store {
            on,
            running: 0,
            merge: MergeCount::default(),
            bytes: 0,
            split: Split::default(),
            at: None,
        }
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
    /// its file — a store hit and a memory source read nothing. `split` is
    /// what its phases cost, from `stats::finished`, and it lands here under
    /// the same lock, so no line can take the bytes without the microseconds
    /// that were spent reading them.
    ///
    /// The worker's own count moves in [`Store::ended`], not here: a merge runs
    /// several reads in one worker, and a line that counted reads would say the
    /// pool was busier than it has workers.
    pub(super) fn finished(&mut self, source: u64, read: bool, split: Split) {
        if self.on {
            if read {
                self.bytes = self.bytes.saturating_add(source);
            }
            self.split.add(split);
        }
    }

    /// A start's reads have all finished: one worker fewer is running.
    pub(super) fn ended(&mut self) {
        if self.on {
            self.running = self.running.saturating_sub(1);
        }
    }

    /// A start of `requests` requests cost `reads` reads, `bytes` of them in a
    /// merged read: the window's coalescing figures, added under the lock the
    /// line takes them under.
    pub(super) fn merged(&mut self, requests: u64, reads: u64, bytes: u64) {
        if self.on {
            self.merge.requests = self.merge.requests.saturating_add(requests);
            self.merge.reads = self.merge.reads.saturating_add(reads);
            self.merge.bytes = self.merge.bytes.saturating_add(bytes);
        }
    }

    /// The lines for the interval ending at `now`, each empty where there is
    /// none: the first print has no interval behind it, a second that read
    /// nothing and waits for nothing is no finding, and a second in which no
    /// read ran has no phases.
    pub(super) fn line(&mut self, now: Instant, waiting: usize, workers: u64) -> Lines {
        let mut lines = Lines { store: String::new(), phases: String::new() };
        if !self.on {
            return lines;
        }
        let Some(elapsed) = self.at.replace(now).map(|before| now.duration_since(before)) else {
            return lines;
        };
        // The window, taken whole: the bytes and the phases leave the store
        // together, so the microseconds of a read are divided by the reads of
        // the window they were spent in.
        let bytes = std::mem::take(&mut self.bytes);
        let split = std::mem::take(&mut self.split);
        let merge = std::mem::take(&mut self.merge);
        let seconds = elapsed.as_secs_f64();
        if bytes > 0 || waiting > 0 || self.running > 0 {
            lines.store = store_line(seconds, waiting, self.running, workers, bytes, merge);
        }
        if split.reads > 0 {
            lines.phases = split_line(seconds, bytes, &split);
        }
        lines
    }
}

#[cfg(feature = "diagnostics")]
mod on {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;

    use super::super::{BCPACK, MEMORY_SOURCE, Request, ZLIB, store};
    use super::{PHASES, Phase, Served, Split, mb, phase_line, split};

    /// When a request or status entry was submitted.
    #[derive(Clone, Copy)]
    pub(crate) struct Stamp(Instant);

    impl Stamp {
        pub(crate) fn now() -> Stamp {
            Stamp(Instant::now())
        }
    }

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

    /// Runs `f` in `phase`; a phase inside it takes its own stretch. The
    /// clock and the charges are the shared module's ([`split`]) — the
    /// release line reads the same ones.
    pub(crate) fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
        let outer = split::boundary(Some(phase));
        let result = f();
        split::boundary(outer);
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

    /// A worker has run `request`; the phases it ran, for the release line's
    /// window as for this report's own totals.
    pub(crate) fn finished(request: &Request, served: Served) -> Split {
        split::boundary(None);
        let took = split::take();
        let spent = took.ns;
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
                return took;
            }
        };
        SERVED_N[served].fetch_add(1, Relaxed);
        SERVED_BYTES[served].fetch_add(bytes, Relaxed);
        for (sum, ns) in PHASE_NS[served].iter().zip(spent) {
            sum.fetch_add(ns, Relaxed);
        }
        took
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

    use super::super::{
        DeviceClass, MERGE_BYTES, MERGE_WAIT_US, Merge, ReaderProbe, Request, ResolvedSeek, SeekArm, SeekSwitch,
        StagingFrom, WorkerPriority, resolve_seek, seek_switch,
    };
    use super::{
        Clean, MergeCount, PHASE_NAMES, PHASES, Phase, Served, Split, Store, finished,
        merge_source, phase_line, read_rate, set_on_for_test, split_line, start_line, start_line_for, store_line,
        store_stats, timed,
    };
    use super::{Cpu, CpuWindow, cpu_line};

    /// The read-handle switch unset: the arm a run gets when nothing asks for
    /// another (`LARP_DSTORAGE_SEEK_PENALTY`).
    fn auto() -> SeekSwitch {
        seek_switch(None)
    }

    /// The arm that switch resolves to when nothing answered — Wine's ioctl
    /// failing, no device class — which is the shape every line below is
    /// built with. The clause's own cases are the axis of
    /// `the_start_line_names_the_read_handle_arm_and_why_it_took_it`.
    fn resolved(switch: &SeekSwitch) -> ResolvedSeek {
        resolve_seek(switch.arm, None, DeviceClass::Unknown, ReaderProbe::NotProbed)
    }

    /// `start_line` on this host's arm: a test about the staging, the workers
    /// or the priority says nothing about the handles twice, and nothing
    /// about coalescing, which the switch leaves off.
    fn started(staging: u64, from: StagingFrom, workers: u64, env: bool, priority: WorkerPriority) -> String {
        start_line(staging, from, workers, env, priority, &auto(), resolved(&auto()), Merge::OFF)
    }

    /// `start_line_for` with the same pair, at the priority the caller names
    /// (the tick's line carries it, so a caller that varies nothing else
    /// still says which arm it means).
    fn tick(
        printed: Option<u64>,
        generation: u64,
        staging: u64,
        from: StagingFrom,
        workers: u64,
        env: bool,
        priority: WorkerPriority,
    ) -> Option<String> {
        start_line_for(
            printed,
            generation,
            staging,
            from,
            workers,
            env,
            priority,
            &auto(),
            resolved(&auto()),
            Merge::OFF,
        )
    }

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
            store_line(1.0, 3, 8, 10, 400_000_000, MergeCount::default()),
            "dstorage streaming (LARP_STORE_STATS), last 1.0 s: queue 3 waiting, 8 running; \
             8 of 10 workers busy now; source read 400 MB at 40 MB/s per worker (a read's file \
             source, store hits excluded)"
        );
        // Five seconds at one worker: the same bytes come at a fifth of the
        // rate over the interval, and all of it to the one worker (400 MB at
        // 80 MB/s, not at 40).
        assert_eq!(
            store_line(5.0, 0, 1, 1, 400_000_000, MergeCount::default()),
            "dstorage streaming (LARP_STORE_STATS), last 5.0 s: queue 0 waiting, 1 running; \
             1 of 1 workers busy now; source read 400 MB at 80 MB/s per worker (a read's file \
             source, store hits excluded)"
        );
    }

    /// What coalescing paid, on the line a run reads: the requests that
    /// entered the read path, the reads they cost, the ratio and the bytes a
    /// merged read brought in — beside the per-read figures, from the same
    /// window, and absent when nothing merged.
    #[test]
    fn the_store_line_names_what_coalescing_paid_beside_the_per_read_figures() {
        let merged = MergeCount { requests: 1_030, reads: 902, bytes: 8_000_000 };
        let line = store_line(1.0, 274, 10, 10, 54_000_000, merged);
        assert!(
            line.starts_with("dstorage streaming (LARP_STORE_STATS), last 1.0 s: queue 274 waiting, 10 running; \
             10 of 10 workers busy now; source read 54 MB at 5 MB/s per worker"),
            "the per-read figures come first and unchanged: {line}"
        );
        assert!(
            line.ends_with("; coalesced 1,030 requests into 902 reads (1.14 a read), 8 MB in merged reads"),
            "and the merge's own figures after them: {line}"
        );
        // Nothing merged is no clause at all: a line that said `0 requests
        // into 0 reads` would read as a merge that never fired.
        let plain = store_line(1.0, 274, 10, 10, 54_000_000, MergeCount::default());
        assert_eq!(
            plain,
            "dstorage streaming (LARP_STORE_STATS), last 1.0 s: queue 274 waiting, 10 running; \
             10 of 10 workers busy now; source read 54 MB at 5 MB/s per worker (a read's file \
             source, store hits excluded)"
        );
        // A window that issued no read at all divides by nothing rather than
        // by a zero: a ratio is never `inf`.
        let none = store_line(1.0, 0, 0, 10, 0, MergeCount { requests: 4, reads: 0, bytes: 0 });
        assert!(none.contains("coalesced 4 requests into 0 reads (0.00 a read), 0 MB in merged reads"), "{none}");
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
        store.finished(1_000_000, true, Split::default());
        store.ended();
        assert_eq!(store.line(now, 0, 10).store, "", "the first print has no interval");
        assert_eq!(
            store.line(now + Duration::from_secs(1), 0, 10).store,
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
        store.finished(400_000_000, true, Split::default());
        store.finished(500_000_000, false, Split::default());
        store.ended();
        store.ended();
        assert_eq!(store.running, 1, "the start still in flight is the pool's");
        assert_eq!(store.bytes, 400_000_000, "only the read that read adds bytes");
        assert_eq!(store.line(now, 3, 10).store, "", "the first print has no interval");
        let text = store.line(now + Duration::from_secs(1), 3, 10).store;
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
        assert_eq!(store.line(now, 0, 10).store, "");
        assert_eq!(store.line(now + Duration::from_secs(1), 0, 10).store, "");
        let text = store.line(now + Duration::from_secs(2), 4, 10).store;
        assert!(text.contains("queue 4 waiting, 0 running;"), "{text}");
        assert!(text.contains("source read 0 MB at 0 MB/s per worker"), "{text}");
    }

    /// The pool's start, once a run and in every build: the staging buffer it
    /// runs with and where that size came from, the workers it started and
    /// whether the arm set them, the priority they run at, and the read
    /// handles they were given. Both staging arms were unprovable from a
    /// release log before this line — the staging size was a DEBUG line (and
    /// the wrong one when the title's request won), and no line carried the
    /// worker count. The three states of each are different strings, so a
    /// reader cannot mistake the environment's value for the title's.
    #[test]
    fn the_start_line_names_the_staging_its_source_and_the_workers() {
        assert_eq!(
            started(128 << 20, StagingFrom::Environment, 16, true, WorkerPriority::Normal),
            "dstorage pool start (once a run): staging 128.0 MiB from LARP_DSTORAGE_STAGING_MB; \
             16 workers from LARP_DSTORAGE_WORKERS; priority normal (LARP_DSTORAGE_PRIORITY); \
             seek penalty auto: a handle per worker, query failed (LARP_DSTORAGE_SEEK_PENALTY); \
             coalesce off, one read a request (LARP_DSTORAGE_COALESCE)"
        );
        assert_eq!(
            started(32 << 20, StagingFrom::Title, 12, false, WorkerPriority::Normal),
            "dstorage pool start (once a run): staging 32.0 MiB from the title's request; \
             12 workers from this machine's default; priority normal (LARP_DSTORAGE_PRIORITY); \
             seek penalty auto: a handle per worker, query failed (LARP_DSTORAGE_SEEK_PENALTY); \
             coalesce off, one read a request (LARP_DSTORAGE_COALESCE)"
        );
        assert_eq!(
            started(32 << 20, StagingFrom::Default, 8, false, WorkerPriority::Normal),
            "dstorage pool start (once a run): staging 32.0 MiB from the console's default (the \
             title set none); 8 workers from this machine's default; priority normal (LARP_DSTORAGE_PRIORITY); \
             seek penalty auto: a handle per worker, query failed (LARP_DSTORAGE_SEEK_PENALTY); \
             coalesce off, one read a request (LARP_DSTORAGE_COALESCE)"
        );
        // The override wins wherever the title asks: the title's 32 MiB is not
        // what the pool runs with, and the line says which did.
        assert!(
            started(16 << 20, StagingFrom::Environment, 1, false, WorkerPriority::Normal)
                .contains("16.0 MiB from LARP_DSTORAGE_STAGING_MB")
        );
    }

    /// The start line names the priority the pool applied, and the two arms
    /// are that word and nothing else: the old arm (`below`) reads as itself
    /// and the default reads `normal`, so an A/B can prove from the log which
    /// one a run's workers were started at — the one figure of this change a
    /// release log can carry, since `SetThreadPriority` has none.
    #[test]
    fn the_start_line_names_the_priority_the_pool_applied() {
        let normal = started(32 << 20, StagingFrom::Default, 10, false, WorkerPriority::Normal);
        let below = started(32 << 20, StagingFrom::Default, 10, false, WorkerPriority::Below);
        assert!(normal.contains("; priority normal (LARP_DSTORAGE_PRIORITY)"), "{normal}");
        assert!(below.contains("; priority below (LARP_DSTORAGE_PRIORITY)"), "{below}");
        // One line, and the priority is the only difference: a second line,
        // or a word that moved with something else, is a different finding.
        assert_eq!(normal.lines().count(), 1, "{normal}");
        assert_eq!(normal.replace("priority normal", "priority below"), below);
    }

    /// The start line names the read-handle arm the files were given, *why*,
    /// and the word a bad switch refused — so a run reads which arm it got
    /// and on whose answer, and `auto` cannot print as a choice nobody made.
    /// The three arms are three different strings, and `auto`'s clause is
    /// different for each answer it could have had. The clause is no longer
    /// the line's end: the coalescing arm's follows it, so each of these is
    /// asserted *in* the line (`contains`), not as its tail.
    #[test]
    fn the_start_line_names_the_read_handle_arm_and_why_it_took_it() {
        let line = |switch: SeekSwitch, resolved: ResolvedSeek| {
            start_line(32 << 20, StagingFrom::Default, 10, false, WorkerPriority::Normal, &switch, resolved, Merge::OFF)
        };
        // The arm this host gets: the ioctl failed, nothing else answered.
        let auto_line = line(auto(), resolved(&auto()));
        assert!(
            auto_line.contains("; seek penalty auto: a handle per worker, query failed (LARP_DSTORAGE_SEEK_PENALTY);"),
            "{auto_line}"
        );
        // The three answers `auto` can act on, each its own reason: the
        // volume's property both ways, and the host's device class where the
        // volume did not answer.
        for (case, expected) in [
            (
                resolve_seek(SeekArm::Auto, Some(true), DeviceClass::Unknown, ReaderProbe::NotProbed),
                "; seek penalty auto: one handle for the pool, the volume reports a seek penalty \
                 (LARP_DSTORAGE_SEEK_PENALTY);",
            ),
            (
                resolve_seek(SeekArm::Auto, Some(false), DeviceClass::Unknown, ReaderProbe::NotProbed),
                "; seek penalty auto: a handle per worker, the volume reports no seek penalty \
                 (LARP_DSTORAGE_SEEK_PENALTY);",
            ),
            (
                resolve_seek(SeekArm::Auto, None, DeviceClass::SolidState, ReaderProbe::Opened),
                "; seek penalty auto: a handle per worker, LARP_DSTORAGE_DEVICE says the store is on an SSD \
                 (LARP_DSTORAGE_SEEK_PENALTY);",
            ),
            (
                resolve_seek(SeekArm::Auto, None, DeviceClass::Rotational, ReaderProbe::NotProbed),
                "; seek penalty auto: one handle for the pool, LARP_DSTORAGE_DEVICE says the store is on a \
                 spinning disk (LARP_DSTORAGE_SEEK_PENALTY);",
            ),
            (
                resolve_seek(SeekArm::Auto, None, DeviceClass::Unknown, ReaderProbe::Refused),
                "; seek penalty auto: one handle for the pool, a handle per worker would not open (the host's \
                 handle limit) (LARP_DSTORAGE_SEEK_PENALTY);",
            ),
        ] {
            let text = line(auto(), case);
            assert!(text.contains(expected), "expected {expected:?} in {text:?}");
        }
        let none_switch = seek_switch(Some("none"));
        let none_resolved = resolve_seek(SeekArm::NoSeek, None, DeviceClass::Unknown, ReaderProbe::Opened);
        let none = line(none_switch, none_resolved);
        assert!(
            none.contains("; seek penalty none, forced: a handle per worker (LARP_DSTORAGE_SEEK_PENALTY);"),
            "{none}"
        );
        let seek_switch_word = seek_switch(Some("seek"));
        let seek_resolved = resolve_seek(SeekArm::Seek, None, DeviceClass::Unknown, ReaderProbe::NotProbed);
        let seek = line(seek_switch_word, seek_resolved);
        assert!(
            seek.contains(
                "; seek penalty seek, forced: one handle for the pool, the control (LARP_DSTORAGE_SEEK_PENALTY);"
            ),
            "{seek}"
        );
        // Refused: the word as given, the words it could have been, and the
        // arm the run actually took.
        let refused_switch = seek_switch(Some("nnoe"));
        let refused_resolved = resolved(&refused_switch);
        let refused = line(refused_switch, refused_resolved);
        assert!(
            refused.contains(
                "; seek penalty auto, \"nnoe\" refused: none of auto, none, seek; a handle per worker, query \
                 failed (LARP_DSTORAGE_SEEK_PENALTY);"
            ),
            "{refused}"
        );
        assert_eq!(SeekArm::Auto.word(), "auto", "the refused arm prints as itself");
    }

    /// The read-handle clause sits in the line as one of two arms' clauses:
    /// each arm's word and the handles it names are *closed* by `;` and the
    /// coalescing arm's clause follows — so a reader can still cut the line
    /// at its semicolons and read the arms apart, which a clause that ran
    /// into the next one would not allow. The forced arms are one clause
    /// differing only in their word and what they name.
    #[test]
    fn the_start_line_names_the_read_handle_arm_and_the_word_it_refused() {
        let line = |switch: SeekSwitch| {
            start_line(
                32 << 20,
                StagingFrom::Default,
                10,
                false,
                WorkerPriority::Normal,
                &switch,
                resolved(&switch),
                Merge::OFF,
            )
        };
        // `auto`, on this host: the query failed and the arm fell back.
        let auto_line = line(auto());
        assert!(
            auto_line.contains("; seek penalty auto: a handle per worker, query failed (LARP_DSTORAGE_SEEK_PENALTY);"),
            "{auto_line}"
        );
        assert!(
            auto_line.ends_with("; coalesce off, one read a request (LARP_DSTORAGE_COALESCE)"),
            "the coalescing arm closes the line: {auto_line}"
        );
        // The two forced arms: the word, and the handles each names.
        let none = line(seek_switch(Some("none")));
        assert!(
            none.contains("; seek penalty none, forced: a handle per worker (LARP_DSTORAGE_SEEK_PENALTY);"),
            "{none}"
        );
        let seek = line(seek_switch(Some("seek")));
        assert!(
            seek.contains(
                "; seek penalty seek, forced: one handle for the pool, the control (LARP_DSTORAGE_SEEK_PENALTY);"
            ),
            "{seek}"
        );
        assert_ne!(none, seek, "the two forced arms are two different lines");
        // Refused: the word as given, the words it could have been, and the
        // arm the run actually took.
        let refused_switch = seek_switch(Some("nnoe"));
        let refused = line(refused_switch);
        assert!(
            refused.contains(
                "; seek penalty auto, \"nnoe\" refused: none of auto, none, seek; a handle per worker, query \
                 failed (LARP_DSTORAGE_SEEK_PENALTY);"
            ),
            "{refused}"
        );
        assert_eq!(SeekArm::Auto.word(), "auto", "the refused arm prints as itself");
    }

    /// The start line names the coalescing arm and the two bounds it runs
    /// with: off is one read a request, on is the arm with its byte cap and
    /// its wait cap — so a release log says which one ran without a reader
    /// holding the defaults in their head.
    #[test]
    fn the_start_line_names_the_coalescing_arm_and_its_two_bounds() {
        assert_eq!(
            merge_source(Merge::OFF),
            "coalesce off, one read a request (LARP_DSTORAGE_COALESCE)"
        );
        assert_eq!(
            merge_source(Merge { bytes: MERGE_BYTES, wait_us: MERGE_WAIT_US }),
            "coalesce on: up to 256 KiB a read, a head waited over 2000 us reads alone \
             (LARP_DSTORAGE_COALESCE)"
        );
        assert!(
            start_line(
                32 << 20,
                StagingFrom::Default,
                10,
                false,
                WorkerPriority::Normal,
                &auto(),
                resolved(&auto()),
                Merge::OFF
            )
            .contains("; coalesce off, one read a request"),
            "the off arm is named"
        );
    }

    /// A request for the calls that take one. Nothing these counters keep
    /// reads it — the release path ignores it, the diagnostics report counts
    /// its kind and size — and these tests are about which phase was charged.
    fn request() -> Request {
        Request {
            options: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: 4096,
            source: std::ptr::null(),
            offset: 0,
            source_size: 1024,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        }
    }

    /// Every phase the read path times is on the line, in `Phase`'s own
    /// order, with three figures each: the microseconds it held a worker over
    /// the window, the same divided by the window's reads, and the reads that
    /// entered it. Asserted whole, so a swap of two phases, of a phase's two
    /// figures, or of its entry count for its time, is a different string.
    #[test]
    fn the_split_line_names_every_phase_with_its_time_and_the_reads_that_entered_it() {
        // The names are the enum's, in its order: a variant added to `Phase`
        // and not named here, or named out of order, is a line that lies.
        assert_eq!(PHASE_NAMES[Phase::Read as usize], "read");
        assert_eq!(PHASE_NAMES[Phase::Inflate as usize], "inflate");
        assert_eq!(PHASE_NAMES[Phase::Unpack as usize], "unpack");
        assert_eq!(PHASE_NAMES[Phase::Write as usize], "write");
        assert_eq!(PHASE_NAMES[Phase::Store as usize], "store");
        assert_eq!(PHASE_NAMES[Phase::Land as usize], "land");
        assert_eq!(PHASE_NAMES.len(), PHASES, "one name a phase");

        let window = Split {
            ns: [8_100_000_000, 3_200_000_000, 0, 1_900_000_000, 600_000_000, 500_000_000],
            entered: [480, 300, 0, 480, 120, 470],
            reads: 500,
        };
        assert_eq!(
            split_line(1.0, 512_000_000, &window),
            "dstorage phases (LARP_STORE_STATS), last 1.0 s: reads 500, source read 512 MB, \
             14300000 us in all (28600 us a read); by phase, us in all and us a read (reads \
             entering): read 8100000, 16200 (480); inflate 3200000, 6400 (300); unpack 0, 0 (0); \
             write 1900000, 3800 (480); store 600000, 1200 (120); land 500000, 1000 (470)"
        );
    }

    /// A phase no read entered keeps its clause, with a zero and an empty
    /// count: the six phases are the line's grammar, not the window's luck, so
    /// a reader comparing two windows can see which phase stopped running. The
    /// window here is the one the switch exists for — reads the store served,
    /// which read no file — and it still prints a bytes figure of 0.
    #[test]
    fn a_phase_that_ran_in_no_read_prints_its_own_zero() {
        let window = Split {
            ns: [0, 0, 0, 0, 1_000_000, 0],
            entered: [0, 0, 0, 0, 1, 0],
            reads: 1,
        };
        assert_eq!(
            split_line(1.0, 0, &window),
            "dstorage phases (LARP_STORE_STATS), last 1.0 s: reads 1, source read 0 MB, 1000 us in \
             all (1000 us a read); by phase, us in all and us a read (reads entering): read 0, 0 \
             (0); inflate 0, 0 (0); unpack 0, 0 (0); write 0, 0 (0); store 1000, 1000 (1); land 0, 0 (0)"
        );
    }

    /// The per-read figure divides every phase by the reads that finished in
    /// the window, not by that phase's own entries: a phase entered once over
    /// two reads carries the read's share of it, so the six figures add up to
    /// what one read cost and the entries say how often each ran.
    #[test]
    fn the_split_line_divides_every_phase_by_the_windows_reads() {
        let window = Split {
            ns: [2_000_000, 0, 0, 0, 0, 1_000_000],
            entered: [2, 0, 0, 0, 0, 1],
            reads: 2,
        };
        let text = split_line(2.0, 2_000_000, &window);
        assert!(text.contains("last 2.0 s: reads 2, source read 2 MB, 3000 us in all (1500 us a read)"), "{text}");
        assert!(text.contains("read 2000, 1000 (2)"), "two reads, 2 ms in the read: {text}");
        assert!(text.contains("land 1000, 500 (1)"), "one entry, both reads' share: {text}");
    }

    /// An empty window: the formatter is total (a zeroed window prints zeros,
    /// never a NaN from a division by no reads), and the pool prints no phases
    /// line for it — a second with no read is not a finding, and neither is a
    /// per-read figure with no reads behind it.
    #[test]
    fn an_empty_window_prints_no_phases_line() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        assert_eq!(
            split_line(1.0, 0, &Split::default()),
            "dstorage phases (LARP_STORE_STATS), last 1.0 s: reads 0, source read 0 MB, 0 us in all \
             (0 us a read); by phase, us in all and us a read (reads entering): read 0, 0 (0); \
             inflate 0, 0 (0); unpack 0, 0 (0); write 0, 0 (0); store 0, 0 (0); land 0, 0 (0)"
        );
        let mut store = Store::default();
        let now = Instant::now();
        assert_eq!(store.line(now, 0, 10).phases, "", "the first print has no interval");
        assert_eq!(store.line(now + Duration::from_secs(1), 0, 10).phases, "", "an idle second has no line");
    }

    /// The counters follow `timed`: a phase's own call charges its phase and
    /// no other, its microseconds are the stretch's, the phases it did not run
    /// keep their zeros, and the read is one read however many phases it
    /// entered. A line takes the window whole, so the next one starts at zero.
    #[test]
    fn a_counter_is_charged_when_its_phase_runs_and_not_otherwise() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let mut store = Store::default();
        let now = Instant::now();
        assert_eq!(store.line(now, 0, 10).phases, "", "the first print has no interval");

        timed(Phase::Inflate, || std::thread::sleep(Duration::from_millis(2)));
        let split = finished(&request(), Served::Decoded);
        store.finished(1024, true, split);
        let text = store.line(now + Duration::from_secs(1), 0, 10).phases;
        // The inflate clause is "2057, 2058 (1)": the sleep is the phase's
        // microseconds, the same stretch over one read, and one entry.
        let clause = text
            .split("inflate ")
            .nth(1)
            .and_then(|rest| rest.split(';').next())
            .unwrap_or_else(|| panic!("no inflate clause in {text}"));
        let (figures, entries) = clause.rsplit_once(" (").unwrap_or_else(|| panic!("no entry count in {text}"));
        assert_eq!(entries, "1)", "one read, one entry: {text}");
        let mut figures = figures.split(", ");
        let total: u64 = figures
            .next()
            .and_then(|us| us.parse().ok())
            .unwrap_or_else(|| panic!("no inflate figure in {text}"));
        let per: u64 = figures
            .next()
            .and_then(|us| us.parse().ok())
            .unwrap_or_else(|| panic!("no inflate per-read figure in {text}"));
        assert!(total >= 2000, "the sleep is the phase's time: {total} us in {text}");
        assert!(per.abs_diff(total) <= 1, "the same stretch over one read: {per} against {total} in {text}");
        assert!(text.contains("read 0, 0 (0)"), "the read phase did not run: {text}");
        assert!(text.contains("unpack 0, 0 (0)"), "unpack did not run: {text}");
        assert!(text.contains("land 0, 0 (0)"), "land did not run: {text}");
        assert!(text.contains("reads 1, source read 0 MB"), "one read, 1 KiB of source: {text}");

        timed(Phase::Land, || ());
        let split = finished(&request(), Served::Plain);
        store.finished(1024, true, split);
        let next = store.line(now + Duration::from_secs(2), 0, 10).phases;
        assert!(next.contains("land ") && next.contains("(1)"), "land ran once: {next}");
        assert!(next.contains("inflate 0, 0 (0)"), "the inflate was the window before: {next}");
    }

    /// With the switch off nothing is charged: the phases' calls run and the
    /// pool's store keeps none of them, so no phases line comes of the window.
    /// (A diagnostics build times every phase whatever the switch says — its
    /// report is the thing that build is for — which is why the counters'
    /// emptiness is the release path's claim and is asserted there alone.)
    #[test]
    fn the_counters_are_silent_with_the_switch_off() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        let mut store = Store::default();
        let now = Instant::now();
        timed(Phase::Read, || ());
        // The counters themselves, not only what reaches the store: with the
        // switch off the call times nothing, so there is nothing to take.
        #[cfg(not(feature = "diagnostics"))]
        assert_eq!(super::split::take(), Split::default(), "nothing is timed with the switch off");
        let split = finished(&request(), Served::Plain);
        #[cfg(not(feature = "diagnostics"))]
        assert_eq!(split, Split::default(), "nothing is timed with the switch off");
        store.finished(1024, true, split);
        assert_eq!(store.split, Split::default(), "the store kept nothing");
        let lines = store.line(now + Duration::from_secs(1), 1, 10);
        assert_eq!(lines.phases, "", "no phases line with the switch off");
        assert_eq!(lines.store, "", "and the streaming line is the switch's too");
    }

    /// The phases' line is the streaming line's sibling, from the same window
    /// and never inside it: the streaming line's grammar is unchanged (the
    /// whole string, as its own test has it), and the phases follow it.
    #[test]
    fn the_phases_line_is_the_store_lines_sibling_and_not_part_of_it() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let mut store = Store::default();
        let now = Instant::now();
        assert_eq!(store.line(now, 0, 10).store, "", "the first print has no interval");
        timed(Phase::Read, || ());
        let split = finished(&request(), Served::Plain);
        store.finished(400_000_000, true, split);
        let lines = store.line(now + Duration::from_secs(1), 3, 10);
        assert_eq!(
            lines.store,
            store_line(1.0, 3, 0, 10, 400_000_000, MergeCount::default()),
            "the streaming line's grammar is unchanged"
        );
        assert!(
            lines.phases.starts_with("dstorage phases (LARP_STORE_STATS), last 1.0 s: reads 1, source read 400 MB, "),
            "the phases' line reads the same window and bytes: {}",
            lines.phases
        );
    }

    /// A window in which every read came from the store reads no bytes and
    /// waits for nothing, so the streaming line stays silent — the rule it
    /// had — and its sibling prints anyway: a phase the switch exists for, and
    /// a window where it is most of the cost, is exactly the finding.
    #[test]
    fn a_store_hit_window_prints_its_phases_and_no_streaming_line() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let mut store = Store::default();
        let now = Instant::now();
        assert_eq!(store.line(now, 0, 10).store, "");
        timed(Phase::Store, || ());
        let split = finished(&request(), Served::Stored);
        store.finished(1024, false, split);
        let lines = store.line(now + Duration::from_secs(1), 0, 10);
        assert_eq!(lines.store, "", "nothing was read and nothing waits");
        assert!(lines.phases.contains("store ") && lines.phases.contains("(1)"), "the store phase ran: {}", lines.phases);
        assert!(lines.phases.contains("reads 1, source read 0 MB"), "a hit read no file: {}", lines.phases);
    }

    /// The start line is the pool's first tick, and it is printed again
    /// whenever the staging description changes after it: a title that calls
    /// `SetStagingBufferSize` once the pool is running makes "the title set
    /// none" false, and that negative is what a reader decides with. A tick
    /// whose staging has not changed prints nothing, and a title that asks
    /// twice gets two lines.
    #[test]
    fn the_start_line_is_printed_again_only_when_the_staging_changes() {
        // Ten workers, normal priority, the seek switch unset and the merge
        // off: what a tick's line says when only the staging moves (`tick`,
        // the test helper this file's own tick tests share).
        assert_eq!(
            tick(None, 0, 32 << 20, StagingFrom::Default, 10, false, WorkerPriority::Normal),
            Some(
                "dstorage pool start (once a run): staging 32.0 MiB from the console's default (the title set \
                 none); 10 workers from this machine's default; priority normal (LARP_DSTORAGE_PRIORITY); \
                 seek penalty auto: a handle per worker, query failed (LARP_DSTORAGE_SEEK_PENALTY); coalesce \
                 off, one read a request (LARP_DSTORAGE_COALESCE)"
                    .to_string()
            ),
            "the first tick prints the start, and the pool's own description"
        );
        assert_eq!(
            tick(Some(0), 0, 32 << 20, StagingFrom::Default, 10, false, WorkerPriority::Normal),
            None,
            "nothing changed: no second line"
        );
        assert_eq!(
            tick(Some(0), 1, 64 << 20, StagingFrom::Title, 10, false, WorkerPriority::Normal),
            Some("dstorage staging changed after the pool started: 64.0 MiB from the title's request".to_string()),
            "the title's request after the first tick is a second line, naming the new source"
        );
        assert_eq!(
            tick(Some(1), 1, 64 << 20, StagingFrom::Title, 10, false, WorkerPriority::Normal),
            None,
            "the same request again is no change"
        );
        assert_eq!(
            tick(Some(1), 2, 128 << 20, StagingFrom::Title, 10, false, WorkerPriority::Normal),
            Some("dstorage staging changed after the pool started: 128.0 MiB from the title's request".to_string()),
            "a title that asks twice gets two lines"
        );
        // The environment arm does not move: its size is read once at the
        // pool's construction, so a title's request under an override is the
        // same description as before and prints nothing.
        assert_eq!(
            tick(Some(2), 2, 128 << 20, StagingFrom::Environment, 10, true, WorkerPriority::Normal),
            None
        );
    }

    /// A read that enters one phase twice — the store's lookup that misses and
    /// then its keep, in one request — counts once in that phase: the count is
    /// the reads that entered it, so it never reads higher than the window's
    /// reads, and both stretches are the phase's time.
    #[test]
    fn a_read_counts_once_in_a_phase_it_enters_twice() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let mut store = Store::default();
        let now = Instant::now();
        assert_eq!(store.line(now, 0, 10).phases, "", "the first print has no interval");
        timed(Phase::Store, || timed(Phase::Store, || ()));
        let split = finished(&request(), Served::Decoded);
        assert_eq!(split.entered[Phase::Store as usize], 1, "one read, though it entered twice");
        assert_eq!(split.reads, 1, "and it is one read");
        assert!(split.entered.iter().all(|&n| n <= split.reads), "no phase reads more entries than reads");
        store.finished(1024, true, split);
        let text = store.line(now + Duration::from_secs(1), 0, 10).phases;
        assert!(text.contains("store ") && text.contains("(1)"), "{text}");
        assert!(text.contains("reads 1,"), "{text}");
    }

    /// The CPU line: what the OS charged the pool's ten workers over the
    /// window against the ten worker-seconds they could have used, each
    /// thread's own figure capped at its own core, and the whole process
    /// against one core. Asserted whole, so a swap of the workers' figure for
    /// the process's, of the seconds for the share, or of one count for the
    /// other is a different string.
    #[test]
    fn the_cpu_line_charges_the_workers_against_the_wall_and_the_process_against_one_core() {
        // The floor's window: ten workers charging 7.1 s of user and 2.6 s of
        // system in one second, every thread of the process 3.2 s of it.
        let window = CpuWindow {
            threads: Cpu { user: 71_000_000, kernel: 26_000_000 },
            measured: 10,
            started: 10,
            process: Some(Cpu { user: 19_000_000, kernel: 13_000_000 }),
            seconds: 1.0,
            cores: 16.0,
        };
        assert_eq!(
            cpu_line(&window),
            "dstorage cpu (LARP_STORE_STATS), last 1.0 s: workers 9.7 s of 10.0 worker-seconds (97% \
             busy, 10 of 10 threads; user 73%, system 27%); process 3.2 s (320% of one core)"
        );
        // Two seconds at four workers: the same CPU over a wall four times as
        // long is a quarter of it, and the process's 0.3 s over the window's
        // two is 15% of one core — the seconds, not the share, are what the
        // wall divides.
        let window = CpuWindow {
            threads: Cpu { user: 2_000_000, kernel: 1_000_000 },
            measured: 4,
            started: 4,
            process: Some(Cpu { user: 2_000_000, kernel: 1_000_000 }),
            seconds: 2.0,
            cores: 4.0,
        };
        assert_eq!(
            cpu_line(&window),
            "dstorage cpu (LARP_STORE_STATS), last 2.0 s: workers 0.3 s of 8.0 worker-seconds (4% \
             busy, 4 of 4 threads; user 67%, system 33%); process 0.3 s (15% of one core)"
        );
    }

    /// The three states a window can print that are not a share of a busy
    /// pool: nothing charged (every thread measured — a zero, not a missing
    /// figure), a worker whose handle the pool could not take, and no worker
    /// figure at all. The second and third are where a share would have to be
    /// invented: the line divides by the threads it measured, says how many of
    /// the pool's that was, and leaves the rest out of both sides.
    #[test]
    fn a_window_that_charged_nothing_prints_zeros_and_a_missing_thread_handle_says_so() {
        let idle = CpuWindow {
            threads: Cpu::default(),
            measured: 10,
            started: 10,
            process: Some(Cpu::default()),
            seconds: 1.0,
            cores: 16.0,
        };
        assert_eq!(
            cpu_line(&idle),
            "dstorage cpu (LARP_STORE_STATS), last 1.0 s: workers 0.0 s of 10.0 worker-seconds (0% \
             busy, 10 of 10 threads; user 0%, system 0%); process 0.0 s (0% of one core)"
        );

        // One worker's handle was not taken: nine threads, 8.6 s of the nine
        // worker-seconds they could have used, and the line says nine of ten.
        // Against the pool's ten the same 8.6 s would read 86% for a pool that
        // was 96% busy on the threads it could see.
        let missing = CpuWindow {
            threads: Cpu { user: 61_000_000, kernel: 25_000_000 },
            measured: 9,
            started: 10,
            process: Some(Cpu { user: 19_000_000, kernel: 13_000_000 }),
            seconds: 1.0,
            cores: 16.0,
        };
        assert_eq!(
            cpu_line(&missing),
            "dstorage cpu (LARP_STORE_STATS), last 1.0 s: workers 8.6 s of 9.0 worker-seconds (96% \
             busy, 9 of 10 threads; user 71%, system 29%); process 3.2 s (320% of one core)"
        );

        // No worker's handle at all — the platform answering nothing, not an
        // idle pool: no wall but the zero the line divides by, and the
        // process's figure is what is left to read.
        let none = CpuWindow {
            threads: Cpu::default(),
            measured: 0,
            started: 10,
            process: Some(Cpu { user: 19_000_000, kernel: 13_000_000 }),
            seconds: 1.0,
            cores: 16.0,
        };
        assert_eq!(
            cpu_line(&none),
            "dstorage cpu (LARP_STORE_STATS), last 1.0 s: workers 0.0 s of 0.0 worker-seconds (0% \
             busy, 0 of 10 threads; user 0%, system 0%); process 3.2 s (320% of one core)"
        );
        // And where the process's own times could not be read, the line says
        // so rather than a zero that reads as an idle process.
        let no_process = CpuWindow {
            threads: Cpu::default(),
            measured: 10,
            started: 10,
            process: None,
            seconds: 1.0,
            cores: 16.0,
        };
        assert!(
            cpu_line(&no_process).ends_with("process cpu not measured"),
            "{}",
            cpu_line(&no_process)
        );
    }

    /// No figure prints above the wall it was measured against. A thread's
    /// time moves in steps of the system's clock tick, so a sample can charge
    /// more CPU than the window holds: the line prints the wall, 100% and the
    /// process capped at the machine's cores, and its user/system split stays
    /// a split of what was charged. A window of no length prints zeros, never
    /// a NaN.
    #[test]
    fn no_cpu_figure_prints_above_the_wall_it_was_measured_against() {
        // Twelve seconds of worker CPU over one second of ten threads — a
        // sample two seconds past a wall of ten; and twenty seconds of the
        // process over a second of sixteen cores.
        let over = CpuWindow {
            threads: Cpu { user: 80_000_000, kernel: 40_000_000 },
            measured: 10,
            started: 10,
            process: Some(Cpu { user: 120_000_000, kernel: 80_000_000 }),
            seconds: 1.0,
            cores: 16.0,
        };
        assert_eq!(
            cpu_line(&over),
            "dstorage cpu (LARP_STORE_STATS), last 1.0 s: workers 10.0 s of 10.0 worker-seconds \
             (100% busy, 10 of 10 threads; user 67%, system 33%); process 16.0 s (1600% of one core)"
        );
        // Two ticks in the same instant: no wall, so no figure that divides by
        // it, and nothing charged to a window that has not happened.
        let still = CpuWindow {
            threads: Cpu { user: 10_000_000, kernel: 0 },
            measured: 10,
            started: 10,
            process: Some(Cpu { user: 5_000_000, kernel: 0 }),
            seconds: 0.0,
            cores: 16.0,
        };
        assert_eq!(
            cpu_line(&still),
            "dstorage cpu (LARP_STORE_STATS), last 0.0 s: workers 0.0 s of 0.0 worker-seconds (0% \
             busy, 10 of 10 threads; user 0%, system 0%); process 0.0 s (0% of one core)"
        );
    }

    /// A window is a difference of the OS's own counters: each thread's figure
    /// less the last sample's, and a counter that went backwards — a handle
    /// reused, a platform that reset its clock — charges nothing rather than a
    /// figure that wrapped to the end of a u64's 100 ns units.
    #[test]
    fn a_threads_window_is_the_difference_of_its_counters_and_never_a_negative() {
        let before = Cpu { user: 1_000, kernel: 500 };
        assert_eq!(
            Cpu { user: 3_000, kernel: 1_500 }.since(before),
            Cpu { user: 2_000, kernel: 1_000 },
            "the window is each counter's own difference"
        );
        assert_eq!(
            Cpu { user: 900, kernel: 400 }.since(before),
            Cpu::default(),
            "a counter that went back charges nothing"
        );
        assert_eq!(
            Cpu { user: 3_000, kernel: 1_500 }.total(),
            4_500,
            "the line's figure is user and system together"
        );
    }
}
