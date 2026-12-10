//! Fail-closed skips for the title's own null race: the decisions, the loop breaker, the counters.
//!
//! The old tree carried five guards that answered a null fault in the title's own code instead of
//! ending the process, each behind its own switch, each counted, each with a per-site loop breaker
//! (`victory-loader/src/crash.rs` on `old-leotux-base`: `skip_null_vtable`, `skip_null_chain_load`,
//! `skip_null_scan`, `skip_small_write`, `skip_null_probe`, `skip_null_faults`). The fault it
//! answers is the title's own lifecycle race — an object read before it exists — and no coherence
//! model retires it, so the decision logic comes over. Three of the five come over as *shapes*: an
//! instruction form decoded from the bytes the CPU refused, which is the publisher's opcode table
//! and not the title's code. The other two (`scan`, `probe`) were written against the whole body of
//! one function of one build, byte for byte, with that build's absolute addresses in their comments;
//! porting them would be porting bytes and addresses, so they are not here, and a re-derivation has
//! to start from a fault this base actually takes (see the lane's findings).
//!
//! The decision path is pure: no Windows types, no allocation, no lock, because the caller runs it
//! inside the vectored exception handler on a thread that may hold any lock — the title's, the
//! heap's or ours. The caller reads the fault and the sixteen general registers out of
//! `EXCEPTION_RECORD` and `CONTEXT`, hands over the bytes at `Rip`, applies what comes back, and
//! prints the skip line [`Answer::line`] names (the handler formats the same fields directly, so it
//! allocates nothing of its own). Two things here are not allocation-free, and neither is on that
//! path: [`NullSkip::report`] and [`NullSkip::report_at`] hand back an owned `String`, for an exit
//! path or a test, and their text is [`NullSkip::counts_line_at`], the same line as a `Display` that
//! the crash report prints as arguments — no `String` of its own before the subscriber formats it,
//! though the subscriber still takes its lock, as it does for the skip line. That keeps the whole
//! decision testable on the host, where the loader's own tests cannot run.
//!
//! Fail-closed, as a rule the module keeps for every guard: a skip that is wrong hides a real fault,
//! which is worse than the crash it would have replaced. So a fault of any other shape, in any other
//! access direction, at an address above [`NULL_LIMIT`], outside a title image the loader mapped, to
//! exactly address 0 (the title's deliberate watchdog kill), through a register that is not exactly
//! what the race leaves, or at a site the loop breaker cannot count is **not** skipped. The caller
//! reports it exactly as it did before this module existed.
//!
//! One assumption is inherited rather than proven: the chain guard answers a fault through a
//! non-canonical base only when Windows reports the all-ones address (see [`SENTINEL`]). The old
//! tree relied on that reporting rule; this lane does not re-derive it. If a host names the base
//! instead, the fault is simply not skipped — the inert direction, which is the safe one.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::AcqRel, Ordering::Relaxed};

/// Below any object the title could have: a read or a write here is a null pointer's.
pub const NULL_LIMIT: u64 = 0x1_0000;

/// The all-ones address: no mapping is there, and a pointer slot that holds it holds the sentinel a
/// failed lookup leaves (`(size_t)-1`). A load through it is the same race as one through a null
/// base. Windows is documented to report it as the fault address of a load through a non-canonical
/// base — a rule the old tree relied on and this lane inherits rather than proves; a host that
/// reports the base instead leaves the fault unskipped, which is the safe direction.
pub const SENTINEL: u64 = u64::MAX;

/// How the faulting access was made, as `ExceptionInformation[0]` has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Execute,
}

/// One access violation, as the record describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub access: Access,
    pub address: u64,
    pub rip: u64,
}

impl Fault {
    /// A read of `address` by the instruction at `rip`.
    pub fn read(address: u64, rip: u64) -> Self {
        Self {
            access: Access::Read,
            address,
            rip,
        }
    }

    /// A write of `address` by the instruction at `rip`.
    pub fn write(address: u64, rip: u64) -> Self {
        Self {
            access: Access::Write,
            address,
            rip,
        }
    }
}

/// The faulting thread's general registers, numbered as instructions encode them (`0` is `rax`,
/// `8` to `15` are `r8` to `r15`), and its instruction pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub regs: [u64; 16],
    pub rip: u64,
}

impl State {
    pub fn new(rip: u64, regs: [u64; 16]) -> Self {
        Self { regs, rip }
    }

    fn gpr(&self, n: u8) -> u64 {
        self.regs[usize::from(n & 15)]
    }

    fn set_gpr(&mut self, n: u8, value: u64) {
        self.regs[usize::from(n & 15)] = value;
    }
}

/// The code bytes at the fault, as the caller read them: `data` is mapped at `base`. A byte outside
/// the window is `None`, and every decoder refuses on it — the window is cut at the faulting
/// instruction's page, because the next page may not be mapped.
#[derive(Clone, Copy, Debug)]
pub struct Code<'a> {
    base: u64,
    data: &'a [u8],
}

impl<'a> Code<'a> {
    pub fn new(base: u64, data: &'a [u8]) -> Self {
        Self { base, data }
    }

    fn at(&self, addr: u64) -> Option<u8> {
        let offset = addr.checked_sub(self.base)?;
        self.data.get(usize::try_from(offset).ok()?).copied()
    }
}

/// Which guard answered: the caller prints it, and the counters are kept apart by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// A virtual call through a null vtable pointer.
    Vtable,
    /// A load of a field through a null (or sentinel) base.
    Chain,
    /// A store through a small non-null pointer: a size or a count where a pointer belongs.
    SmallWrite,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Self::Vtable => "null vtable call",
            Self::Chain => "null chain load",
            Self::SmallWrite => "small write",
        }
    }
}

/// What a guard did to the thread's state, and what it is counted as.
///
/// Applying it is part of the decision, so it is described here rather than done here: the caller
/// owns the `CONTEXT`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub family: Family,
    /// The instruction pointer to resume at: past the skipped instruction, or at the loop's exit.
    pub rip: u64,
    /// The register written and the value, where the guard emulates one.
    pub reg: Option<(u8, u64)>,
    /// The address the guard answered at (the faulting instruction).
    pub site: u64,
    /// The address that faulted.
    pub fault: u64,
    /// This skip's number at the site, in its window.
    pub skip: u32,
    /// Every skip of this family so far, across sites.
    pub total: u64,
}

impl Answer {
    /// Writes the answer into the thread's state: the register the guard emulates, then the
    /// instruction pointer. Nothing else is touched, because nothing else is known.
    pub fn apply(&self, state: &mut State) {
        if let Some((reg, value)) = self.reg {
            state.set_gpr(reg, value);
        }
        state.rip = self.rip;
    }

    /// The one line a skip prints as it is taken. The handler formats these fields directly (no
    /// intermediate `String`); this is the same text for the host tests and any other caller.
    pub fn line(&self) -> String {
        format!(
            "skipped: {} at {:#x}, fault {:#x}, count {} (family total {})",
            self.family.name(),
            self.site,
            self.fault,
            self.skip,
            self.total
        )
    }
}

/// A fault that had a guard's shape and was refused anyway. Both are worth a line in the log: the
/// first says the title's compiler put something between a load and a call that the walk back does
/// not know, the second says a site is looping and the guards have stopped answering it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decline {
    /// The call had the shape, but no load of its register could be proven.
    LoadUnproven(Family),
    /// The site has used its allowance for the window.
    SiteLimit(Family),
}

/// What the module decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Answer the fault: apply [`Answer`] and continue.
    Skipped(Answer),
    /// The fault had a guard's shape and was refused; the caller reports it, and says why.
    Declined(Decline),
    /// None of the guards' fault: the caller reports it as it did before.
    Ignored,
}

/// The five switches of the old family, three of them here: each guard on or off on its own, so a
/// run can want one answered and another reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    pub vtable: bool,
    pub chain: bool,
    pub small_write: bool,
}

impl Switches {
    /// Every guard off: the module answers nothing (the default).
    pub fn none() -> Self {
        Self {
            vtable: false,
            chain: false,
            small_write: false,
        }
    }

    /// Every guard on.
    pub fn all() -> Self {
        Self {
            vtable: true,
            chain: true,
            small_write: true,
        }
    }

    /// Read once, before any title image runs: the first image the loader registers is the first
    /// call (that happens before `report_crashes`, so "at install" would be the wrong moment). The
    /// handler then reads no environment on a thread that may hold a lock.
    ///
    /// The shared switch reader treats a value that is none of its words (`1`, `on`, `true`, `yes`,
    /// `0`, `off`, `false`, `no`, empty) as **on**, with a warning. For this family that is the
    /// armed direction — a typo in `LARP_SKIP_NULL_*` arms a guard — so leave the variable unset or
    /// set it to `0` to keep one off.
    pub fn from_env() -> Self {
        Self {
            vtable: crate::switch::on("LARP_SKIP_NULL_VTABLE"),
            chain: crate::switch::on("LARP_SKIP_NULL_CHAIN"),
            small_write: crate::switch::on("LARP_SKIP_SMALL_WRITE"),
        }
    }

