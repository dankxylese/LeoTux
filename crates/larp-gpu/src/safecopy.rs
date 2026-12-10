//! Reads of title memory in place, without a call into the system (x86_64
//! builds), where we know the pages are readable before touching them.
//!
//! A refresh reads title memory through the kernel
//! (`crate::host::copy_mapped`, `ReadProcessMemory` of our own process) so
//! that a page that is not there (the runtime remapping it, a streamed
//! texture's missing mips) makes the read fail instead of faulting. That is
//! a system call per range: 19,592 a frame in the refresh phase of one run,
//! 75.9 ms with their bytes, and under Wine each one also takes the lock
//! over the process's memory map.
//!
//! Here the bytes are copied by one `rep movsb`, only where the source is
//! known readable from our own notes, decided before the copy
//! (`crate::watch::read_only_why`): every 64 KiB block of the range is
//! view memory we made read-only ourselves and the runtime has not remapped
//! since, and the copy runs while the runtime cannot remap it
//! (`crate::watch::title_memory_reading_now`). Only into memory of ours
//! (`crate::host::read_to`). Anything else (write-watched heaps, whose
//! protection is the title's; blocks open for writing; memory that is no
//! title memory, such as the thread stack beside title memory that one run
//! read through its guard page) goes through the kernel, as before.
//!
//! Two kinds of memory are read in place with the guards not asked:
//! - a range that lies whole in one of the title's heaps committed at their
//!   reservation, the write-combined heap and the coherent heaps
//!   (`crate::regions::in_committed_heap`), with nothing asked at all: the
//!   title makes each with one call that reserves and commits it readable
//!   and writable, the runtime answers the call with plain committed memory
//!   and maps no view into it (`larp_hle`, `XMemVirtualAlloc`), the
//!   title has no call that changes a protection, and it frees them only as
//!   it ends. Buffer objects' and taken buffers' bytes are read from them
//!   at every close of a lock;
//! - a range that views the runtime mapped show whole
//!   (`crate::titleviews::shown`), asked while the mapping holds still, for
//!   every reader ([`read`] says why such a view is readable).
//!
//! A vectored handler stays as a backstop: an access violation or in-page
//! error at the routine's one copy instruction sends the thread to the
//! failure return, and the kernel then reads the range. The reads above
//! expect none; one reader relies on it ([`copy_known`] of memory that
//! may be gone). Guard pages and stack overflows are not taken.
//!
//! How much of a frame reads in place and how much the kernel reads is not
//! reported in a build without the `diagnostics` feature: its report is
//! below the level such a build logs. With `LARP_SAFECOPY_SPLIT` set it is
//! counted, and a line behind the frame line says both, with their bytes and
//! their time ([`split_line`]), the copies in place by what made them known
//! readable and the ones that faulted. Unset, nothing of it is counted and
//! nothing is printed.

#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(
    ".section .text,\"xr\"",
    ".p2align 4",
    ".globl larp_read_in_place",
    ".def larp_read_in_place; .scl 2; .type 32; .endef",
    ".seh_proc larp_read_in_place",
    "larp_read_in_place:",
    "push rdi",
    ".seh_pushreg rdi",
    "push rsi",
    ".seh_pushreg rsi",
    ".seh_endprologue",
    "mov rdi, rcx",
    "mov rsi, rdx",
    "mov rcx, r8",
    ".globl larp_read_in_place_at",
    "larp_read_in_place_at:",
    "rep movsb",
    "xor eax, eax",
    "pop rsi",
    "pop rdi",
    "ret",
    ".globl larp_read_in_place_fault",
    "larp_read_in_place_fault:",
    "mov eax, 1",
    "pop rsi",
    "pop rdi",
    "ret",
    ".seh_endproc",
);

#[cfg(target_arch = "x86_64")]
unsafe extern "C" {
    /// Copies `len` bytes from `src` to `dst`; 0 if done, 1 if a page
    /// faulted (part of `dst` may be written).
    fn larp_read_in_place(dst: *mut u8, src: *const u8, len: usize) -> u32;
    /// The copy instruction, and where a fault in it goes on.
    static larp_read_in_place_at: u8;
    static larp_read_in_place_fault: u8;
}

#[cfg(target_arch = "x86_64")]
fn install() {
    use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, EXCEPTION_IN_PAGE_ERROR, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_fault(info: *mut EXCEPTION_POINTERS) -> i32 {
        // SAFETY: the system passes the exception being dispatched and the
        // faulting thread's context.
        unsafe {
            let r = &*(*info).ExceptionRecord;
            let code = r.ExceptionCode;
            if code != EXCEPTION_ACCESS_VIOLATION as NTSTATUS && code != EXCEPTION_IN_PAGE_ERROR as NTSTATUS {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            let context = &mut *(*info).ContextRecord;
            if context.Rip as usize != std::ptr::addr_of!(larp_read_in_place_at) as usize {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            // Not expected (the source is known readable, the destination
            // is ours): the kernel reads the range, as it would have.
            context.Rip = std::ptr::addr_of!(larp_read_in_place_fault) as u64;
            EXCEPTION_CONTINUE_EXECUTION
        }
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: the handler reads the exception and moves only a thread that
    // faulted on our copy instruction to that routine's failure return.
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(1, Some(on_fault));
    });
}

/// Since the last frame-rate line, reads of title memory that went through
/// the kernel, by why, as (reads, bytes): 0 into title memory (a title
/// buffer copy), 1 unused, 2 the runtime was changing the
/// range's mapping, 3 the guards' lock was held, 4 view memory the guards
/// know but do not hold read-only now, 5 memory the guards do not keep.
pub(crate) static NOT_IN_PLACE: [[std::sync::atomic::AtomicU64; 2]; 6] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; 6];

/// Counts a read the kernel does, `why` as in [`NOT_IN_PLACE`]; the split
/// line's kernel row is counted where the call is made ([`kernel_copy`]),
/// not here: a refusal is not yet a read.
pub(crate) fn not_in_place(why: usize, len: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    NOT_IN_PLACE[why][0].fetch_add(1, Relaxed);
    NOT_IN_PLACE[why][1].fetch_add(len as u64, Relaxed);
}

/// How a copy or fill step's first read of title memory went
/// ([`step`]); the index of a row of [`STEPS`].
pub(crate) mod how {
    /// In place: views the runtime mapped show every byte ([`super::read`]).
    pub(crate) const VIEWS: u8 = 0;
    /// In place by the guards' rule (blocks read-only by our hand).
    pub(crate) const GUARDS: u8 = 1;
    /// Done on the card (`host::copy_late`, `host::fill_late`): no
    /// read on the CPU.
    #[cfg(feature = "diagnostics")]
    pub(crate) const CARD: u8 = 2;
    /// Through the kernel: the destination is title memory (a title buffer
    /// copy on the CPU), which is only written through it.
    pub(crate) const TITLE_DST: u8 = 3;
    /// Through the kernel: views do not show every byte and the guards'
    /// rule says no.
    pub(crate) const NOT_SHOWN: u8 = 4;
    /// Through the kernel: the runtime was changing the range's mapping.
    pub(crate) const CHANGING: u8 = 5;
    /// Through the kernel: the copy in place faulted (expected never).
    pub(crate) const FAULTED: u8 = 6;
    /// In place: the source lies whole in a heap of the title's committed
    /// at its reservation, for the run ([`super::read`]).
    pub(crate) const HEAPS: u8 = 7;
    /// No read of title memory (nothing to copy, or a diagnostics copy
    /// mode).
    pub(crate) const NONE: u8 = 8;
    #[cfg(feature = "diagnostics")]
    pub(crate) const N: usize = 9;
}