    /// The families that are on, for the line the install prints.
    pub fn armed(&self) -> String {
        let mut names: Vec<&str> = Vec::new();
        if self.vtable {
            names.push(Family::Vtable.name());
        }
        if self.chain {
            names.push(Family::Chain.name());
        }
        if self.small_write {
            names.push(Family::SmallWrite.name());
        }
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    }
}

/// Title images the loader mapped, that the guards may skip in: a fixed table, so that the handler
/// reads it without a lock (the faulting thread may hold any of the title's, ours or the heap's).
/// More images than a title ships; one that does not fit is not skipped in, which is the safe way to
/// be wrong.
const TITLE_IMAGES: usize = 32;

/// Where one title image lies: `base` is 0 until an image takes the entry.
struct ImageSpan {
    base: AtomicUsize,
    /// Bytes from `base`, the image's `SizeOfImage`.
    len: AtomicUsize,
}

impl ImageSpan {
    const fn new() -> Self {
        Self {
            base: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
        }
    }
}

/// The title's images, as the loader maps and unmaps them.
pub struct Images {
    spans: [ImageSpan; TITLE_IMAGES],
}

impl Images {
    const fn new() -> Self {
        Self {
            spans: [const { ImageSpan::new() }; TITLE_IMAGES],
        }
    }

    /// Notes the image just mapped at `base`, `len` bytes long.
    pub fn register(&self, base: u64, len: usize) {
        if base == 0 || len == 0 {
            return;
        }
        for span in &self.spans {
            if span.base.load(Relaxed) as u64 == base {
                span.len.store(len, Relaxed);
                return;
            }
        }
        for span in &self.spans {
            if span.base.load(Relaxed) != 0 {
                continue;
            }
            // The base first: it publishes the entry, and until the length follows a reader sees a
            // zero-length image and declines to skip in it — the safe direction. (The other order
            // lets a length land in a slot another thread's CAS then wins, naming that image's end
            // from the wrong one.) The CAS acquires so that the length store below cannot be moved
            // before it, which is what the sentence above relies on.
            if span
                .base
                .compare_exchange(0, base as usize, AcqRel, Relaxed)
                .is_ok()
            {
                span.len.store(len, Relaxed);
                return;
            }
        }
        tracing::warn!(
            base = format_args!("{base:#x}"),
            "no room left in the title image table: the null guards skip nothing in it"
        );
    }

    /// The image at `base` is unmapped: no code there is the title's any more, and the slot is
    /// free for the next image. (`LoadedImage::unload` reaches this through the loader's
    /// `crash::title_image_unmapped`, so a failed load cannot leave a span live over freed code or
    /// consume the table one load at a time.)
    ///
    /// The length goes **before** the base, while the span is still this image's, and the base is
    /// cleared by a compare-exchange that re-reads it. Unmapping it the other way (base, then
    /// length) let a registration that won the freed slot in the window have its own length
    /// overwritten with zero: a live image, silently un-skippable, no counter and no WARN. Clearing
    /// the length first leaves a reader that catches the gap a base with no extent, which declines
    /// to skip in it — the safe direction.
    ///
    /// That no store of this one lands after a later registration's rests on a caller condition, not
    /// on the two stores being guarded against each other: one image has one unloader —
    /// `LoadedImage::unload` takes the image by value, and the system does not map one base twice —
    /// so no `unmap` runs while a `register` is publishing that same slot. An unload racing a load of
    /// the *same* base from two threads would let either order win, and this module does not promise
    /// which. The CAS releases, so the length store above is ordered before the slot can change
    /// hands.
    pub fn unmap(&self, base: u64) {
        if base == 0 {
            return;
        }
        for span in &self.spans {
            if span.base.load(Relaxed) as u64 != base {
                continue;
            }
            span.len.store(0, Relaxed);
            let _ = span
                .base
                .compare_exchange(base as usize, 0, AcqRel, Relaxed);
        }
    }

    /// Whether `at` is inside a title image the loader mapped.
    pub fn contains(&self, at: u64) -> bool {
        self.spans.iter().any(|span| {
            let base = span.base.load(Relaxed) as u64;
            if base == 0 {
                return false;
            }
            let len = span.len.load(Relaxed) as u64;
            // The base again: a slot that changed hands between the two loads would name this
            // image's start from one image and its end from another, and a `Rip` in the difference
            // is outside every image there is.
            span.base.load(Relaxed) as u64 == base && inside(base, len, at)
        })
    }

    /// One slot's state, `(base, len)`, for the tests that pin what a registration and an unmap do
    /// to it: a free slot holds no length, and one base is one slot.
    #[cfg(test)]
    fn slot(&self, index: usize) -> (u64, usize) {
        let span = &self.spans[index];
        (span.base.load(Relaxed) as u64, span.len.load(Relaxed))
    }
}

/// Whether `at` lies in the span of `len` bytes at `base`. A slot with no base is free, and covers
/// nothing whatever a length left beside it says.
fn inside(base: u64, len: u64, at: u64) -> bool {
    base != 0 && at.wrapping_sub(base) < len
}

/// The invariant every guard keeps, made a check the module makes rather than a convention: a skip
/// is only ever at a `Rip` inside a title image the loader mapped. `#[cfg(debug_assertions)]` — so
/// a debug build, which is what the suite runs, panics on a skip outside the table: a guard added
/// later without its containment test fails here (and fails the whole suite) instead of silently
/// skipping our code's, the runtime's or the driver's fault. A release build carries no check for
/// it; the handler's `answers_in` gate is the loader's side of the same rule, and it is what keeps
/// the fault path from reading a page outside an image at all.
fn assert_skip_in_image(images: &Images, fault: Fault, outcome: &Outcome) {
    debug_assert!(
        !matches!(outcome, Outcome::Skipped(_)) || images.contains(fault.rip),
        "a skip at {:#x} outside every title image the loader mapped: {outcome:?}",
        fault.rip
    );
}

/// Fault sites the loop breaker tracks: a fixed table, so that the handler allocates nothing and
/// waits for no lock.
const SKIP_SITES: usize = 64;
/// A site skipped more often than this within [`SKIP_WINDOW`] stops being skipped: a guard that
/// hides an infinite loop is worse than the crash it hides.
const SKIP_LIMIT: u32 = 8;
/// Seconds of the window: a site's allowance comes back after this long.
const SKIP_WINDOW: u64 = 60;

/// One fault site the breaker tracks, and how often lately.
struct Site {
    rip: AtomicUsize,
    skips: AtomicU32,
    /// Unix time of the first skip in the current window.
    since: AtomicU64,
}

impl Site {
    const fn new() -> Self {
        Self {
            rip: AtomicUsize::new(0),
            skips: AtomicU32::new(0),
            since: AtomicU64::new(0),
        }
    }
}

/// The per-site loop breaker: a faulting site is a faulting site, whatever shape it has, and one
/// that repeats forever must stop being skipped just the same.
struct Sites {
    entries: [Site; SKIP_SITES],
}

impl Sites {
    const fn new() -> Self {
        Self {
            entries: [const { Site::new() }; SKIP_SITES],
        }
    }

    /// The entry for `rip`, taking a free one if the site is new; `None` with every entry taken by
    /// other sites (the guard then refuses, rather than skip a site it cannot count).
    fn for_site<'s>(&'s self, rip: u64, counts: &Counts) -> Option<&'s Site> {
        let first = usize::try_from((rip >> 4) % SKIP_SITES as u64).unwrap_or(0);
        for i in 0..SKIP_SITES {
            let site = &self.entries[(first + i) % SKIP_SITES];
            if site.rip.load(Relaxed) as u64 == rip {
                return Some(site);
            }
            if site.rip.load(Relaxed) == 0
                && site
                    .rip
                    .compare_exchange(0, rip as usize, Relaxed, Relaxed)
                    .is_ok()
            {
                counts.sites.fetch_add(1, Relaxed);
                return Some(site);
            }
        }
        None
    }

    /// Counts one skip at `rip` and says whether it may happen: its number at the site (to log), or
    /// `None` past [`SKIP_LIMIT`] within [`SKIP_WINDOW`], which leaves the exception to be reported
    /// as usual.
    fn count(&self, rip: u64, now: u64, counts: &Counts) -> Option<u32> {
        let site = self.for_site(rip, counts)?;
        let n = site.skips.fetch_add(1, Relaxed) + 1;
        if n == 1 {
            site.since.store(now, Relaxed);
        }
        let since = match site.since.load(Relaxed) {
            0 => now,
            since => since,
        };
        if n <= SKIP_LIMIT {
            return Some(n);
        }
        if now.saturating_sub(since) < SKIP_WINDOW {
            return None;
        }
        // The site behaved for a window: its allowance starts again.
        site.since.store(now, Relaxed);
        site.skips.store(1, Relaxed);
        Some(1)
    }
}

/// What each guard has answered, for the line a run prints: a title that limps must not read like
/// one that never faltered.
#[derive(Default)]
pub struct Counts {
    vtable: AtomicU64,
    chain: AtomicU64,
    small_write: AtomicU64,
    sites: AtomicUsize,
}

impl Counts {
    pub fn vtable(&self) -> u64 {
        self.vtable.load(Relaxed)
    }

    pub fn chain(&self) -> u64 {
        self.chain.load(Relaxed)
    }

    pub fn small_write(&self) -> u64 {
        self.small_write.load(Relaxed)
    }

    /// Sites the loop breaker is tracking (each one has been skipped at least once).
    pub fn sites(&self) -> usize {
        self.sites.load(Relaxed)
    }
}

/// The counters as the line a run prints, formatted where it is written (`Display`), so a caller
/// inside the exception handler names it as an argument and allocates no `String` of its own: the
/// same shape the skip line takes its fields in. [`NullSkip::report_at`] is this text as an owned
/// `String`, for an exit path or a test.
pub struct CountsLine<'a> {
    counts: &'a Counts,
    when: &'a str,
}

impl std::fmt::Display for CountsLine<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "null skips ({}): vtable {}, chain {}, small write {}, sites {}",
            self.when,
            self.counts.vtable(),
            self.counts.chain(),
            self.counts.small_write(),
            self.counts.sites()
        )
    }
}

/// The module: the switches, the title images, the loop breaker and the counters.
pub struct NullSkip {
    switches: Switches,
    images: Images,
    sites: Sites,
    counts: Counts,
}

impl NullSkip {
    pub fn new(switches: Switches) -> Self {
        Self {
            switches,
            images: Images::new(),
            sites: Sites::new(),
            counts: Counts::default(),
        }
    }

    /// The title image table, for the loader to fill as it maps images.
    pub fn images(&self) -> &Images {
        &self.images
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    pub fn switches(&self) -> Switches {
        self.switches
    }

    /// Whether a fault at `rip` could be answered at all. Every guard skips only in a title image
    /// the loader mapped, so a fault anywhere else is no guard's, whatever shape it has: the
    /// vectored handler asks this **before** it reads the bytes at `Rip`, which is the one
    /// dereference it makes of a page it does not own. A page that is not data-readable (an
    /// execute-only image, or one a concurrent unload has unmapped since the fault) would raise a
    /// second access violation inside the handler and replace the report of the first, for a fault
    /// no guard would have answered.
    ///
    /// Asking the module for the same three shapes instead would give the same answer,
    /// [`Outcome::Ignored`] — that every guard requires containment is what makes the early return
    /// equivalent, and `a_fault_outside_every_image_is_no_guards_fault_whatever_its_shape` is the
    /// test that keeps it so.
    pub fn answers_in(&self, rip: u64) -> bool {
        self.images.contains(rip)
    }

    /// The decision: what to do about `fault`, if anything, at unix time `now`.
    ///
    /// Every skip is checked against the image table on a debug build ([`assert_skip_in_image`]): a
    /// guard added without the containment test fails loudly here — and, since the suite runs on
    /// debug builds, fails the whole suite — instead of resting on the convention that each guard
    /// tests containment. The check is `#[cfg(debug_assertions)]` only, so a release run pays
    /// nothing for it on the fault path.
    pub fn decide(&self, fault: Fault, state: &State, code: &Code<'_>, now: u64) -> Outcome {
        let outcome = self.choose(fault, state, code, now);
        assert_skip_in_image(&self.images, fault, &outcome);
        outcome
    }

    /// [`decide`](Self::decide)'s guards, in the old order — vtable, chain, small write — and each
    /// behind its own switch. `now` is passed in rather than read, so the loop breaker's window is
    /// testable and the handler calls no clock it could block on.
    fn choose(&self, fault: Fault, state: &State, code: &Code<'_>, now: u64) -> Outcome {
        if self.switches.vtable
            && let Some(outcome) = self.vtable(fault, state, code, now)
        {
            return outcome;
        }
        if self.switches.chain
            && let Some(outcome) = self.chain(fault, state, code, now)
        {
            return outcome;
        }
        if self.switches.small_write
            && let Some(outcome) = self.small_write(fault, state, code, now)
        {
            return outcome;
        }
        Outcome::Ignored
    }

    /// The line a run prints at exit: every counter by name, zero or not, so a run that limped
    /// through a guard is not read as one that did not.
    pub fn report(&self) -> String {
        self.report_at("at exit")
    }

    /// The same line for a named moment: `(at exit)` for a normal end, `(at crash report)` when the
    /// run will not reach `atexit` (an unhandled exception). The counters are the one fact that must
    /// survive a crash.
    pub fn report_at(&self, when: &str) -> String {
        self.counts_line_at(when).to_string()
    }

    /// [`report_at`](Self::report_at) as text on the way out: a crash path names this line as an
    /// argument, so it allocates nothing of its own before the subscriber writes it.
    pub fn counts_line(&self) -> CountsLine<'_> {
        self.counts_line_at("at exit")
    }

    /// [`report_at`](Self::report_at) for a named moment, formatted where it is printed.
    pub fn counts_line_at<'a>(&'a self, when: &'a str) -> CountsLine<'a> {
        CountsLine {
            counts: &self.counts,
            when,
        }
    }

    /// The image at `base` was unmapped: the loader's unload path calls this (through
    /// `crash::title_image_unmapped`), so no code in the freed range counts as title code and the
    /// image table's slot is free again.
    pub fn image_unmapped(&self, base: u64) {
        self.images.unmap(base);
    }

    /// A virtual call through a null vtable pointer: `mov reg,[reg2]` and `call|jmp *disp(reg)`,
    /// with the register null and the fault the slot read itself. Answered with `rax = 0` (a call
    /// returns in it, and the title's use of the result is a pointer it has to check anyway) and
    /// `rip` past the call; the flags are left as they were, as a call leaves them.
    fn vtable(&self, fault: Fault, state: &State, code: &Code<'_>, now: u64) -> Option<Outcome> {
        if fault.access != Access::Read
            || fault.address >= NULL_LIMIT
            || !self.images.contains(fault.rip)
        {
            return None;
        }
        let call = indirect_call(code, fault.rip)?;
        // The state as well as the bytes: the register the call reads holds the vtable pointer, it
        // is null, and the access was to that slot itself.
        if state.gpr(call.vtable) != 0 || fault.address != call.slot {
            return None;
        }
        if !vtable_load(code, fault.rip, call.vtable) {
            return Some(Outcome::Declined(Decline::LoadUnproven(Family::Vtable)));
        }
        let Some(skip) = self.sites.count(fault.rip, now, &self.counts) else {
            return Some(Outcome::Declined(Decline::SiteLimit(Family::Vtable)));
        };
        let total = self.counts.vtable.fetch_add(1, Relaxed) + 1;
        Some(Outcome::Skipped(Answer {
            family: Family::Vtable,
            rip: fault.rip.wrapping_add(call.len as u64),
            reg: Some((0, 0)),
            site: fault.rip,
            fault: fault.address,
            skip,
            total,
        }))
    }

    /// A load of a field through a null base in a chain of them: the destination takes 0, so the
    /// chain goes on as a null pointer, which is the value the title's own null test after it
    /// expects, and the race would have left had it gone the other way.
    fn chain(&self, fault: Fault, state: &State, code: &Code<'_>, now: u64) -> Option<Outcome> {
        if fault.access != Access::Read
            || (fault.address >= NULL_LIMIT && fault.address != SENTINEL)
            || !self.images.contains(fault.rip)
        {
            return None;
        }
        let load = chain_load(code, fault.rip)?;
        // The state as well as the bytes: the base is null (or the all-ones sentinel), and the
        // access was to the very address the load makes of it. A wild base — non-canonical, so no
        // run of this race can name memory with it — is the same fault when Windows reports the
        // all-ones address the CPU gives for one, which is the corroboration that it was wild and
        // not a real address of ours. That reporting rule is inherited from the old tree, not
        // re-derived here; without it the fault is merely reported, never skipped.
        let base = state.gpr(load.base);
        let wild = !canonical(base) && fault.address == SENTINEL;
        if !wild
            && ((base != 0 && base != SENTINEL) || base.wrapping_add(load.disp) != fault.address)
        {
            return None;
        }
        let Some(skip) = self.sites.count(fault.rip, now, &self.counts) else {
            return Some(Outcome::Declined(Decline::SiteLimit(Family::Chain)));
        };
        let total = self.counts.chain.fetch_add(1, Relaxed) + 1;
        Some(Outcome::Skipped(Answer {
            family: Family::Chain,
            rip: fault.rip.wrapping_add(load.len as u64),
            reg: Some((load.dst, 0)),
            site: fault.rip,
            fault: fault.address,
            skip,
            total,
        }))
    }