/// Outside a step.
const NOT_STEP: u8 = u8::MAX;

thread_local! {
    /// In a copy or fill step: [`how::NONE`] until its first read says how
    /// it went; [`NOT_STEP`] outside one.
    static STEP: std::cell::Cell<u8> = const { std::cell::Cell::new(NOT_STEP) };
}

/// While it lives, reads of title memory on this thread are a copy or
/// fill step's ([`step`]).
pub(crate) struct Step(());

impl Step {
    /// How the step's first read went ([`how`]).
    #[cfg(feature = "diagnostics")]
    pub(crate) fn how(&self) -> u8 {
        STEP.with(|s| s.get())
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        STEP.with(|s| s.set(NOT_STEP));
    }
}

/// Reads of title memory on this thread are a copy or fill step's until
/// what it returns is dropped.
pub(crate) fn step() -> Step {
    STEP.with(|s| s.set(how::NONE));
    Step(())
}

/// Notes how a read went, if it is a step's first.
pub(crate) fn step_read(how: u8) {
    STEP.with(|s| {
        if s.get() == how::NONE {
            s.set(how);
        }
    });
}

/// Diagnostics: copy and fill steps since the last line, by producer
/// (`crate::host::StepFrom`) and [`how`] their first read went, as
/// (steps, bytes).
#[cfg(feature = "diagnostics")]
static STEPS: [[[std::sync::atomic::AtomicU64; 2]; how::N]; crate::host::StepFrom::N] =
    [const { [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; how::N] }; crate::host::StepFrom::N];

/// Diagnostics: counts a step of `from` of `len` bytes that went `how`.
#[cfg(feature = "diagnostics")]
pub(crate) fn count_step(from: crate::host::StepFrom, how: u8, len: usize) {
    use std::sync::atomic::Ordering::Relaxed;
    let row = &STEPS[from as usize][usize::from(how).min(how::N - 1)];
    row[0].fetch_add(1, Relaxed);
    row[1].fetch_add(len as u64, Relaxed);
}

/// Diagnostics: the steps' lines, one per producer that made steps, per
/// frame.
#[cfg(feature = "diagnostics")]
pub(crate) fn steps_line(frames: f64) {
    use std::sync::atomic::Ordering::Relaxed;
    for from in crate::host::StepFrom::ALL {
        let r: Vec<[f64; 2]> = STEPS[from as usize]
            .iter()
            .map(|r| [r[0].swap(0, Relaxed) as f64 / frames, r[1].swap(0, Relaxed) as f64 / 1e6 / frames])
            .collect();
        let (steps, mb) = r.iter().fold((0.0, 0.0), |(n, b), r| (n + r[0], b + r[1]));
        if steps == 0.0 {
            continue;
        }
        let kernel: f64 = [how::TITLE_DST, how::NOT_SHOWN, how::CHANGING, how::FAULTED]
            .iter()
            .map(|&h| r[usize::from(h)][0])
            .sum();
        let f = |h: u8| {
            let r = r[usize::from(h)];
            format!("{:.0} ({:.2} MB)", r[0], r[1])
        };
        tracing::debug!(
            "  copy and fill steps per frame, {}: {steps:.0} steps, {mb:.2} MB; in place by the runtime's views {}, \
             by the guards' rule {}, in a heap committed at its reservation {}; on the card {}; through the kernel {kernel:.0}: the destination title memory {}, \
             views not showing every byte {}, the runtime changing the mapping {}, the copy in place faulted {}; \
             no read {}",
            from.name(),
            f(how::VIEWS),
            f(how::GUARDS),
            f(how::HEAPS),
            f(how::CARD),
            f(how::TITLE_DST),
            f(how::NOT_SHOWN),
            f(how::CHANGING),
            f(how::FAULTED),
            f(how::NONE),
        );
    }
}

/// What [`read`] decides before it copies: in place, or through the kernel
/// ([`fit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// In place: the range lies whole in a heap of the title's committed at
    /// its reservation ([`crate::regions::in_committed_heap`]).
    Heap,
    /// In place: views the runtime mapped show every byte
    /// ([`crate::titleviews::shown`]).
    Views,
    /// In place by the guards' rule ([`crate::watch::read_only_why`]).
    Guards,
    /// Through the kernel, `why` a row of [`NOT_IN_PLACE`] (2 the runtime
    /// was changing the mapping, else 2 more than the guards' own answer).
    Kernel(u8),
}

/// Row 2 of [`NOT_IN_PLACE`]: the runtime was changing the range's mapping.
const WHY_CHANGING: u8 = 2;

/// [`read`]'s decision, from what the notes answer, asked in the order it
/// asks them and only as far as it gets: `heap`; then, if it is not a heap,
/// `held` (whether the read over the range's mapping was taken); then, while
/// it is held, `shown`, and `why` only where `shown` says no. Pure: the
/// answers arrive as arguments, so what is asked, and in what order, can be
/// tested without title memory.
pub(crate) fn fit(heap: bool, held: bool, shown: impl FnOnce() -> bool, why: impl FnOnce() -> u8) -> Fit {
    if heap {
        return Fit::Heap;
    }
    if !held {
        return Fit::Kernel(WHY_CHANGING);
    }
    if shown() {
        return Fit::Views;
    }
    // Rows 3 to 5 of `NOT_IN_PLACE`: 2 more than the guards' own answer (1
    // their lock held, 2 a block open for writing or absent, 3 memory they
    // do not keep).
    match why() {
        0 => Fit::Guards,
        why => Fit::Kernel(2 + why),
    }
}

/// Copies `len` bytes of title memory at `src` to `dst` with the routine's
/// one instruction and nothing asked first: for a source the caller knows
/// committed (the fed heap's memory, `crate::heapfeed`, shown whole by the
/// runtime's views when its card buffer was made, and reserved for the
/// run), or for one that may be gone, where a failed read is the answer
/// (a piece's system copy in the streaming allocator's arena, read by the
/// rectangle expansion at submission: `crate::draw`). False if a page
/// faulted (the vectored handler's backstop; part of `dst` may be
/// written): the caller then reads through the kernel or gives up. `dst`
/// is mapped writable memory of ours of `len` bytes.
///
/// The copy goes forward, one byte at a time, as the copy instructions do
/// (`rep movsb`, `DF` clear): a `dst` that begins below `src` is exact
/// however far they overlap, and one that begins above it would smear as
/// such a copy does. Nothing asks that: `dst` is memory of ours and `src`
/// title memory.
pub(crate) fn copy_known(src: *const u8, dst: *mut u8, len: usize) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        install();
        // SAFETY: `dst` is the caller's mapped writable memory of `len`
        // bytes; a fault reading the source goes to the failure return.
        copy_in_place(src, dst, len, ROW_KNOWN)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (src, dst, len);
        false
    }
}

/// Copies `len` bytes of title memory at `src` to `dst` in place; false if
/// it did not (the source is not known readable, the runtime is changing
/// the range's mapping, or reads in place are off): the caller then reads
/// through the kernel. `dst` is mapped writable memory of ours of `len`
/// bytes.
///
/// A source that views the runtime mapped show whole is read in place,
/// whoever reads it. The guards' rule
/// ([`crate::watch::read_only_why`]) knows readable only what they made
/// read-only themselves; memory nothing guards would go to the kernel. A
/// view the runtime mapped and told of (`crate::titleviews::title_memory_view`) is
/// committed (`xmem` commits a reserved section's pages before it tells;
/// under Wine the section is committed whole) and read-write, or read-only
/// by the guards' hand; it stays so until the runtime changes the mapping,
/// which it does only under [`crate::watch::title_memory_remapping`] and
/// after taking the view out of the table
/// ([`crate::watch::title_memory_remapped`]). The read holds
/// [`crate::watch::title_memory_reading_now`] across the question and the
/// copy, so a view found there stays mapped until the bytes are read.
///
/// What it assumes, as the guards do: the title changes view memory's
/// mapping and protection only through the runtime. If not, the copy
/// faults, the vectored handler sends it to the failure return, and the
/// kernel reads the range (counted as "the copy faulted").
pub(crate) fn read(src: *const u8, dst: *mut u8, len: usize) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        install();
        // A heap the title committed at its reservation: no view of the
        // runtime's, so nothing there is remapped or guarded and neither is
        // asked.
        let heap = crate::regions::in_committed_heap(src as usize, len);
        // While the runtime cannot change what the range shows; if it is
        // changing it now, the kernel reads it (and waits for it there).
        let held = if heap { None } else { crate::watch::title_memory_reading_now(src as usize, len) };
        let decided = fit(
            heap,
            held.is_some(),
            // A source that views the runtime mapped show whole, asked while
            // the mapping holds still: a step's or any other reader's.
            || crate::titleviews::shown(src as usize, len),
            // Known readable, asked while the mapping holds still.
            || crate::watch::read_only_why(src as usize, len),
        );
        // How the copy in place went, for the split line, and for the step's
        // count.
        let (row, taken) = match decided {
            Fit::Heap => (ROW_HEAPS, how::HEAPS),
            Fit::Views => (ROW_VIEWS, how::VIEWS),
            Fit::Guards => (ROW_GUARDS, how::GUARDS),
            Fit::Kernel(why) => {
                not_in_place(usize::from(why), len);
                step_read(if why == WHY_CHANGING { how::CHANGING } else { how::NOT_SHOWN });
                return false;
            }
        };
        // SAFETY: `dst` is the caller's mapped writable memory of `len`
        // bytes; the source is committed readable memory of the title's for
        // the run (the heap's), or pages committed and read-only by our
        // hand, or shown by views the runtime mapped committed, and stays
        // committed while `held` is held.
        let done = crate::vmcalls::timed(|| copy_in_place(src, dst, len, row), |_| crate::vmcalls::Vm::ReadInPlace);
        step_read(if done { taken } else { how::FAULTED });
        done
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (src, dst, len);
        false
    }
}

/// How title memory was read since the last line, for [`split_line`]: each
/// as (copies, bytes, nanoseconds). A copy that faulted in place is counted
/// in [`Split::in_place`] and in [`Split::faulted`] (its bytes are in both:
/// they were attempted in place, and the kernel then read them again), and
/// not in the row of the way it was attempted ([`Split::views`],
/// [`Split::guards`], [`Split::heaps`] or [`Split::known`]) — the fault is
/// what became of it. So `in_place` is those five rows summed, in copies, in
/// bytes and in time alike: the figures a run prints are these, and any other
/// arithmetic is one no run can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Split {
    /// Every copy attempted in place, by every way one is made.
    pub in_place: [u64; 3],
    /// Of those, the ones made by views the runtime mapped showing every
    /// byte.
    pub views: [u64; 3],
    /// Of those, the ones made by the guards' rule.
    pub guards: [u64; 3],
    /// Of those, the ones made in a heap the title committed at its
    /// reservation.
    pub heaps: [u64; 3],
    /// Of those, the ones with nothing asked ([`copy_known`]: the caller's
    /// word that the source is there).
    pub known: [u64; 3],
    /// Of those, the ones that faulted (the backstop's count).
    pub faulted: [u64; 3],
    /// The reads through the kernel, and the kernel calls' time.
    pub kernel: [u64; 3],
}

/// The line [`split_line`] prints (with `LARP_SAFECOPY_SPLIT`): how the
/// `frames` presented since the last line read title memory, as figures per
/// frame, carrying the frame the line is over (`frame`,
/// `crate::frame::current`). Pure, so the figures can be read without a run.
pub(crate) fn split_text(frames: f64, frame: u64, split: &Split) -> String {
    let per = |v: u64| v as f64 / frames;
    let copies = |r: [u64; 3]| per(r[0]);
    let mb = |r: [u64; 3]| per(r[1]) / 1e6;
    let ms = |r: [u64; 3]| per(r[2]) / 1e6;
    let (in_place, views, guards, heaps, known, faulted, kernel) =
        (split.in_place, split.views, split.guards, split.heaps, split.known, split.faulted, split.kernel);
    format!(
        "reads of title memory in place and through the kernel (LARP_SAFECOPY_SPLIT), per frame over {frames:.0} frames, \
         to frame {frame}: in place {:.0} copies, {:.2} MB, {:.3} ms; by the runtime's views {:.0} copies ({:.3} ms), \
         by the guards' rule {:.0} ({:.3} ms), in a heap committed at its reservation {:.0} ({:.3} ms), known readable \
         by its reader {:.0} ({:.3} ms); the copy in place faulted {:.0} copies ({:.3} MB), the kernel then read the \
         range; through the kernel {:.0} copies, {:.2} MB, {:.3} ms",
        copies(in_place),
        mb(in_place),
        ms(in_place),
        copies(views),
        ms(views),
        copies(guards),
        ms(guards),
        copies(heaps),
        ms(heaps),
        copies(known),
        ms(known),
        copies(faulted),
        mb(faulted),
        copies(kernel),
        mb(kernel),
        ms(kernel),
    )
}

/// Whether the split of reads in place and through the kernel is counted and
/// reported in a line behind the frame line (`LARP_SAFECOPY_SPLIT`). Off
/// unless set: what a normal build reports of the split is nothing, the log
/// capped at INFO (`larp_core::logging`), which is what this switch answers.
///
/// Read once per process and cached. In a test build [`SPLIT_OVERRIDE`]
/// answers first — forced on, forced off, or left to the environment — and
/// off is what a test that says nothing gets, so a test that counts is not
/// counting beside another test's copies in an environment that has the
/// switch set.
pub(crate) fn split_on() -> bool {
    #[cfg(test)]
    {
        match SPLIT_OVERRIDE.with(|o| o.get()) {
            Ask::On => return true,
            Ask::Off => return false,
            Ask::Environment => {}
        }
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| larp_core::switch::on("LARP_SAFECOPY_SPLIT"))
}

/// A test's answer to [`split_on`] ([`SPLIT_OVERRIDE`]).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// On, whatever the environment says.
    On,
    /// Off, whatever the environment says.
    Off,
    /// `LARP_SAFECOPY_SPLIT`'s own answer.
    Environment,
}

#[cfg(test)]
thread_local! {
    /// This thread's answer to [`split_on`] — the switch itself is read from
    /// the environment once per process and `std::env::set_var` is unsafe in
    /// edition 2024, so a test of both ways needs its own answer.
    ///
    /// Off until a test says otherwise, and not [`Ask::Environment`]: the
    /// rows of [`SPLIT`] are the process's, so a test that asserts on them
    /// must be isolated from every thread that does not count — and with
    /// `LARP_SAFECOPY_SPLIT` set in the environment a thread that says
    /// nothing would otherwise count too, which made this module's own
    /// tests flaky at default parallelism. The one test that needs the
    /// environment's answer asks for it ([`Ask::Environment`]).
    static SPLIT_OVERRIDE: std::cell::Cell<Ask> = const { std::cell::Cell::new(Ask::Off) };
}

/// The rows of [`SPLIT`], in the order of [`Split`]'s figures.
const ROW_IN_PLACE: usize = 0;
const ROW_VIEWS: usize = 1;
const ROW_GUARDS: usize = 2;
const ROW_HEAPS: usize = 3;
const ROW_KNOWN: usize = 4;
const ROW_FAULTED: usize = 5;
const ROW_KERNEL: usize = 6;
const ROWS: usize = 7;