    /// A store through a small non-null pointer — a size or a count where a pointer belongs. The
    /// store is skipped whole: the record is one the title's next generation overwrites, and a
    /// record whose pointer slot held a size is one it drops anyway.
    ///
    /// Two fail-closed rules beyond the old guard's: the fault must not be at exactly address 0,
    /// which on this base is the title's deliberate watchdog kill (`crash::writes_zero`) and must
    /// end the run as it always has; and the address bound keeps every page we own out of reach.
    fn small_write(
        &self,
        fault: Fault,
        state: &State,
        code: &Code<'_>,
        now: u64,
    ) -> Option<Outcome> {
        if fault.access != Access::Write
            || fault.address >= NULL_LIMIT
            || fault.address == 0
            || !self.images.contains(fault.rip)
        {
            return None;
        }
        let store = small_store(code, fault.rip)?;
        // The state as well as the bytes: the base the store is through is small — 0, a size, a
        // count — and the access was to exactly the address the store makes of it.
        let base = state.gpr(store.base);
        if base >= NULL_LIMIT || base.wrapping_add(store.disp) != fault.address {
            return None;
        }
        let Some(skip) = self.sites.count(fault.rip, now, &self.counts) else {
            return Some(Outcome::Declined(Decline::SiteLimit(Family::SmallWrite)));
        };
        let total = self.counts.small_write.fetch_add(1, Relaxed) + 1;
        Some(Outcome::Skipped(Answer {
            family: Family::SmallWrite,
            rip: fault.rip.wrapping_add(store.len as u64),
            reg: None,
            site: fault.rip,
            fault: fault.address,
            skip,
            total,
        }))
    }
}

/// Whether `base` is a canonical address: bits 63:48 are the sign extension of bit 47. Only a
/// canonical address can name memory, so a fault through one that is not is the race's, not a
/// read of anything.
///
/// (The old tree wrote this as `(base << 16) >> 16 != base`, which asks only whether the top 16
/// bits are zero and so leaves the negative half of the address space out; it also says, in its
/// own comment, what this says.)
fn canonical(base: u64) -> bool {
    ((base << 16) as i64) >> 16 == base as i64
}

// --- the decoders -----------------------------------------------------------------------------
//
// Each decodes one instruction *form* (an opcode pattern the publisher documents), at an absolute
// address in a [`Code`] window, and refuses on any byte outside it: a half instruction is no
// instruction to skip.

/// An indirect call through a slot of an object: `call|jmp *disp(reg)` and the slot read through it.
struct IndirectCall {
    /// Bytes from the call to the instruction after it.
    len: usize,
    /// The register holding the vtable pointer, as instructions encode it.
    vtable: u8,
    /// The slot read through it, which is the address faulted on when the vtable pointer is null.
    slot: u64,
}

/// The indirect call at `at`, if it has exactly the shape of a call through a slot of an object: a
/// `call` or a `jmp` (a tail call's) through memory, a SIB with a base and no scaled index, not
/// RIP-relative, and a slot that is one (`0` to `0x78`, a multiple of 8). `reg`, the base and the
/// slot are free: a title's crash moves from site to site, not its idiom.
///
/// Whether a `mov` filled that register is [`vtable_load`]'s question: the two are separate so that
/// a call of the shape whose load does not check out is a fault the guard refuses to skip, and says
/// so.
fn indirect_call(code: &Code<'_>, at: u64) -> Option<IndirectCall> {
    let b = |i: u64| code.at(at.wrapping_add(i));
    let (rex, mut i) = match b(0)? {
        rex @ 0x40..=0x4f => (rex, 1),
        _ => (0, 0),
    };
    if b(i)? != 0xff {
        return None;
    }
    let modrm = b(i + 1)?;
    // /2 is `call`, /4 `jmp`, both through memory.
    if !matches!((modrm >> 3) & 7, 2 | 4) {
        return None;
    }
    let (mode, rm) = (modrm >> 6, modrm & 7);
    if mode == 3 {
        return None;
    }
    i += 2;
    let mut has_sib = false;
    let base = if rm == 4 {
        let sib = b(i)?;
        // A base register and no index: a scaled index is no vtable slot.
        if (sib >> 3) & 7 != 4 || rex & 2 != 0 {
            return None;
        }
        has_sib = true;
        i += 1;
        sib & 7
    } else if rm == 5 && mode == 0 {
        // RIP-relative: no object's vtable.
        return None;
    } else {
        rm
    };
    // A SIB with no base register at all (an absolute address).
    if has_sib && mode == 0 && base == 5 && rex & 1 == 0 {
        return None;
    }
    let (disp, size) = match mode {
        0 => (0i64, 0u64),
        1 => (i64::from(b(i)? as i8), 1),
        _ => (
            i64::from(i32::from_le_bytes([b(i)?, b(i + 1)?, b(i + 2)?, b(i + 3)?])),
            4,
        ),
    };
    let len = usize::try_from(i + size).ok()?;
    if !(0..=0x78).contains(&disp) || disp % 8 != 0 {
        return None;
    }
    Some(IndirectCall {
        len,
        vtable: base | (rex & 1) << 3,
        slot: disp as u64,
    })
}

/// How far before the call the load of its register may be: the title's code puts a few
/// `mov reg, reg` between them, and no more.
const VTABLE_REACH: u64 = 16;

/// Whether a `mov reg, [reg2]` into `vtable` ends exactly at `end` — the call — or ends at most
/// [`VTABLE_REACH`] bytes before it and only argument setup came between: `mov reg, reg`
/// instructions that write neither `vtable` nor any memory.
///
/// Fail-closed: the nearest load into that register is taken only if every byte between it and the
/// call is such a move. An instruction that writes the register, reads or writes memory, or that is
/// not a register move ends the walk, and the answer is no — a skip on a valid call corrupts the
/// title silently.
fn vtable_load(code: &Code<'_>, end: u64, vtable: u8) -> bool {
    let first = end.saturating_sub(VTABLE_REACH);
    (first..=end.saturating_sub(3))
        .rev()
        .any(|at| load_into(code, at) == Some(vtable) && register_setup(code, at + 3, end, vtable))
}

/// Whether `code[from..to]` is argument setup only: instructions that move one register into
/// another, none of them writing `keep`, and none of them reading or writing memory. The bytes must
/// tile exactly: a range that decodes to anything else, or that a move overruns, is no setup.
fn register_setup(code: &Code<'_>, from: u64, to: u64, keep: u8) -> bool {
    let mut at = from;
    while at < to {
        let Some((len, dst)) = move_register(code, at) else {
            return false;
        };
        // (The move must end inside the range, not past it.)
        if dst == keep || at + len as u64 > to {
            return false;
        }
        at += len as u64;
    }
    at == to
}

/// `mov reg, reg` at `at`: an optional REX prefix, `88`/`89` (the modrm's `rm` is written) or
/// `8a`/`8b` (`reg` is), `modrm` mod 11 — a register as the source and as the destination. Its
/// length and the register written. Anything with a memory operand is a load or a store and is no
/// argument setup; so is anything else, and both end the walk back.
fn move_register(code: &Code<'_>, at: u64) -> Option<(usize, u8)> {
    let rex = match code.at(at)? {
        rex @ 0x40..=0x4f => rex,
        _ => 0,
    };
    let i = at + u64::from(rex != 0);
    let op = code.at(i)?;
    let modrm = code.at(i + 1)?;
    if !matches!(op, 0x88..=0x8b) || modrm >> 6 != 3 {
        return None;
    }
    // 88/89 write `rm`, 8a/8b write `reg`. An 8- or 16-bit move writes its register too: which part
    // of it does not matter to the walk.
    let dst = if op & 2 == 0 {
        modrm & 7 | (rex & 1) << 3
    } else {
        (modrm >> 3) & 7 | (rex & 4) << 1
    };
    Some((usize::try_from(i + 2 - at).ok()?, dst))
}

/// The register `mov reg, [reg2]` at `at` loads, if that is one instruction of three bytes:
/// `REX.W(+R/B) 8B /r`, mod 00, no SIB, no displacement.
fn load_into(code: &Code<'_>, at: u64) -> Option<u8> {
    let (rex, op, modrm) = (code.at(at)?, code.at(at + 1)?, code.at(at + 2)?);
    if !(0x48..=0x4f).contains(&rex) || op != 0x8b {
        return None;
    }
    if modrm >> 6 != 0 || matches!(modrm & 7, 4 | 5) {
        return None;
    }
    Some((modrm >> 3) & 7 | (rex & 4) << 1)
}

/// A load of a field through a base register: `mov reg, [base + disp]`.
struct ChainLoad {
    /// Bytes from the load to the instruction after it.
    len: usize,
    /// The register loaded, as instructions encode it.
    dst: u8,
    /// The register read through, the one that is null at the title's sites.
    base: u8,
    /// The offset read, which is the address that faults through a null base.
    disp: u64,
    /// The bytes the load reads: 8 for `mov`, 2 for `movzx`/`movsx` of a word, 1 for one of a byte.
    #[allow(dead_code)]
    width: u8,
}