/// With `LARP_SAFECOPY_SPLIT`: copies, bytes, nanoseconds since the last
/// line, per row ([`Split`]).
static SPLIT: [[std::sync::atomic::AtomicU64; 3]; ROWS] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 3] }; ROWS];

/// Counts a copy of `len` bytes that went `row` of [`SPLIT`], in `time`;
/// nothing unless `LARP_SAFECOPY_SPLIT` is set.
#[inline]
fn counted(row: usize, len: usize, time: std::time::Duration) {
    use std::sync::atomic::Ordering::Relaxed;
    if !split_on() {
        return;
    }
    let r = &SPLIT[row];
    r[0].fetch_add(1, Relaxed);
    r[1].fetch_add(len as u64, Relaxed);
    r[2].fetch_add(time.as_nanos() as u64, Relaxed);
}

/// Copies `len` bytes from `src` to `dst` in place with the routine's one
/// instruction, counted in `row` of [`SPLIT`] (a copy that faulted is
/// counted in [`ROW_IN_PLACE`] and [`ROW_FAULTED`], with the failed
/// attempt's time); false if it faulted.
#[inline]
fn copy_in_place(src: *const u8, dst: *mut u8, len: usize, row: usize) -> bool {
    let started = split_on().then(std::time::Instant::now);
    // SAFETY: `dst` is the caller's mapped writable memory of `len` bytes;
    // a fault reading the source goes to the failure return ([`install`]).
    let done = unsafe { larp_read_in_place(dst, src, len) } == 0;
    if let Some(started) = started {
        let time = started.elapsed();
        counted(ROW_IN_PLACE, len, time);
        counted(if done { row } else { ROW_FAULTED }, len, time);
    }
    done
}

/// Counts a read of `len` bytes the kernel makes, with
/// `LARP_SAFECOPY_SPLIT` set: the copies and bytes of [`Split::kernel`], whose
/// time joins them where the call is made ([`split_kernel`]).
///
/// Counted at the call (`crate::host::read_to`, the one site of the kernel's
/// read of title memory) and not where the refusal was decided
/// ([`not_in_place`]): a copy in place that faulted is read again by the
/// kernel with no refusal counted, so counting at the decision would leave
/// that read out of the kernel's figures while its time was in them — a line
/// printing one population's copies beside another's milliseconds.
pub(crate) fn kernel_copy(len: usize) {
    if !split_on() {
        return;
    }
    use std::sync::atomic::Ordering::Relaxed;
    SPLIT[ROW_KERNEL][0].fetch_add(1, Relaxed);
    SPLIT[ROW_KERNEL][1].fetch_add(len as u64, Relaxed);
}