/// The load at `at`, if it is exactly the load of a chain, with REX.B and REX.X clear (so the base
/// is one of the first eight registers and no index is in play), `modrm` mod 00, 01 or 10, `rm`
/// neither 100 (a SIB) nor, at mod 00, 101 (RIP-relative: no base register at all), and a
/// displacement from 0 up to [`NULL_LIMIT`]. The chain the title builds offsets forward from the
/// object it should have had; a negative displacement is not that shape.
///
/// Five forms of it, which are the same fault when the base is null or the all-ones sentinel:
///
/// * `REX.W 8B /r` — `mov reg, [base + disp]`, eight bytes;
/// * `REX? 0F B7 /r` — `movzx reg, WORD [base + disp]`, two bytes;
/// * `REX? 0F BF /r` — `movsx reg, WORD [base + disp]`, two bytes;
/// * `REX? 0F B6 /r` — `movzx reg, BYTE [base + disp]`, one byte;
/// * `REX? 0F BE /r` — `movsx reg, BYTE [base + disp]`, one byte.
///
/// The word and byte forms are the same idiom at a narrower width, and they need no REX.W: `movzx
/// r8d, …` is a 32-bit destination and still a chain, and the skip writes 0 into the whole
/// register, which is the value at any width (a 32-bit destination zero-extends it, and a sign
/// extension of 0 is 0).
fn chain_load(code: &Code<'_>, at: u64) -> Option<ChainLoad> {
    // A REX prefix, with X clear (no scaled index), R allowed (a destination above r7), B allowed
    // (the base is any register), W allowed (the eight-byte `mov`).
    let (rex, mut i) = match code.at(at)? {
        rex @ 0x40..=0x4f if rex & 0x02 == 0 => (rex, at + 1),
        0x40..=0x4f => return None,
        _ => (0, at),
    };
    let width = match (code.at(i)?, code.at(i + 1)?) {
        (0x8b, _) if rex & 0x08 != 0 => {
            i += 1;
            8u8
        }
        // `movzx` and `movsx`: the same shape with a narrower read.
        (0x0f, 0xb6 | 0xbe) => {
            i += 2;
            1
        }
        (0x0f, 0xb7 | 0xbf) => {
            i += 2;
            2
        }
        _ => return None,
    };
    let modrm = code.at(i)?;
    let (mode, rm) = (modrm >> 6, modrm & 7);
    if mode == 3 || rm == 4 || (mode == 0 && rm == 5) {
        return None;
    }
    i += 1;
    let (disp, size) = match mode {
        0 => (0i64, 0u64),
        1 => (i64::from(code.at(i)? as i8), 1),
        _ => (
            i64::from(i32::from_le_bytes([
                code.at(i)?,
                code.at(i + 1)?,
                code.at(i + 2)?,
                code.at(i + 3)?,
            ])),
            4,
        ),
    };
    if !(0..NULL_LIMIT as i64).contains(&disp) {
        return None;
    }
    Some(ChainLoad {
        len: usize::try_from(i + size - at).ok()?,
        dst: (modrm >> 3) & 7 | (rex & 4) << 1,
        base: rm | (rex & 1) << 3,
        disp: disp as u64,
        width,
    })
}

/// A store through a base register: `mov [base + disp], reg` (or an immediate).
struct SmallStore {
    /// Bytes from the store to the instruction after it.
    len: usize,
    /// The register the store is through, as instructions encode it.
    base: u8,
    /// The offset the store adds to it, sign-extended as the encoding has it.
    disp: u64,
}