/// The kernel read a range in `time`: the other half of [`ROW_KERNEL`],
/// timed where the call is made (`crate::vmcalls::timed`, whose call it is;
/// the copy itself is counted by [`kernel_copy`]).
pub(crate) fn split_kernel(time: std::time::Duration) {
    if !split_on() {
        return;
    }
    SPLIT[ROW_KERNEL][2].fetch_add(time.as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
}

/// The counts since the last line, zeroed.
fn take_split() -> Split {
    use std::sync::atomic::Ordering::Relaxed;
    let row = |r: usize| [0, 1, 2].map(|i| SPLIT[r][i].swap(0, Relaxed));
    Split {
        in_place: row(ROW_IN_PLACE),
        views: row(ROW_VIEWS),
        guards: row(ROW_GUARDS),
        heaps: row(ROW_HEAPS),
        known: row(ROW_KNOWN),
        faulted: row(ROW_FAULTED),
        kernel: row(ROW_KERNEL),
    }
}

/// With `LARP_SAFECOPY_SPLIT`, behind the frame line: how title memory was
/// read since the last line, in place and through the kernel, with their
/// bytes and their time ([`split_text`]). An INFO line, because a normal
/// build logs nothing below it, which is why the same figures in the
/// `diagnostics` feature's reports are never seen in a recorded run.
pub(crate) fn split_line(frames: f64) {
    if !split_on() {
        return;
    }
    tracing::info!("{}", split_text(frames, crate::frame::current(), &take_split()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    // The decision (`fit`): pure, no title memory, no target.

    #[test]
    fn fit_reads_a_heap_committed_at_its_reservation_without_asking_anything() {
        let asked = std::cell::Cell::new(0);
        let decided = fit(
            true,
            true,
            || {
                asked.set(asked.get() + 1);
                true
            },
            || {
                asked.set(asked.get() + 1);
                0
            },
        );
        assert_eq!(decided, Fit::Heap);
        assert_eq!(
            asked.get(),
            0,
            "a heap committed at its reservation is read in place with neither views nor guards asked"
        );
    }

    #[test]
    fn fit_reads_a_heap_with_no_hold_taken_in_place_rather_than_as_the_runtime_changing_it() {
        // The input `read` gives: it takes no hold over a heap (`held` is
        // `None` exactly where `heap` is true), so a `fit` that asked for the
        // hold first would send every committed-heap read through the kernel
        // and book it as row 2 of `NOT_IN_PLACE`, "the runtime was changing
        // the mapping" — the largest regression this module can take, and one
        // the heap's own figures would not show, since a heap read through
        // the kernel still reads.
        assert_eq!(
            fit(true, false, || unreachable!(), || unreachable!()),
            Fit::Heap,
            "a heap committed at its reservation, with no hold taken over it, is read in place"
        );
        assert_eq!(
            fit(true, true, || unreachable!(), || unreachable!()),
            Fit::Heap,
            "and one with a hold taken beside it: the heap is asked first, either way"
        );
    }

    #[test]
    fn fit_sends_a_range_the_runtime_is_changing_to_the_kernel_without_asking_anything() {
        let asked = std::cell::Cell::new(0);
        let decided = fit(
            false,
            false,
            || {
                asked.set(asked.get() + 1);
                true
            },
            || {
                asked.set(asked.get() + 1);
                0
            },
        );
        // Row 2 of `NOT_IN_PLACE`: the runtime was changing the range's
        // mapping, so the kernel reads it (and waits for it there).
        assert_eq!(decided, Fit::Kernel(2));
        assert_eq!(asked.get(), 0, "nothing is asked while the runtime may change the mapping");
    }

    #[test]
    fn fit_takes_views_that_show_every_byte_before_the_guards_rule() {
        let guards = std::cell::Cell::new(0);
        let decided = fit(
            false,
            true,
            || true,
            || {
                guards.set(guards.get() + 1);
                3
            },
        );
        assert_eq!(
            decided,
            Fit::Views,
            "a view that shows the range whole is read in place whatever the guards say"
        );
        assert_eq!(guards.get(), 0, "the guards' rule is not asked where the views answer");
    }

    #[test]
    fn fit_reads_in_place_by_the_guards_rule_where_views_do_not_show_every_byte() {
        assert_eq!(fit(false, true, || false, || 0), Fit::Guards);
    }

    #[test]
    fn fit_sends_memory_the_guards_do_not_keep_to_the_kernel_and_keeps_its_reason() {
        // The guards' own answers, as rows of `NOT_IN_PLACE`: 2 more than
        // them, 1 for the lock held, 2 for a block open for writing or
        // absent, 3 for memory they do not keep.
        assert_eq!(fit(false, true, || false, || 1), Fit::Kernel(3));
        assert_eq!(fit(false, true, || false, || 2), Fit::Kernel(4));
        assert_eq!(fit(false, true, || false, || 3), Fit::Kernel(5));
    }

    // The line's figures (`split_text`): pure, no target.

    /// The counts of sixty frames, as the counters make them: fifteen copies
    /// in place a frame — 2 by the runtime's views, 3 by the guards' rule, 4
    /// in a heap committed at its reservation, 5 by the reader's word, and 1
    /// that faulted — and six reads through the kernel. Every row's count
    /// distinct, so a figure read into another's column shows, and `in_place`
    /// the five ways summed, which is what `copy_in_place` makes it: a copy
    /// that faulted is counted in `in_place` and in `faulted`, not in the way
    /// it was attempted.
    fn split_figures() -> Split {
        Split {
            in_place: [900, 96_245_760, 18_240_000],
            views: [120, 30_000_000, 7_500_000],
            guards: [180, 18_000_000, 3_600_000],
            heaps: [240, 42_000_000, 3_900_000],
            known: [300, 6_000_000, 3_000_000],
            faulted: [60, 245_760, 240_000],
            kernel: [360, 54_000_000, 60_000_000],
        }
    }

    #[test]
    fn split_text_names_the_copies_in_place_and_through_the_kernel_with_bytes_and_ms() {
        let text = split_text(60.0, 4242, &split_figures());
        // 900 copies of 96 MB in 18 ms over 60 frames; 360 kernel reads of
        // 54 MB in 60 ms.
        assert!(text.contains("in place 15 copies, 1.60 MB, 0.304 ms"), "{text}");
        assert!(text.contains("through the kernel 6 copies, 0.90 MB, 1.000 ms"), "{text}");
        // And the copies in place by what made them known readable.
        assert!(text.contains("by the runtime's views 2 copies (0.125 ms)"), "{text}");
        assert!(text.contains("by the guards' rule 3 (0.060 ms)"), "{text}");
        assert!(text.contains("in a heap committed at its reservation 4 (0.065 ms)"), "{text}");
        assert!(text.contains("known readable by its reader 5 (0.050 ms)"), "{text}");
        // The backstop's count is in the line: it is the one number a run
        // cannot read anywhere today.
        assert!(text.contains("the copy in place faulted 1 copies (0.004 MB)"), "{text}");
    }

    #[test]
    fn split_text_carries_the_frames_and_the_frame_the_line_is_over() {
        let text = split_text(60.0, 4242, &split_figures());
        assert!(text.contains("per frame over 60 frames"), "{text}");
        assert!(text.contains("to frame 4242"), "{text}");
    }

    #[test]
    fn the_figures_of_the_line_are_the_arithmetic_the_counters_make() {
        let split = split_figures();
        // `in_place` is what `copy_in_place` makes it: every copy attempted in
        // place, once — the five ways one can be known readable summed, and a
        // copy that faulted in `faulted` instead of in its way's row. Figures
        // that are not this could not come from a run, so a line read off them
        // would report a split no run has.
        let ways = [split.views, split.guards, split.heaps, split.known, split.faulted];
        for (i, name) in ["copies", "bytes", "nanoseconds"].iter().enumerate() {
            assert_eq!(
                split.in_place[i],
                ways.iter().map(|w| w[i]).sum::<u64>(),
                "in place's {name} are the five ways' summed, as the counters add them: {:?} against {ways:?}",
                split.in_place
            );
        }
        // And every row's count is its own: with two rows equal, a figure read
        // from one into the other's place prints the same number.
        let counts = [
            split.in_place[0],
            split.views[0],
            split.guards[0],
            split.heaps[0],
            split.known[0],
            split.faulted[0],
            split.kernel[0],
        ];
        let mut distinct = counts.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            counts.len(),
            "each row's count is distinct, so a count read into another's column shows: {counts:?}"
        );
    }

    // The switch's gate (`split_on`) and the rows behind it (`SPLIT`,
    // `counted`, `take_split`): the rows are the process's, so a test that
    // counts holds `COUNTING` and answers the switch on its own thread.

    /// One test at a time counts: the rows of [`SPLIT`] are the process's.
    static COUNTING: Mutex<()> = Mutex::new(());

    /// No counts at all: what every row holds when nothing has been counted.
    const ZERO: Split = Split {
        in_place: [0; 3],
        views: [0; 3],
        guards: [0; 3],
        heaps: [0; 3],
        known: [0; 3],
        faulted: [0; 3],
        kernel: [0; 3],
    };

    /// This thread's answer to [`split_on`], for as long as it lives. The
    /// switch is read from the environment once per process and cached, and
    /// `std::env::set_var` is unsafe in edition 2024: one answer per process
    /// cannot serve a test of both ways, so the override answers instead —
    /// and a test that takes no `Switch` at all answers off, so it counts
    /// nothing whatever `LARP_SAFECOPY_SPLIT` is set to in the environment
    /// the suite was started with.
    struct Switch;

    impl Switch {
        /// Answers `LARP_SAFECOPY_SPLIT` with `on` on this thread.
        fn new(on: bool) -> Switch {
            SPLIT_OVERRIDE.with(|o| o.set(if on { Ask::On } else { Ask::Off }));
            Switch
        }

        /// Leaves the answer to the environment (`LARP_SAFECOPY_SPLIT`), as a
        /// run of the binary does.
        fn environment() -> Switch {
            SPLIT_OVERRIDE.with(|o| o.set(Ask::Environment));
            Switch
        }
    }

    impl Drop for Switch {
        fn drop(&mut self) {
            SPLIT_OVERRIDE.with(|o| o.set(Ask::Off));
        }
    }

    /// A line as a test reads it: its level and its text.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Logged {
        level: tracing::Level,
        text: String,
    }

    /// Keeps every line logged at the level or above, as it was logged
    /// (`host.rs`'s test module keeps its lines the same way).
    struct Lines(Arc<Mutex<Vec<Logged>>>, tracing::Level);

    impl tracing::Subscriber for Lines {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= self.1
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            struct Text(String);
            impl tracing::field::Visit for Text {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            let mut text = Text(String::new());
            event.record(&mut text);
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Logged { level: *event.metadata().level(), text: text.0 });
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The lines at `Level::INFO` and above that `f` logs, kept.
    fn info_lines(f: impl FnOnce()) -> Vec<Logged> {
        let lines = Arc::new(Mutex::new(Vec::new()));
        tracing::subscriber::with_default(Lines(lines.clone(), tracing::Level::INFO), f);
        let kept = lines.lock().unwrap_or_else(|e| e.into_inner());
        kept.clone()
    }

    #[test]
    fn the_split_is_counted_and_printed_only_with_the_switch_set() {
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let time = std::time::Duration::from_nanos(1_500);
        // Off: what a normal build does — a copy in place costs one cached
        // `bool` read, nothing is counted, and there is no line.
        {
            let _switch = Switch::new(false);
            let _ = take_split();
            counted(ROW_VIEWS, 4096, time);
            let printed = info_lines(|| split_line(60.0));
            assert_eq!(take_split(), ZERO, "with the switch off a copy in place is not counted");
            assert!(printed.is_empty(), "with the switch off the line prints nothing: {printed:?}");
        }
        // On: the rows move, and the line prints them.
        {
            let _switch = Switch::new(true);
            let _ = take_split();
            counted(ROW_VIEWS, 4096, time);
            assert_eq!(
                take_split().views,
                [1, 4096, 1_500],
                "with the switch on the copy is counted, in the row it was made through"
            );
            counted(ROW_VIEWS, 4096, time);
            let printed = info_lines(|| split_line(60.0));
            assert_eq!(printed.len(), 1, "with the switch on the line prints, once: {printed:?}");
            assert_eq!(
                printed[0].level,
                tracing::Level::INFO,
                "as an INFO line, which a release build keeps: {printed:?}"
            );
            assert!(
                printed[0].text.contains("reads of title memory in place and through the kernel"),
                "and carries the split: {}",
                printed[0].text
            );
            assert_eq!(take_split(), ZERO, "reading the line is what takes the counts");
        }
        // Left to the environment, the gate is the environment's: `split_on`
        // answers `LARP_SAFECOPY_SPLIT` itself and nothing of its own — a
        // build that counted and printed the split whatever the switch said
        // would put a line and two clock reads into every run that asked for
        // neither. This is the third answer a test can give (on, off, the
        // environment's); every other test in this module takes the first
        // two, so none of them counts what the environment says.
        {
            let _environment = Switch::environment();
            assert_eq!(
                split_on(),
                larp_core::switch::on("LARP_SAFECOPY_SPLIT"),
                "left to the environment, the gate answers the switch"
            );
        }
        assert!(
            !split_on(),
            "and forced off again, the gate counts nothing: a test that says nothing is not at the environment's mercy"
        );
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn each_way_a_copy_in_place_is_known_readable_is_counted_in_its_own_row_and_in_in_place() {
        let src: Vec<u8> = (0..64u32).map(|i| (i % 251) as u8).collect();
        let len = src.len();
        let mut dst = vec![0u8; len];
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        // A different number of copies through each way, so a row read into
        // another's field, or a copy counted in a row it was not made through,
        // shows as a number that is not this one.
        for (row, copies) in [(ROW_VIEWS, 1), (ROW_GUARDS, 2), (ROW_HEAPS, 3), (ROW_KNOWN, 4)] {
            for _ in 0..copies {
                assert!(
                    copy_in_place(src.as_ptr(), dst.as_mut_ptr(), len, row),
                    "a readable source is copied"
                );
            }
        }
        let split = take_split();
        assert_eq!(split.views[0], 1, "the runtime's views' row: one copy");
        assert_eq!(split.guards[0], 2, "the guards' rule's row: two");
        assert_eq!(split.heaps[0], 3, "the heap's row: three");
        assert_eq!(split.known[0], 4, "the reader's word's row: four");
        assert_eq!(split.in_place[0], 10, "in place: all ten");
        assert_eq!(split.views[1], len as u64, "and the bytes of the one");
        assert_eq!(split.guards[1], 2 * len as u64, "of the two");
        assert_eq!(split.heaps[1], 3 * len as u64, "of the three");
        assert_eq!(split.known[1], 4 * len as u64, "of the four");
        assert_eq!(split.in_place[1], 10 * len as u64, "in place's bytes: theirs summed");
        assert_eq!(
            split.in_place[2],
            split.views[2] + split.guards[2] + split.heaps[2] + split.known[2],
            "and in place's time: theirs summed"
        );
        assert_eq!(split.faulted, [0; 3], "nothing faulted");
        assert_eq!(split.kernel, [0; 3], "and no copy in place is a read through the kernel");
    }

    // `read`'s own choice of row (`fit` says in place, these say which row the
    // copy goes in): the row is `read`'s to make, not `copy_in_place`'s
    // caller's, so each case drives `read` and reads the counters — the
    // copies of `each_way_a_copy_in_place_…` pin the argument, not the
    // decision that supplies it.

    /// A view the runtime could have mapped: a pagefile-backed section of one
    /// whole block of the guards' (`crate::watch::PAGE`, 64 KiB), mapped
    /// read-write, holding `pattern` at its start, and unmapped and closed
    /// when it drops.
    ///
    /// `MEM_MAPPED` is what the guards call a view (`crate::watch`'s
    /// `piece_of`, and `is_view`), and a view is the only memory their Wine
    /// `protect` makes read-only: committed memory that is no view keeps its
    /// protection on purpose, so a `VirtualAlloc` page of the test's own could
    /// never be in the state `read`'s guards case is about
    /// (`crate::watch::guarded_as_a_view` says so by refusing it).
    #[cfg(target_arch = "x86_64")]
    struct View {
        base: *mut u8,
        mapping: windows_sys::Win32::Foundation::HANDLE,
    }

    #[cfg(target_arch = "x86_64")]
    impl View {
        /// One whole block of the test's own, holding `pattern` at its start.
        fn new(pattern: &[u8]) -> View {
            use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
            use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_ALL_ACCESS, MapViewOfFileEx, PAGE_READWRITE};
            let len = crate::watch::PAGE;
            assert!(pattern.len() <= len, "the pattern fits a block");
            // SAFETY: a section of the test's own — pagefile-backed, so no
            // file — mapped read-write, and both given back by `drop`.
            unsafe {
                let mapping =
                    CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0, len as u32, std::ptr::null());
                assert!(!mapping.is_null(), "the host refused a section of {len} bytes");
                let view = MapViewOfFileEx(mapping, FILE_MAP_ALL_ACCESS, 0, 0, len, std::ptr::null());
                assert!(!view.Value.is_null(), "the host refused a view of {len} bytes");
                let base = view.Value.cast::<u8>();
                assert_eq!(base as usize % len, 0, "a view of one block begins at a block's start");
                std::ptr::copy_nonoverlapping(pattern.as_ptr(), base, pattern.len());
                View { base, mapping }
            }
        }

        /// The view's first byte, which is a block's first.
        fn at(&self) -> usize {
            self.base as usize
        }

        fn src(&self) -> *const u8 {
            self.base
        }
    }

    #[cfg(target_arch = "x86_64")]
    impl Drop for View {
        fn drop(&mut self) {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Memory::{MEMORY_MAPPED_VIEW_ADDRESS, UnmapViewOfFile};
            // SAFETY: the view and the section this test made, given back.
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.base.cast() });
                CloseHandle(self.mapping);
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn read_books_a_copy_of_a_heap_committed_at_its_reservation_in_the_heaps_row() {
        const PAGE: usize = 4096;
        let expected: Vec<u8> = (0..PAGE).map(|i| (i % 251) as u8).collect();
        // Leaked, not freed: `regions` keeps a heap for the run and has no way
        // to forget one, and a page given back could be handed to another
        // test, which `read` would then take for a heap.
        let src: &'static mut [u8] = expected.clone().leak();
        crate::regions::committed_at_its_reservation(src.as_ptr() as usize, src.len());
        let mut dst = vec![0u8; src.len()];
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        assert!(
            read(src.as_ptr(), dst.as_mut_ptr(), src.len()),
            "a range in a heap the title committed at its reservation is read in place"
        );
        assert_eq!(dst, expected, "the bytes of the heap, copied in place");
        let split = take_split();
        assert_eq!(split.heaps[0], 1, "the heap's row: one copy");
        assert_eq!(split.heaps[1], PAGE as u64, "with its bytes");
        assert_eq!(split.in_place[0], 1, "in place: the one copy");
        assert_eq!(split.in_place[1], PAGE as u64, "with its bytes");
        assert_eq!(split.in_place[2], split.heaps[2], "and its time is the row's");
        assert_eq!(split.views, [0; 3], "not in the views' row");
        assert_eq!(split.guards, [0; 3], "not in the guards' row");
        assert_eq!(split.known, [0; 3], "not in the reader's word's row");
        assert_eq!(split.faulted, [0; 3], "and nothing faulted");
        assert_eq!(split.kernel, [0; 3], "and no read through the kernel");
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn read_books_a_copy_of_a_range_the_views_show_in_the_views_row() {
        const PAGE: usize = 4096;
        let expected: Vec<u8> = (0..PAGE).map(|i| (i % 251) as u8).collect();
        let src: &'static mut [u8] = expected.clone().leak();
        let (at, len) = (src.as_ptr() as usize, src.len());
        // The runtime mapped the page as a view and told us of it
        // (`crate::titleviews::title_memory_view`, section and offset 0: only
        // the bytes are asked about here).
        crate::titleviews::title_memory_view(at, len, 0, 0);
        let mut dst = vec![0u8; len];
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        assert!(read(src.as_ptr(), dst.as_mut_ptr(), len), "a range a view shows whole is read in place");
        assert_eq!(dst, expected, "the bytes of the view, copied in place");
        let split = take_split();
        assert_eq!(split.views[0], 1, "the runtime's views' row: one copy");
        assert_eq!(split.views[1], len as u64, "with its bytes");
        assert_eq!(split.in_place[0], 1, "in place: the one copy");
        assert_eq!(split.in_place[2], split.views[2], "and its time is the row's");
        assert_eq!(split.guards, [0; 3], "not in the guards' row");
        assert_eq!(split.heaps, [0; 3], "not in the heap's row");
        assert_eq!(split.known, [0; 3], "not in the reader's word's row");
        assert_eq!(split.faulted, [0; 3], "and nothing faulted");
        assert_eq!(split.kernel, [0; 3], "and no read through the kernel");
        // The view goes (`crate::title_memory_remapped`'s half of it): a view
        // left in a table the whole process shares would be asked about at
        // whatever address it named next.
        crate::watch::title_memory_view_again(at, len);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn read_books_a_copy_the_guards_hold_read_only_in_the_guards_row() {
        // A view: the guards make a *view's* blocks read-only, and under Wine
        // committed memory that is no view keeps its protection on purpose, so
        // the fixture is a mapped section rather than a page of ours.
        let len = crate::watch::PAGE;
        let expected: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        let view = View::new(&expected);
        let at = view.at();
        // The guards took it as a view and hold its block read-only
        // (`crate::watch::guarded_as_a_view` is their own `guard` and
        // `protect`, the path a run's read-walk takes).
        assert!(
            crate::watch::guarded_as_a_view(at, len),
            "the guards did not take the view's block and hold it read-only, so `read` would not take it in place"
        );
        let mut dst = vec![0u8; len];
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        assert!(
            read(view.src(), dst.as_mut_ptr(), len),
            "a range the guards hold read-only is read in place, views not showing it"
        );
        assert_eq!(dst, expected, "the bytes of the guarded block, copied in place");
        let split = take_split();
        assert_eq!(split.guards[0], 1, "the guards' rule's row: one copy");
        assert_eq!(split.guards[1], len as u64, "with its bytes");
        assert_eq!(split.in_place[0], 1, "in place: the one copy");
        assert_eq!(split.in_place[2], split.guards[2], "and its time is the row's");
        assert_eq!(split.views, [0; 3], "not the views' row: no view of the runtime's shows the block");
        assert_eq!(split.heaps, [0; 3], "not the heap's row");
        assert_eq!(split.known, [0; 3], "not the reader's word's row");
        assert_eq!(split.faulted, [0; 3], "and nothing faulted");
        assert_eq!(split.kernel, [0; 3], "and no read through the kernel");
        // The guards give the block up before the view is unmapped: a block
        // left read-only in a set the whole process shares would follow
        // whatever is mapped there next. `view`'s drop unmaps and closes it.
        crate::watch::title_memory_view_again(at, len);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn a_copy_that_faults_in_place_is_read_again_through_the_kernel_and_counted_once_in_each() {
        use windows_sys::Win32::System::Memory::{PAGE_NOACCESS, VirtualProtect};
        const KERNEL: usize = 4096;
        let (len, block) = (2 * KERNEL, crate::watch::PAGE);
        let expected: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        // A view of one whole block of the guards' (`View`: a mapped section,
        // what their `protect` guards), of which the copy is asked for the
        // block's first two kernel pages.
        let view = View::new(&expected);
        let src = view.src();
        let at = view.at();
        let mut dst = vec![0u8; len];
        // The composed case: the guards say the range is readable (so `read`
        // takes the in-place path), and the second page is then taken away
        // behind their back — the title changing a view's protection itself,
        // which the guards' rule assumes it does not and which the vectored
        // handler's failure return is for. The kernel then reads the range,
        // and cannot read that page either.
        assert!(
            crate::watch::guarded_as_a_view(at, block),
            "the guards did not take the view's block and hold it read-only, so `read` would not attempt it in place"
        );
        let mut old = 0u32;
        assert!(
            unsafe { VirtualProtect(src.add(KERNEL) as *const _, KERNEL, PAGE_NOACCESS, &mut old) } != 0,
            "the host refused to take the second page away"
        );
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        assert!(
            !crate::host::read_title(src, &mut dst),
            "a page that is not there cannot be read through the kernel either"
        );
        let split = take_split();
        assert_eq!(split.in_place[0], 1, "the copy attempted in place: one, counted once");
        assert_eq!(split.in_place[1], len as u64, "with the bytes it was asked for");
        assert_eq!(split.faulted[0], 1, "and the fault it made, counted once");
        assert_eq!(split.faulted[1], len as u64, "with the same bytes");
        assert_eq!(split.in_place[2], split.faulted[2], "and the time the attempt took");
        assert_eq!(split.guards, [0; 3], "not in the way's row: the fault is what became of it");
        assert_eq!(split.views, [0; 3], "nor the views'");
        assert_eq!(split.known, [0; 3], "nor the reader's word's");
        assert_eq!(
            split.kernel[0], 1,
            "and the kernel's read of the same range, counted once, where the call is made"
        );
        assert_eq!(split.kernel[1], len as u64, "with the bytes it was asked for");
        // The guards give the block up before the view is unmapped; `view`'s
        // drop unmaps and closes it.
        crate::watch::title_memory_view_again(at, block);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn a_copy_that_faults_in_place_is_counted_in_place_and_in_faulted_and_in_no_way_row() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
        };
        const PAGE: usize = 4096;
        install();
        // SAFETY: a reservation of the test's own, of two pages.
        let src = unsafe { VirtualAlloc(std::ptr::null(), 2 * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as *mut u8;
        assert!(!src.is_null(), "the host refused a reservation of two pages");
        let mut dst = vec![0u8; 2 * PAGE];
        let mut old = 0u32;
        // SAFETY: the second page of that reservation.
        assert!(
            unsafe { VirtualProtect(src.add(PAGE) as *const _, PAGE, PAGE_NOACCESS, &mut old) } != 0,
            "the host refused to take the second page away"
        );
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        assert!(
            !copy_in_place(src, dst.as_mut_ptr(), 2 * PAGE, ROW_GUARDS),
            "a copy that meets a page that is not there reports the fault"
        );
        let split = take_split();
        assert_eq!(split.in_place[0], 1, "the copy was attempted in place, once");
        assert_eq!(split.in_place[1], 2 * PAGE as u64, "with the bytes it attempted");
        assert_eq!(split.in_place[2], split.faulted[2], "and the time the attempt took");
        assert_eq!(split.faulted[0], 1, "and counted as the fault it was");
        assert_eq!(split.faulted[1], 2 * PAGE as u64, "with the bytes it attempted");
        assert_eq!(split.guards, [0; 3], "not in the row of the way it was attempted");
        assert_eq!(
            split.kernel, [0; 3],
            "and not in the kernel's row: the kernel's read is counted where the call is made"
        );
        // SAFETY: the reservation, freed whole.
        unsafe { VirtualFree(src as *mut _, 0, MEM_RELEASE) };
    }

    #[test]
    fn the_kernel_row_is_counted_where_the_kernel_call_is_made_and_not_where_the_refusal_was() {
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        // A refusal: the decision to read through the kernel, which is what
        // `NOT_IN_PLACE` counts. The line's kernel row is the call's, so a
        // refusal alone is not one.
        not_in_place(2, 4096);
        assert_eq!(
            take_split(),
            ZERO,
            "a refusal is not yet a read through the kernel, and the line's kernel row counts reads"
        );
        kernel_copy(4096);
        split_kernel(std::time::Duration::from_nanos(12_000));
        assert_eq!(
            take_split().kernel,
            [1, 4096, 12_000],
            "one kernel read: its copies, its bytes and its time, one row"
        );
    }

    #[test]
    fn kernel_copy_and_split_kernel_count_nothing_with_the_switch_off() {
        // Each half of the kernel row keeps its own gate (`if !split_on() {
        // return; }`), and `the_kernel_row_is_counted_…` above pins them with
        // the switch on, where deleting either gate is invisible. This is the
        // off case: a call with the switch off moves nothing.
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let time = std::time::Duration::from_nanos(12_000);
        {
            let _switch = Switch::new(false);
            let _ = take_split();
            kernel_copy(4096);
            split_kernel(time);
            assert_eq!(
                take_split(),
                ZERO,
                "with the switch off the kernel's copies, bytes and time are not counted"
            );
        }
        // And with it on both move, so the silence above is not two functions
        // that count nothing at all.
        {
            let _switch = Switch::new(true);
            kernel_copy(4096);
            split_kernel(time);
            assert_eq!(take_split().kernel, [1, 4096, 12_000], "with the switch on: both halves of the row");
        }
    }

    #[test]
    fn a_range_read_through_the_kernel_is_one_kernel_row_copy_with_its_bytes_and_its_time() {
        // The whole path, on memory of the test's own: `read` refuses (a heap
        // nothing guards), so the kernel copies — counted once, at the call,
        // for whatever reason the refusal was made or the copy in place
        // faulted. That is what makes the line's kernel figures one population.
        let src: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
        let mut dst = vec![0u8; src.len()];
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        assert!(
            crate::host::read_title(src.as_ptr(), &mut dst),
            "the kernel reads what the guards do not keep"
        );
        assert_eq!(dst, src, "and copies it whole");
        let split = take_split();
        assert_eq!(split.kernel[0], 1, "one read through the kernel, counted once");
        assert_eq!(split.kernel[1], src.len() as u64, "with the bytes it read");
        // Its time is the call's (`vmcalls::timed`, `split_kernel`), which a
        // clock too coarse to see is 0 here: what is asserted is the row.
        assert_eq!(split.in_place, [0; 3], "and nothing in place, since nothing was");
    }

    // The copy itself: the target's routine, on memory of the test's own
    // (no title memory, no device, no game).

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn copy_known_copies_a_readable_source_byte_for_byte() {
        let src: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
        // A byte either side of the destination, to see that the copy writes
        // exactly the range it is given.
        let mut buffer = vec![0xa5u8; src.len() + 16];
        let dst = unsafe { buffer.as_mut_ptr().add(8) };
        assert!(copy_known(src.as_ptr(), dst, src.len()), "a readable source is copied in place");
        assert_eq!(&buffer[..8], &[0xa5u8; 8][..], "no byte before the destination is written");
        assert_eq!(&buffer[8..8 + src.len()], &src[..], "the bytes of the source, in order");
        assert_eq!(&buffer[8 + src.len()..], &[0xa5u8; 8][..], "no byte past the destination is written");
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn copy_known_copies_an_overlapping_destination_below_the_source_exactly() {
        // The routine copies forward, one byte at a time, as the copy
        // instructions do (`rep movsb`, `DF` clear). A destination that
        // begins before the source is therefore exact, however wide the
        // copy is done: no byte of the source is written before it is read.
        // The other way round is not supported and is never asked for (the
        // destination is memory of ours, the source title memory).
        let mut buffer: Vec<u8> = (1..=24u8).collect();
        let at = buffer.as_mut_ptr();
        assert!(
            copy_known(unsafe { at.add(8) }, at, 16),
            "an overlapping destination below the source is copied"
        );
        assert_eq!(&buffer[..16], &(9..=24u8).collect::<Vec<u8>>()[..]);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn a_fault_part_way_through_the_copy_leaves_the_prefix_and_a_resumed_copy_finishes_it() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
        };
        const PAGE: usize = 4096;
        let expected: Vec<u8> = (0..2 * PAGE).map(|i| (i % 251) as u8).collect();
        // SAFETY: a reservation of the test's own, of two pages.
        let src = unsafe { VirtualAlloc(std::ptr::null(), 2 * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as *mut u8;
        assert!(!src.is_null(), "the host refused a reservation of two pages");
        // SAFETY: the two pages just committed, and the source's bytes.
        unsafe { std::ptr::copy_nonoverlapping(expected.as_ptr(), src, 2 * PAGE) };
        let mut dst = vec![0u8; 2 * PAGE];
        let mut old = 0u32;
        // SAFETY: the second page of that reservation.
        assert!(
            unsafe { VirtualProtect(src.add(PAGE) as *const _, PAGE, PAGE_NOACCESS, &mut old) } != 0,
            "the host refused to take the second page away"
        );
        assert!(
            !copy_known(src, dst.as_mut_ptr(), 2 * PAGE),
            "a copy that meets a page that is not there reports the fault (the vectored handler's backstop), it does not crash"
        );
        assert_eq!(&dst[..PAGE], &expected[..PAGE], "the bytes before the page that faulted are copied");
        // SAFETY: the same page, back as it was.
        assert!(unsafe { VirtualProtect(src.add(PAGE) as *const _, PAGE, PAGE_READWRITE, &mut old) } != 0);
        assert!(
            copy_known(unsafe { src.add(PAGE) }, unsafe { dst.as_mut_ptr().add(PAGE) }, PAGE),
            "a copy resumed where the fault stopped it completes"
        );
        assert_eq!(&dst[PAGE..], &expected[PAGE..], "the resumed copy's bytes are the source's");
        // SAFETY: the reservation, freed whole.
        unsafe { VirtualFree(src as *mut _, 0, MEM_RELEASE) };
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn read_sends_memory_the_guards_do_not_keep_to_the_kernel_and_the_kernel_copies_it_whole() {
        use std::sync::atomic::Ordering;
        let src: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
        let mut dst = vec![0u8; src.len()];
        let _counting = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
        let _switch = Switch::new(true);
        let _ = take_split();
        let before = [
            NOT_IN_PLACE[5][0].load(Ordering::Relaxed),
            NOT_IN_PLACE[5][1].load(Ordering::Relaxed),
        ];
        assert!(
            !read(src.as_ptr(), dst.as_mut_ptr(), src.len()),
            "memory nothing guards (a heap of the test's own) is not read in place"
        );
        let after = [
            NOT_IN_PLACE[5][0].load(Ordering::Relaxed),
            NOT_IN_PLACE[5][1].load(Ordering::Relaxed),
        ];
        assert!(
            after[0] > before[0] && after[1] >= before[1] + src.len() as u64,
            "the read is counted as one the kernel must do, by why 5 (memory the guards do not keep): {before:?} then {after:?}"
        );
        // The fourth `fit`: a read sent to the kernel books no row of the
        // split — not the copies in place, and not the kernel's own, which
        // the call counts (`kernel_copy`).
        assert_eq!(
            take_split(),
            ZERO,
            "a read the kernel is to make books no row of the split: its copies are counted where the call is made"
        );
        assert!(crate::host::read_title(src.as_ptr(), &mut dst), "the kernel reads what the guards do not keep");
        assert_eq!(dst, src, "and copies it whole");
        let split = take_split();
        assert_eq!(split.kernel[0], 1, "one read through the kernel, counted once");
        assert_eq!(split.kernel[1], src.len() as u64, "with the bytes it read");
        assert_eq!(split.in_place, [0; 3], "and nothing in place");
        assert_eq!(split.faulted, [0; 3], "nothing faulted");
    }
}