/// The store at `at`, if it is exactly a store of one register (or one immediate) through one base
/// register: an optional operand-size prefix and REX prefix, then `88`/`89` (a register is stored)
/// or `C6`/`C7` with `modrm`'s `reg` field 0 (an immediate is), `modrm` mod 00, 01 or 10, `rm`
/// neither 100 (a SIB: a scaled index is no base register) nor, at mod 00, 101 (RIP-relative: no
/// base at all). The immediate and the displacement are part of the length, so that the whole store
/// is skipped and not half of it. A VEX `0F 11` store is the same shape vectorized (`vmovsd
/// [rax+0x70],xmm2`); only the store form is accepted, a load is not a write.
fn small_store(code: &Code<'_>, at: u64) -> Option<SmallStore> {
    let mut i = at;
    let mut vex = false;
    let sized = match code.at(i)? {
        0x66 => {
            i += 1;
            true
        }
        // VEX 2-byte prefix: only the store form (VEX.0F 11 /r) is accepted below.
        0xc5 => {
            vex = true;
            i += 2; // C5 + the VEX payload byte
            false
        }
        _ => false,
    };
    let rex = match code.at(i)? {
        rex @ 0x40..=0x4f if !vex => {
            i += 1;
            rex
        }
        _ => 0,
    };
    let op = code.at(i)?;
    let modrm = code.at(i + 1)?;
    let imm = if vex {
        // VEX.0F 11 /r: vmovups/vmovsd/vmovdqa store, no immediate.
        if op != 0x11 {
            return None;
        }
        0u64
    } else {
        match op {
            0x88 | 0x89 => 0,
            // (`reg` field 0: the only immediate forms of the store; `/7` is `xbegin` and the rest
            // are not stores.)
            0xc6 | 0xc7 if (modrm >> 3) & 7 == 0 => {
                if op == 0xc6 {
                    1
                } else if sized {
                    2
                } else {
                    4
                }
            }
            _ => return None,
        }
    };
    let (mode, rm) = (modrm >> 6, modrm & 7);
    if mode == 3 || rm == 4 || (mode == 0 && rm == 5) {
        return None;
    }
    i += 2;
    let (disp, size) = match mode {
        0 => (0i64, 0u64),
        1 => (i64::from(code.at(i)? as i8), 1),
        _ => (
            i64::from(i32::from_le_bytes([
                code.at(i)?,
                code.at(i + 1)?,
                code.at(i + 2)?,
                code.at(i + 3)?,
            ])),
            4,
        ),
    };
    i += size;
    // The immediate's bytes are part of the store: an instruction cut off before its end is not one
    // to skip.
    if imm > 0 {
        code.at(i)?;
        code.at(i + imm - 1)?;
    }
    i += imm;
    Some(SmallStore {
        len: usize::try_from(i - at).ok()?,
        base: rm | (rex & 1) << 3,
        disp: disp as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        Answer, Code, Decline, Family, Fault, NULL_LIMIT, NullSkip, Outcome, State, Switches,
        TITLE_IMAGES, inside,
    };

    /// A title image the guards may skip in: a base and a length, as the loader
    /// registers one when it maps an image.
    const IMAGE: u64 = 0x1_4000_0000;
    const IMAGE_LEN: usize = 0x10_0000;

    // The general registers as instructions encode them.
    const RAX: usize = 0;
    const RSI: usize = 6;
    const RDI: usize = 7;
    const R8: usize = 8;

    fn titled(guard: &NullSkip) {
        guard.images().register(IMAGE, IMAGE_LEN);
    }

    fn regs() -> [u64; 16] {
        [0; 16]
    }

    /// The skip an outcome must be, or the test's failure naming what came back.
    fn skip(outcome: Outcome) -> Answer {
        match outcome {
            Outcome::Skipped(answer) => answer,
            other => panic!("expected a skip, got {other:?}"),
        }
    }

    // --- the vtable guard -------------------------------------------------

    #[test]
    fn a_vtable_call_through_a_null_slot_is_skipped_with_rax_zero_and_rip_past_it() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0; // the vtable pointer the call goes through
        r[RDI] = 0x1234;
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        // mov rax,[rdi] ; mov rcx,rax ; call qword [rax+8]
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08]);

        let answer = skip(guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0));

        assert_eq!(answer.family, Family::Vtable);
        assert_eq!(answer.reg, Some((RAX as u8, 0)));
        assert_eq!(answer.rip, rip + 9, "past the call, not into its slot");
        let mut after = state;
        answer.apply(&mut after);
        assert_eq!(after.regs[RAX], 0, "a call returns in rax");
        assert_eq!(after.rip, rip + 9);
        assert_eq!(guard.counts().vtable(), 1);
    }

    #[test]
    fn a_vtable_call_whose_load_the_walk_back_cannot_prove_is_declined() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x100;
        let state = State::new(rip, regs());
        // call qword [rax+8], and nothing before it: the register it goes
        // through was not filled by a load this guard knows.
        let code = Code::new(rip, &[0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x8, rip), &state, &code, 0),
            Outcome::Declined(Decline::LoadUnproven(Family::Vtable)),
            "a call of the shape whose load does not check out is refused, and said so"
        );
        assert_eq!(guard.counts().vtable(), 0, "a refusal is not a skip");
    }

    #[test]
    fn a_vtable_call_outside_a_title_image_is_refused() {
        let guard = NullSkip::new(Switches::all());
        let rip = IMAGE + 0x100;
        let state = State::new(rip, regs());
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0),
            Outcome::Ignored,
            "our code's, the runtime's or the driver's null is not the title's"
        );
    }

    #[test]
    fn a_vtable_call_whose_register_is_not_null_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0x2_0000_0000;
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0),
            Outcome::Ignored,
            "the fault must be the null slot the call reads, not one near it"
        );
    }

    #[test]
    fn a_vtable_call_whose_access_is_a_write_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0; // the call goes through a null vtable pointer
        r[RDI] = 0x1234;
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        // mov rax,[rdi] ; call qword [rax+8], and a write to that slot: a call reads it, so a
        // store of the same shape is no virtual call and no guard's.
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::write(0x8, rip + 3), &state, &code, 0),
            Outcome::Ignored,
            "the access direction is part of the shape"
        );
        assert_eq!(guard.counts().vtable(), 0);
    }

    #[test]
    fn a_vtable_call_whose_load_fills_a_different_register_is_declined() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0; // the register the call goes through
        r[RDI] = 0x1234; // a live object whose field is the null vtable pointer
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        // mov rdx,[rdi] ; call qword [rax+8]: the only load nearby fills rdx, not rax.
        let code = Code::new(rip, &[0x48, 0x8b, 0x17, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 3), &state, &code, 0),
            Outcome::Declined(Decline::LoadUnproven(Family::Vtable)),
            "a load into another register is not the load that filled this one"
        );
        assert_eq!(guard.counts().vtable(), 0);
    }

    #[test]
    fn a_vtable_call_with_a_store_between_the_load_and_the_call_is_declined() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0;
        r[RDI] = 0x1234;
        r[RSI] = 0x5678;
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        // mov rax,[rdi] ; mov [rsi],rcx ; call qword [rax+8]. The store is not argument setup:
        // nothing proves rax still holds what the load read.
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0x48, 0x89, 0x0e, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0),
            Outcome::Declined(Decline::LoadUnproven(Family::Vtable)),
            "an instruction that touches memory between the load and the call ends the walk"
        );
        assert_eq!(guard.counts().vtable(), 0);
    }

    #[test]
    fn a_vtable_call_with_a_memory_operand_move_between_is_declined() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0;
        r[RDI] = 0x1234;
        r[RSI] = 0x5678;
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        // mov rax,[rdi] ; mov rcx,[rsi] ; call qword [rax+8]: the middle move reads memory, so it
        // is not one of the register moves the walk back accepts.
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0x48, 0x8b, 0x0e, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0),
            Outcome::Declined(Decline::LoadUnproven(Family::Vtable)),
            "only register moves may sit between the load and the call"
        );
        assert_eq!(guard.counts().vtable(), 0);
    }

    // --- the chain guard --------------------------------------------------

    #[test]
    fn a_chain_load_through_a_null_base_is_skipped_with_its_destination_zeroed() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0;
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        // movzx r8d, word [rax+0x18]: a word field, not the eight-byte form.
        let code = Code::new(rip, &[0x44, 0x0f, 0xb7, 0x40, 0x18]);

        let answer = skip(guard.decide(Fault::read(0x18, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::Chain);
        assert_eq!(answer.reg, Some((R8 as u8, 0)));
        assert_eq!(answer.rip, rip + 5);
        let mut after = state;
        answer.apply(&mut after);
        assert_eq!(after.regs[R8], 0, "the chain goes on as a null pointer");
        assert_eq!(guard.counts().chain(), 1);
    }

    #[test]
    fn a_chain_load_through_the_all_ones_sentinel_base_is_skipped() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = u64::MAX; // the sentinel a failed lookup leaves in a slot
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);

        let answer = skip(guard.decide(Fault::read(0x17, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::Chain);
        assert_eq!(answer.reg, Some((RAX as u8, 0)));
    }

    #[test]
    fn a_chain_load_through_a_wild_base_that_faults_at_the_sentinel_is_skipped() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        // Non-canonical: bit 47's sign extension does not reach the top.
        r[RAX] = 0x0000_8000_0000_0000;
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);

        let answer = skip(guard.decide(Fault::read(u64::MAX, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::Chain);
        assert_eq!(answer.reg, Some((RAX as u8, 0)));
    }

    #[test]
    fn a_chain_load_through_a_canonical_base_that_faults_at_the_sentinel_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0x1_0000_0000; // canonical, and neither null nor the sentinel
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);

        assert_eq!(
            guard.decide(Fault::read(u64::MAX, rip), &state, &code, 0),
            Outcome::Ignored,
            "the all-ones fault corroborates a wild base only when the base is not canonical"
        );
        assert_eq!(guard.counts().chain(), 0);
    }

    #[test]
    fn a_chain_load_through_a_non_canonical_base_not_at_the_sentinel_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0x0000_8000_0000_0000; // non-canonical: no run of the race names memory with it
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);

        assert_eq!(
            guard.decide(Fault::read(0x18, rip), &state, &code, 0),
            Outcome::Ignored,
            "non-canonicality alone is not corroboration; the fault must be the CPU's all-ones"
        );
        assert_eq!(guard.counts().chain(), 0);
    }

    #[test]
    fn a_store_through_a_null_base_is_not_the_chain_guard() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x200;
        let state = State::new(rip, regs());
        // mov rax,[rax+0x18], but the fault is a write: not a load at all.
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);

        assert_eq!(
            guard.decide(Fault::write(0x18, rip), &state, &code, 0),
            Outcome::Ignored
        );
        assert_eq!(guard.counts().chain(), 0);
    }

    // --- the small-write guard --------------------------------------------

    #[test]
    fn a_small_write_through_a_header_word_is_skipped() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0xf0; // a size where a pointer belongs
        let rip = IMAGE + 0x300;
        let state = State::new(rip, r);
        // mov [rax+8], dl
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);

        let answer = skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::SmallWrite);
        assert_eq!(answer.reg, None, "a store writes no register of ours");
        assert_eq!(answer.rip, rip + 3);
        assert_eq!(guard.counts().small_write(), 1);
    }

    /// The base and fault the store-form tests use: `rax = 0xf0`, `[rax+8] = 0xf8`.
    fn store_state(rip: u64) -> State {
        let mut r = regs();
        r[RAX] = 0xf0;
        State::new(rip, r)
    }

    #[test]
    fn a_register_store_is_skipped_whole() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x300;
        let state = store_state(rip);
        // mov [rax+8], edx: the 89 form, three bytes.
        let code = Code::new(rip, &[0x89, 0x50, 0x08]);

        let answer = skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::SmallWrite);
        assert_eq!(answer.rip, rip + 3, "the whole store, not its first byte");
    }

    #[test]
    fn a_byte_immediate_store_is_skipped_whole() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x300;
        let state = store_state(rip);
        // mov byte [rax+8], 0x7f: C6 /0 with its one immediate byte.
        let code = Code::new(rip, &[0xc6, 0x40, 0x08, 0x7f]);

        let answer = skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::SmallWrite);
        assert_eq!(answer.rip, rip + 4, "the immediate is part of the store");
    }

    #[test]
    fn a_dword_immediate_store_is_skipped_whole() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x300;
        let state = store_state(rip);
        // mov dword [rax+8], 0x12345678: C7 /0 with its four immediate bytes.
        let code = Code::new(rip, &[0xc7, 0x40, 0x08, 0x78, 0x56, 0x34, 0x12]);

        let answer = skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::SmallWrite);
        assert_eq!(answer.rip, rip + 7, "the immediate is part of the store");
    }

    #[test]
    fn a_word_sized_immediate_store_is_skipped_whole() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x300;
        let state = store_state(rip);
        // mov word [rax+8], 0x1234: the 66 prefix narrows C7's immediate to two bytes.
        let code = Code::new(rip, &[0x66, 0xc7, 0x40, 0x08, 0x34, 0x12]);

        let answer = skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::SmallWrite);
        assert_eq!(answer.rip, rip + 6, "two immediate bytes, not four");
    }

    #[test]
    fn a_vex_store_is_skipped_whole() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x300;
        let state = store_state(rip);
        // vmovsd [rax+8], xmm2: VEX.0F 11 /r, no immediate.
        let code = Code::new(rip, &[0xc5, 0xf9, 0x11, 0x50, 0x08]);

        let answer = skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::SmallWrite);
        assert_eq!(
            answer.rip,
            rip + 5,
            "the VEX prefix bytes are part of the store"
        );
    }

    #[test]
    fn a_store_whose_immediate_is_truncated_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x300;
        let state = store_state(rip);
        // C7 /0 says four immediate bytes; the window ends after two of them.
        let code = Code::new(rip, &[0xc7, 0x40, 0x08, 0x12, 0x34]);

        assert_eq!(
            guard.decide(Fault::write(0xf8, rip), &state, &code, 0),
            Outcome::Ignored,
            "an instruction cut off before its immediate is not one to skip"
        );
        assert_eq!(guard.counts().small_write(), 0);
    }

    #[test]
    fn a_write_to_address_zero_is_the_titles_own_kill_and_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x300;
        let state = State::new(rip, regs());
        // mov [rax], dl, with rax null: the watchdog's deliberate kill.
        let code = Code::new(rip, &[0x88, 0x10]);

        assert_eq!(
            guard.decide(Fault::write(0, rip), &state, &code, 0),
            Outcome::Ignored,
            "skipping it would turn the title's quit into a silent continue"
        );
        assert_eq!(guard.counts().small_write(), 0);
    }

    #[test]
    fn a_small_write_outside_a_title_image_is_refused() {
        let guard = NullSkip::new(Switches::all());
        let mut r = regs();
        r[RAX] = 0xf0;
        let rip = IMAGE + 0x300;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::write(0xf8, rip), &state, &code, 0),
            Outcome::Ignored
        );
    }

    #[test]
    fn a_small_write_whose_base_is_not_the_fault_address_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0xf0;
        let rip = IMAGE + 0x300;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::write(0xf9, rip), &state, &code, 0),
            Outcome::Ignored,
            "the fault must be the store's own address"
        );
    }

    #[test]
    fn a_fault_outside_every_image_is_no_guards_fault_whatever_its_shape() {
        // The handler asks `answers_in` before it reads the faulting page (that read is the one
        // dereference it makes of a page it does not own), so a `Rip` outside the table must be
        // one no guard could answer: every family's exact skip shape, at a base nothing registered,
        // and the module still ignores all three.
        let guard = NullSkip::new(Switches::all());
        let outside = IMAGE;
        assert!(!guard.answers_in(outside), "nothing is registered yet");

        // the vtable shape
        let mut r = regs();
        r[RDI] = 0x1234;
        let rip = outside + 0x100;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0xff, 0x50, 0x08]);
        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 3), &state, &code, 0),
            Outcome::Ignored
        );

        // the chain shape
        assert_eq!(chain_at(&guard, outside + 0x200, 0), Outcome::Ignored);

        // the small-write shape
        let mut r = regs();
        r[RAX] = 0xf0;
        let rip = outside + 0x300;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);
        assert_eq!(
            guard.decide(Fault::write(0xf8, rip), &state, &code, 0),
            Outcome::Ignored
        );

        assert_eq!(
            (
                guard.counts().vtable(),
                guard.counts().chain(),
                guard.counts().small_write()
            ),
            (0, 0, 0),
            "no family answered, so no early return of the handler can change an answer"
        );

        // The same three shapes inside the image are answered — containment is the only thing the
        // handler now checks before it reads, and it is not what refuses a real fault.
        titled(&guard);
        assert!(guard.answers_in(outside + 0x200));
        assert!(
            !guard.answers_in(outside + IMAGE_LEN as u64),
            "the end is not in it"
        );

        // the vtable shape
        let mut r = regs();
        r[RDI] = 0x1234;
        let rip = outside + 0x100;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0xff, 0x50, 0x08]);
        skip(guard.decide(Fault::read(0x8, rip + 3), &state, &code, 0));

        // the chain shape
        skip(chain_at(&guard, outside + 0x200, 0));

        // the small-write shape
        let mut r = regs();
        r[RAX] = 0xf0;
        let rip = outside + 0x300;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);
        skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));
    }

    /// The assertion `decide` makes on a debug build is reachable: a guard added without its
    /// containment test would answer exactly this — a real skip's `Answer` at a `Rip` outside every
    /// image — and the module fails loudly on it rather than skipping our code's fault. (The other
    /// direction is every skip in this file: a condition that fired inside an image would fail all
    /// 48.)
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "outside every title image")]
    fn a_skip_at_a_rip_outside_every_image_fails_the_assertion() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let answer = skip(chain_at(&guard, IMAGE + 0x200, 0));
        let outside = Fault::read(0x18, IMAGE + IMAGE_LEN as u64);

        super::assert_skip_in_image(guard.images(), outside, &Outcome::Skipped(answer));
    }

    // --- the address bounds -----------------------------------------------

    #[test]
    fn the_null_limit_is_64_kib() {
        assert_eq!(NULL_LIMIT, 0x1_0000, "the whole family's address bound");
    }

    #[test]
    fn a_vtable_fault_at_the_limit_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0;
        r[RDI] = 0x1234;
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x1_0000, rip + 3), &state, &code, 0),
            Outcome::Ignored,
            "the limit itself (64 KiB) is already no null page"
        );
    }

    #[test]
    fn a_chain_fault_one_byte_below_the_limit_is_skipped() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0;
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        // mov rax,[rax+0xffff]: the last address the bound allows.
        let code = Code::new(rip, &[0x48, 0x8b, 0x80, 0xff, 0xff, 0x00, 0x00]);

        let answer = skip(guard.decide(Fault::read(0xffff, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::Chain);
        assert_eq!(answer.rip, rip + 7);
    }

    #[test]
    fn a_chain_load_through_a_base_just_above_the_limit_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0x1_0000; // one byte above the null page, not a size or a count
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        // mov rax,[rax], with the base itself at the limit.
        let code = Code::new(rip, &[0x48, 0x8b, 0x00]);

        assert_eq!(
            guard.decide(Fault::read(0x1_0000, rip), &state, &code, 0),
            Outcome::Ignored,
            "a base at the limit is not small"
        );
    }

    #[test]
    fn a_chain_load_through_a_negative_base_that_wraps_to_the_fault_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        // Canonical (sign-extended bit 47), neither zero nor the sentinel: `base + 0x18` wraps to
        // address 0. Without the base condition its fault address would look like the race's.
        r[RAX] = 0xffff_ffff_ffff_ffe8;
        let rip = IMAGE + 0x200;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);

        assert_eq!(
            guard.decide(Fault::read(0, rip), &state, &code, 0),
            Outcome::Ignored,
            "a negative pointer is not a null one, whatever its low 64 bits add up to"
        );
        assert_eq!(guard.counts().chain(), 0);
    }

    #[test]
    fn a_small_write_one_byte_below_the_limit_is_skipped() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0xfff7;
        let rip = IMAGE + 0x300;
        let state = State::new(rip, r);
        // mov [rax+8], dl: the base and the offset end at the bound, not past it.
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);

        let answer = skip(guard.decide(Fault::write(0xffff, rip), &state, &code, 0));

        assert_eq!(answer.family, Family::SmallWrite);
    }

    #[test]
    fn a_small_write_at_the_limit_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0xfff8;
        let rip = IMAGE + 0x300;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::write(0x1_0000, rip), &state, &code, 0),
            Outcome::Ignored,
            "one byte past 64 KiB is no header word"
        );
        assert_eq!(guard.counts().small_write(), 0);
    }

    #[test]
    fn a_vtable_fault_that_is_not_the_calls_slot_is_refused() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0; // the call goes through a null vtable pointer
        r[RDI] = 0x1234;
        let rip = IMAGE + 0x100;
        let state = State::new(rip, r);
        // mov rax,[rdi] ; call qword [rax+8], but the fault is one slot over.
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0xff, 0x50, 0x08]);

        assert_eq!(
            guard.decide(Fault::read(0x10, rip + 3), &state, &code, 0),
            Outcome::Ignored,
            "the access must be the slot the call reads, not one near it"
        );
    }

    #[test]
    fn a_vtable_site_stops_being_skipped_after_its_allowance() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let mut r = regs();
        r[RAX] = 0;
        r[RDI] = 0x1234;
        let rip = IMAGE + 0x500;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0xff, 0x50, 0x08]);

        for n in 1..=8 {
            let answer = skip(guard.decide(Fault::read(0x8, rip + 3), &state, &code, 1000));
            assert_eq!(answer.skip, n);
        }
        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 3), &state, &code, 1000),
            Outcome::Declined(Decline::SiteLimit(Family::Vtable)),
            "the vtable guard has the same window and allowance as the others"
        );
        assert_eq!(guard.counts().vtable(), 8);
    }

    #[test]
    fn a_fault_of_no_guards_shape_is_left_to_the_crash_report() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x200;
        let state = State::new(rip, regs());
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);

        assert_eq!(
            guard.decide(Fault::read(0x1_0000, rip), &state, &code, 0),
            Outcome::Ignored,
            "an address above the null page is nobody's race"
        );
        let other = Code::new(rip, &[0xcc, 0x90, 0x90, 0x90]);
        assert_eq!(
            guard.decide(Fault::read(0x18, rip), &state, &other, 0),
            Outcome::Ignored,
            "an instruction no guard decodes is reported as before"
        );
    }

    // --- the loop breaker -------------------------------------------------

    /// The chain load the site tests use: `mov rax,[rax+0x18]` with `rax` null.
    fn chain_at(guard: &NullSkip, rip: u64, now: u64) -> Outcome {
        let mut r = regs();
        r[RAX] = 0;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x40, 0x18]);
        guard.decide(Fault::read(0x18, rip), &state, &code, now)
    }

    #[test]
    fn a_site_that_keeps_faulting_stops_being_skipped_after_its_allowance() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x400;

        for n in 1..=8 {
            let answer = skip(chain_at(&guard, rip, 1000));
            assert_eq!(answer.skip, n, "the count at the site");
        }
        assert_eq!(
            chain_at(&guard, rip, 1000),
            Outcome::Declined(Decline::SiteLimit(Family::Chain)),
            "a guard that hides an infinite loop is worse than the crash it hides"
        );
        assert_eq!(guard.counts().chain(), 8);
    }

    #[test]
    fn a_sites_allowance_comes_back_after_its_window() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let rip = IMAGE + 0x400;
        for _ in 0..8 {
            skip(chain_at(&guard, rip, 1000));
        }

        assert_eq!(
            chain_at(&guard, rip, 1059),
            Outcome::Declined(Decline::SiteLimit(Family::Chain)),
            "inside the window the allowance stays spent"
        );
        let answer = skip(chain_at(&guard, rip, 1060));
        assert_eq!(answer.skip, 1, "a quiet window restores the allowance");
    }

    #[test]
    fn a_full_site_table_refuses_rather_than_skipping_an_uncounted_site() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);

        for i in 0..64u64 {
            skip(chain_at(&guard, IMAGE + 0x1000 + i * 0x10, 1000));
        }
        assert_eq!(guard.counts().sites(), 64);
        assert_eq!(
            chain_at(&guard, IMAGE + 0x1000 + 64 * 0x10, 1000),
            Outcome::Declined(Decline::SiteLimit(Family::Chain)),
            "a site the table has no room for is not skipped"
        );
        assert_eq!(guard.counts().chain(), 64);
    }

    // --- the report and the switches --------------------------------------

    #[test]
    fn each_family_counts_its_own_skips_and_the_report_names_them() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);

        // one vtable call
        let rip = IMAGE + 0x500;
        let state = State::new(rip, {
            let mut r = regs();
            r[RDI] = 0x10;
            r
        });
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08]);
        skip(guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0));

        // two chain loads at two sites
        skip(chain_at(&guard, IMAGE + 0x600, 0));
        skip(chain_at(&guard, IMAGE + 0x640, 0));

        // one small write
        let rip = IMAGE + 0x700;
        let state = State::new(rip, {
            let mut r = regs();
            r[RAX] = 0xf0;
            r
        });
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);
        skip(guard.decide(Fault::write(0xf8, rip), &state, &code, 0));

        assert_eq!(guard.counts().vtable(), 1);
        assert_eq!(guard.counts().chain(), 2);
        assert_eq!(guard.counts().small_write(), 1);
        assert_eq!(guard.counts().sites(), 4);
        assert_eq!(
            guard.report(),
            "null skips (at exit): vtable 1, chain 2, small write 1, sites 4"
        );
    }

    #[test]
    fn the_counters_line_is_the_report_text_and_names_the_moment() {
        // What this pins: the `Display` and the owned `String` (`report`, `report_at`) are the same
        // text, for each moment the crash path names. It does **not** pin the no-allocation
        // property — a `Display` named as a tracing argument is that by construction, and the only
        // place the difference could be observed is the subscriber's, which no test here reaches:
        // the two call sites (`crates/larp-loader/src/crash.rs`) are review-only.
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        assert_eq!(guard.counts_line().to_string(), guard.report());
        assert_eq!(
            guard.counts_line_at("at crash report").to_string(),
            guard.report_at("at crash report")
        );
        assert_eq!(
            guard.counts_line().to_string(),
            "null skips (at exit): vtable 0, chain 0, small write 0, sites 0"
        );

        skip(chain_at(&guard, IMAGE + 0x200, 0));
        assert_eq!(
            guard.counts_line_at("at crash report").to_string(),
            "null skips (at crash report): vtable 0, chain 1, small write 0, sites 1"
        );
    }

    #[test]
    fn the_skip_line_names_the_family_the_site_the_fault_and_the_number_at_the_site() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        let answer = skip(chain_at(&guard, IMAGE + 0x200, 0));

        assert_eq!(
            answer.line(),
            "skipped: null chain load at 0x140000200, fault 0x18, count 1 (family total 1)"
        );
    }

    #[test]
    fn a_switch_off_leaves_its_family_unanswered_and_the_others_as_they_were() {
        let guard = NullSkip::new(Switches {
            vtable: false,
            chain: true,
            small_write: false,
        });
        titled(&guard);

        // the vtable site, answered when its switch is on
        let mut r = regs();
        r[RDI] = 0x10;
        let rip = IMAGE + 0x500;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08]);
        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0),
            Outcome::Ignored
        );

        // the small write, ditto
        let mut r = regs();
        r[RAX] = 0xf0;
        let rip = IMAGE + 0x700;
        let state = State::new(rip, r);
        let code = Code::new(rip, &[0x88, 0x50, 0x08]);
        assert_eq!(
            guard.decide(Fault::write(0xf8, rip), &state, &code, 0),
            Outcome::Ignored
        );

        // the chain load, on
        skip(chain_at(&guard, IMAGE + 0x600, 0));

        assert_eq!(guard.counts().vtable(), 0);
        assert_eq!(guard.counts().chain(), 1);
        assert_eq!(guard.counts().small_write(), 0);
    }

    // --- the title image table --------------------------------------------

    #[test]
    fn a_title_image_is_skipped_in_only_while_it_is_mapped() {
        let guard = NullSkip::new(Switches::all());
        titled(&guard);
        skip(chain_at(&guard, IMAGE + 0x800, 0));

        // The loader's unload path (`LoadedImage::unload` -> `crash::title_image_unmapped`) goes
        // through this method.
        guard.image_unmapped(IMAGE);

        assert_eq!(
            chain_at(&guard, IMAGE + 0x840, 0),
            Outcome::Ignored,
            "no code there is the title's any more"
        );
    }

    #[test]
    fn a_freed_slot_keeps_no_length_so_the_next_image_is_never_read_with_the_old_end() {
        // The slot's own state, not `contains`: a freed slot must hold neither a base nor an
        // extent. A length left behind is what a registration that wins the slot in the window
        // would be read with — a live image, silently un-skippable, no counter and no WARN.
        let guard = NullSkip::new(Switches::all());
        guard.images().register(IMAGE, IMAGE_LEN);
        let index = (0..TITLE_IMAGES)
            .find(|&i| guard.images().slot(i).0 == IMAGE)
            .expect("the image took a slot");

        guard.image_unmapped(IMAGE);

        assert_eq!(
            guard.images().slot(index),
            (0, 0),
            "a freed slot holds no base and no length"
        );
    }

    /// FreeLibrary-then-LoadLibrary: the same base, a different length. The production shape of a
    /// slot's reuse — a DLL that fails and is loaded again lands at the address the first one had.
    #[test]
    fn a_freed_slot_takes_the_same_base_again_with_the_new_length() {
        let guard = NullSkip::new(Switches::all());
        guard.images().register(IMAGE, IMAGE_LEN);
        skip(chain_at(&guard, IMAGE + 0x200, 0));

        guard.image_unmapped(IMAGE);
        assert!(!guard.images().contains(IMAGE + 0x200), "unmapped");
        assert_eq!(
            chain_at(&guard, IMAGE + 0x200, 0),
            Outcome::Ignored,
            "no code in the freed range is the title's"
        );

        let short: usize = 0x8000;
        let short_end = IMAGE + short as u64;
        guard.images().register(IMAGE, short);
        assert!(
            guard.images().contains(IMAGE + 0x200),
            "the reloaded image's code is skipped in again"
        );
        assert!(
            guard.images().contains(short_end - 1),
            "its last byte is in it"
        );
        assert!(
            !guard.images().contains(short_end),
            "and the first byte past it is not: the length is the new image's, not the old one's"
        );
        skip(chain_at(&guard, IMAGE + 0x200, 0));
        assert_eq!(guard.counts().chain(), 2);
    }

    /// A base registered while it is already live is one span with the new length: the reload
    /// Windows maps at an address it did not free, and the update path that keeps 32 slots for 32
    /// images.
    #[test]
    fn registering_a_live_base_again_updates_its_length_in_place() {
        let guard = NullSkip::new(Switches::all());
        let short: usize = 0x8000;
        let short_end = IMAGE + short as u64;
        guard.images().register(IMAGE, IMAGE_LEN);
        assert!(guard.images().contains(IMAGE + IMAGE_LEN as u64 - 1));

        guard.images().register(IMAGE, short);

        assert!(
            !guard.images().contains(short_end),
            "the old, longer end is gone"
        );
        assert!(guard.images().contains(short_end - 1), "the new end");
        assert_eq!(
            (0..TITLE_IMAGES)
                .filter(|&i| guard.images().slot(i).0 != 0)
                .count(),
            1,
            "one base is one slot, not a second span over the first"
        );
    }

    #[test]
    fn a_free_slot_covers_no_address_whatever_its_length_says() {
        // `contains` is what keeps every guard inside a title image, so the ways it may say no are
        // pinned directly: a slot with no base is free however long its span reads (the state a
        // lost length would leave), and the end of a span belongs to the next image.
        assert!(
            !inside(0, IMAGE_LEN as u64, 0x10),
            "a free slot covers nothing"
        );
        assert!(!inside(0, IMAGE_LEN as u64, 0), "not even address 0");
        assert!(inside(IMAGE, IMAGE_LEN as u64, IMAGE));
        assert!(inside(
            IMAGE,
            IMAGE_LEN as u64,
            IMAGE + IMAGE_LEN as u64 - 1
        ));
        assert!(
            !inside(IMAGE, IMAGE_LEN as u64, IMAGE + IMAGE_LEN as u64),
            "the end is the next image's"
        );
        assert!(
            !inside(IMAGE, IMAGE_LEN as u64, IMAGE - 1),
            "nor the byte below it"
        );
    }

    #[test]
    fn a_table_of_thirty_two_slots_serves_forty_failed_loads() {
        let guard = NullSkip::new(Switches::all());
        // Forty failed loads, each mapped at a different base and unmapped again: without the
        // unregister call the 32-slot table fills, and later images are never skipped in.
        let mut last = 0;
        for i in 0..40u64 {
            last = IMAGE + i * 0x1000_0000;
            guard.images().register(last, IMAGE_LEN);
            assert!(guard.images().contains(last), "image {i} registered");
            guard.image_unmapped(last);
            assert!(!guard.images().contains(last), "image {i} unregistered");
        }
        guard.images().register(last, IMAGE_LEN);
        assert!(
            guard.images().contains(last),
            "the slot the unmap freed is reused"
        );
    }
}
