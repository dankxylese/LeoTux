//! The host calls a submission makes — an allocator claimed and a list
//! `Reset` onto it, the list `Close`d, and the `ExecuteCommandLists` on a host
//! queue — timed and counted, in every build, printed behind the frame line
//! with `LARP_CARD_TIMES` (`crate::cardcalls`'s [`line`]).
//!
//! Why these calls. The 958 ms `mips` and 872 ms `preludes` stalls of the
//! 2026-12-11 dig are in one submission each, unnoted, with the card idle to
//! 34 % and no thread waiting on a lock: what is left is a call into the
//! driver that blocked. Wine's own memory-map lock was ruled out by
//! `crate::vmcalls`; these four are the host calls both stages share, and one
//! of them — an allocator handed to a list while an earlier list recorded from
//! it is still on the card (`crate::allocators`, `claim`) — has a
//! fence-shaped reason to block. A stage row says *where* the second was; this
//! says *which call* it was, which is what a run can be spent on.
//!
//! Not a stage. The stage rows (`crate::submitzones`) are the submission
//! lock holder's and are summed only inside a submission; these calls are made
//! by the sends that run *ahead* of one, by a drain under a held part, and by
//! the title's threads, and every one of them is counted wherever it is made.
//! The line is printed beside the stage rows, at the same switch and once a
//! second, so a reader has both at once.
//!
//! What the rows mean together. `allocators::open` is the whole call — the
//! claim of one of the thread's allocators, a taking from the reset pool or a
//! making, and the `Reset` of the list onto it — and `list.Reset` is that
//! `Reset` alone, inside its open. Both are counted, each as a call of its own;
//! what is counted once is the *wait*: an open whose own part is under the bar
//! and whose reset is over it is that reset and not a second slow call, so a
//! 960 ms open with a 958 ms reset in it reads one slow call of 958 ms, not
//! 1,918 ms of two ([`Window::contained`]). The reset's microseconds stay inside the open's,
//! which is the span that was spent, and the line says which of the two figures
//! it leaves where. `crate::allocators::line` says which allocator the open was
//! handed — one whose lists had all landed, one taken for the open, or one whose
//! lists may still be on the card, which is the only one that can wait — so a
//! slow open here and the pool it was made on are one finding.
//!
//! Which call, and on what. The slow call of a window is named with the object
//! it was made on — the address of the allocator a reset was made onto, of a
//! list a close was made on, of the queue an `ExecuteCommandLists` went to and
//! the number of lists it was given ([`On`]) — and with the thread that made
//! it, and whether that thread held the submission lock when the call returned
//! (`crate::host::submitting_tid`, the owner the stage rows are summed for). A
//! reset that blocked on the submitting thread and one that blocked on a worker
//! are different findings, and the line tells them apart.
//!
//! And an open is named with the path it took (`crate::allocators::Where`):
//! the object says which allocator the call was made on, the path says which
//! kind of pool it came from, and the two are different findings. An open onto
//! a pool whose lists had all landed has been reset (as far as this build can
//! tell — the allocators module says why it may only have been *asked* to be),
//! so it should cost the driver nothing; one onto a pool whose lists may still
//! be on the card is the wait the policy leaves; one taken for the open or past
//! the ceiling is a fresh pool. The window also counts its slow opens by path,
//! so a second's slow ones are split by where they came from and not only the
//! longest of them.
//!
//! And the stall line. A call in flight is published at its start and cleared
//! when it is made ([`in_flight`]), so `LARP_STALL_S`'s report — through
//! `crate::host::submitting_now`, the line that says what the submitting thread
//! is doing, and who holds what, for how long — names the call of ours the
//! stalled thread is inside, once that call has been in flight for the bar. A
//! stall's figure and this line are then read together without guessing which
//! host call covered it.
//!
//! With the switch off a call costs one atomic load (`crate::cardzones::times`
//! reads its `OnceLock`) and nothing else: no clock read, no counter, no word
//! of the flight table touched — every timer returns into `f` before it reaches
//! one. With it on, a call costs two clock reads, six stores in the flight
//! table, and one turn of the window's lock ([`WINDOW`]: a call's figures are
//! charged and taken whole, so no call can be printed in halves), and the
//! line's formatter runs once a second.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

use windows::core::Interface;

use crate::allocators::Where;

/// The host calls timed here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Call {
    /// `crate::allocators::open`: the claim of an allocator for a list, a
    /// taking from the reset pool or a making, and the `Reset` of the list
    /// onto it ([`Call::Reset`] is that part alone).
    Open,
    /// The `ID3D12GraphicsCommandList::Reset` inside an [`Call::Open`].
    Reset,
    /// A host list's `Close`.
    Close,
    /// `ExecuteCommandLists` of a submission's lists on a host queue.
    Execute,
}

/// How many calls are counted: one row each in the line.
pub(crate) const KINDS: usize = 4;

/// [`Call`]s by their number, for the tables keyed by one.
const CALLS: [Call; KINDS] = [Call::Open, Call::Reset, Call::Close, Call::Execute];

/// What the line calls them.
const NAMES: [&str; KINDS] = [
    "allocators::open",
    "list.Reset (inside an open)",
    "list.Close",
    "ExecuteCommandLists",
];

/// A call this long is not the call: it is a wait inside the driver — the
/// one allocator a list is reset onto still being read by the card, a queue
/// with no room, a fence's worth of work not yet done. Ten milliseconds, as
/// `crate::vmcalls` takes it: a frame is 16, and a stall is 900.
const SLOW_US: u64 = 10_000;

/// Per call: calls, microseconds, calls of [`SLOW_US`] or more, and their
/// microseconds.
const FIELDS: usize = 4;

/// What a call was made on: the object, as the address the log can carry
/// ([`On::Allocator`], [`On::List`]) or the queue's index with how many lists
/// it was given ([`On::Queue`]) — plain integers, so charging a call allocates
/// nothing and the flight table holds one in words.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum On {
    /// Nothing the caller had to name.
    #[default]
    Nobody,
    /// An allocator of `crate::allocators`: its address, and whether it is of
    /// the copy queue's kind.
    Allocator { at: usize, copy: bool },
    /// A host list: its address.
    List { at: usize },
    /// A host queue (`crate::queues`), of how many lists it was given.
    Queue { queue: usize, lists: usize },
}

/// The kinds [`On::words`] writes.
const NOBODY: u64 = 0;
const ALLOCATOR: u64 = 1;
const LIST: u64 = 2;
const QUEUE: u64 = 3;

impl On {
    /// The allocator `allocator`, of `crate::allocators`'s kind `copy`.
    pub(crate) fn allocator(
        allocator: &windows::Win32::Graphics::Direct3D12::ID3D12CommandAllocator,
        copy: bool,
    ) -> On {
        On::Allocator { at: allocator.as_raw() as usize, copy }
    }

    /// The host list `list`.
    fn list(list: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList) -> On {
        On::List { at: list.as_raw() as usize }
    }

    /// The host `queue` (`crate::queues`' index), given `lists` lists.
    fn queue(queue: usize, lists: usize) -> On {
        On::Queue { queue, lists }
    }

    /// It in the words [`IN_FLIGHT`] holds: its kind, and two values.
    fn words(self) -> [u64; 3] {
        match self {
            On::Nobody => [NOBODY, 0, 0],
            On::Allocator { at, copy } => [ALLOCATOR, at as u64, u64::from(copy)],
            On::List { at } => [LIST, at as u64, 0],
            On::Queue { queue, lists } => [QUEUE, queue as u64, lists as u64],
        }
    }

    /// The `On` that [`On::words`] wrote; `On::Nobody` for a kind it never
    /// writes, so a half-written entry names nothing rather than the wrong
    /// object.
    fn of([kind, one, two]: [u64; 3]) -> On {
        match kind {
            ALLOCATOR => On::Allocator { at: one as usize, copy: two != 0 },
            LIST => On::List { at: one as usize },
            QUEUE => On::Queue { queue: one as usize, lists: two as usize },
            _ => On::Nobody,
        }
    }

    /// What the line says of it, with the `, ` that joins it — or nothing where
    /// the caller had nothing to name.
    fn said(self) -> String {
        match self {
            On::Nobody => String::new(),
            On::Allocator { at, copy } => {
                format!(", on the {} allocator {at:#x}", if copy { "copy" } else { "direct" })
            }
            On::List { at } => format!(", on the list {at:#x}"),
            On::Queue { queue, lists } => {
                format!(", on the {} queue, {lists} lists", crate::queues::name(queue))
            }
        }
    }
}

/// What a call made inside another one took, and what it was made on: the
/// `Reset` inside an [`Call::Open`], whose time the open's own span contains.
/// Written by [`timed_inner`], read by [`timed_open`]. `Copy` and held in a
/// `Cell`, so the pair costs no allocation and no lock.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Nested {
    /// Its microseconds.
    us: u64,
    /// What it was made on — the allocator the open claimed.
    on: On,
}

/// The slow call of a window, with what a reader needs to act on it: which
/// call it was, what it was made on, the thread that made it, and — for an
/// open — the path the open took.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Slow {
    /// Its microseconds — the reset's, where an open spent its time in one.
    us: u64,
    /// The call named.
    call: Call,
    /// What it was made on.
    on: On,
    /// The thread that made it.
    thread: u32,
    /// That thread held the submission lock when the call returned
    /// (`crate::host::submitting_tid`), as the submission's own work does.
    holder: bool,
    /// Where an open's allocator came from (`crate::allocators::Where`):
    /// `None` for a call that is not an open — a close or an
    /// `ExecuteCommandLists` is made on an object, not taken from a pool.
    path: Option<Where>,
}

/// One line's counts: every kind's four figures, the opens a slow reset was
/// slow in too, and the window's slowest call with the kind it was.
///
/// Charged whole ([`counted`]) and taken whole ([`take_window`]), both under
/// [`WINDOW`]'s lock. Taken word by word instead, one call's count could be
/// printed in one line and its microseconds in the next, and a window whose
/// only content was such a half printed nothing *after* the counters had been
/// drained — a slow call in the window it stalled, in no line at all. (The
/// mirror of that, a take landing between a reset's charge and its open's,
/// prints the pair as one slow call in each of two lines: rare, and each line's
/// own figures are whole.) The slowest is `None` until a call of the window is
/// timed, so a window whose calls are all under 1 µs keeps the kind of the call
/// it holds (a zero microsecond word beside a sentinel kind named
/// `allocators::open` for a window that made no open).
#[derive(Default)]
pub(crate) struct Window {
    calls: [[u64; FIELDS]; KINDS],
    /// The opens whose own part was under the bar with a reset that was over
    /// it: one wait, counted as the reset, in count and microseconds.
    contained: [u64; 2],
    /// The window's slow opens by the path each took (`Where::place`): the
    /// split of the slow ones, so a second says which kind of pool its slow
    /// opens came from and not only which one was the longest.
    slow_opens: [u64; Where::PLACES],
    longest: Option<Slow>,
}

/// The window being filled: written by each timed call, taken by the line.
/// A charge holds it for four adds and no host call, so no measured span
/// contains a wait for it; the line holds it once a second, for one move.
static WINDOW: Mutex<Window> = Mutex::new(Window {
    calls: [[0; FIELDS]; KINDS],
    contained: [0; 2],
    slow_opens: [0; Where::PLACES],
    longest: None,
});

/// The window, at a panic's poison or not.
fn lock() -> std::sync::MutexGuard<'static, Window> {
    WINDOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the calls are timed and counted: the card's own switch
/// (`LARP_CARD_TIMES`), which is also when the line prints. A test build may
/// force it either way ([`set_on_for_test`]), as `crate::texsend` does, so a
/// test counts its own calls and nobody else's.
fn metered() -> bool {
    #[cfg(test)]
    match ON_TEST.load(Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    crate::cardzones::times()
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

/// A clean slate for a test of the module's globals — the window emptied, no
/// call left in flight, and the switch back to the environment's. They outlive
/// a test (a static outlives every thread), so a test that does not do this
/// sees the last one's.
#[cfg(test)]
fn reset_for_test() {
    *lock() = Window::default();
    for word in IN_FLIGHT.iter() {
        word.store(0, Relaxed);
    }
    ON_TEST.store(0, Relaxed);
}

/// The words one call in flight keeps in [`IN_FLIGHT`]: the thread that made
/// it, the microsecond it began, and what it is made on ([`On::words`]).
const FLIGHT: usize = 5;

/// The call in flight now, per kind, for the stall line ([`in_flight`]).
/// Written only with the switch on, read only by a stall report: one call per
/// kind at a time, and an open and its reset are two kinds.
static IN_FLIGHT: [AtomicU64; KINDS * FLIGHT] = [const { AtomicU64::new(0) }; KINDS * FLIGHT];

/// A call in flight, published for [`in_flight`] when it begins and cleared
/// when it is made — on drop, so a call that unwinds leaves no phantom.
struct InFlight {
    kind: usize,
}

impl InFlight {
    fn begin(call: Call, on: On, began: u64) -> InFlight {
        let kind = call as usize;
        let at = kind * FLIGHT;
        let [one, two, three] = on.words();
        // Cleared first and written last: a reader that catches the middle of
        // this sees no call in flight rather than half of one.
        IN_FLIGHT[at + 1].store(0, Relaxed);
        IN_FLIGHT[at].store(u64::from(crate::host::thread_id()), Relaxed);
        IN_FLIGHT[at + 2].store(one, Relaxed);
        IN_FLIGHT[at + 3].store(two, Relaxed);
        IN_FLIGHT[at + 4].store(three, Relaxed);
        // 0 is "no call in flight": a call that began in the clock's first
        // microsecond is held as one that began in its second.
        IN_FLIGHT[at + 1].store(began.max(1), Relaxed);
        InFlight { kind }
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        IN_FLIGHT[self.kind * FLIGHT + 1].store(0, Relaxed);
    }
}

/// `f`, the host call `call` on `on`, timed and counted: its microseconds
/// charged to its kind, its pace in the line.
#[inline]
pub(crate) fn timed<T>(call: Call, on: On, f: impl FnOnce() -> T) -> T {
    if !metered() {
        return f();
    }
    let began = crate::host::now_us();
    let flying = InFlight::begin(call, on, began);
    let r = f();
    let us = crate::host::now_us().saturating_sub(began);
    drop(flying);
    counted(call, on, us, Nested::default(), None);
    r
}

/// [`timed`] for an `allocators::open`: the `Reset` it makes inside it is a
/// call of its own ([`timed_inner`]), and the open is not charged a second time
/// for what that reset took — nor is the reset's identity left unsaid, because
/// the open names it where the reset is where its time went. `path` is where
/// the open's allocator came from (`crate::allocators::Where`): the open fills
/// the cell as it resolves its choice, and the slow call is named with it. One
/// word written with the switch on and nothing read with it off.
#[inline]
pub(crate) fn timed_open<T>(
    call: Call,
    on: On,
    nested: &Cell<Nested>,
    path: &Cell<Option<Where>>,
    f: impl FnOnce() -> T,
) -> T {
    if !metered() {
        return f();
    }
    let began = crate::host::now_us();
    let flying = InFlight::begin(call, on, began);
    nested.set(Nested::default());
    let r = f();
    let us = crate::host::now_us().saturating_sub(began);
    drop(flying);
    counted(call, on, us, nested.take(), path.take());
    r
}

/// [`timed`] for a call made inside another ([`timed_open`]): its microseconds
/// and what it was made on are noted in `outer`, so that a slow reset and the
/// open around it are one wait, named by the reset.
#[inline]
pub(crate) fn timed_inner<T>(call: Call, on: On, outer: &Cell<Nested>, f: impl FnOnce() -> T) -> T {
    if !metered() {
        return f();
    }
    let began = crate::host::now_us();
    let flying = InFlight::begin(call, on, began);
    let r = f();
    let us = crate::host::now_us().saturating_sub(began);
    drop(flying);
    let taken = outer.get();
    outer.set(Nested { us: taken.us.saturating_add(us), on });
    counted(call, on, us, Nested::default(), None);
    r
}

/// A host list's `Close`, timed and counted ([`timed`]), named with the list it
/// was made on.
#[inline]
pub(crate) fn close<T>(
    list: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList,
    f: impl FnOnce() -> T,
) -> T {
    timed(Call::Close, On::list(list), f)
}

/// `ExecuteCommandLists` of `lists` on the host `host` (`crate::queues`'
/// `queue`), timed and counted ([`timed`]).
#[inline]
pub(crate) fn execute(
    queue: usize,
    host: &windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue,
    lists: &[Option<windows::Win32::Graphics::Direct3D12::ID3D12CommandList>],
) {
    timed(Call::Execute, On::queue(queue, lists.len()), || {
        // The clears we made since the last submission are the ones this call
        // flushes before it does anything else (vkd3d-proton `command.c:24094`):
        // taken before the call, so the window is what it flushed and not what
        // raced it (`crate::clears`).
        crate::clears::flushed();
        // SAFETY: closed lists and one of our own host queues.
        unsafe { host.ExecuteCommandLists(lists) }
    });
}

/// One call of kind `call`, `us` long, charged to the window: every call in its
/// kind's calls and microseconds, a call of [`SLOW_US`] or more in its slow
/// ones too, and the slow call of the window — the `Reset` an open spent its
/// time in where that is what it did, the call itself otherwise — with what it
/// was made on, its thread, and (an open) the path it took.
///
/// `nested` is what a call inside this one took ([`timed_inner`]): it is not
/// charged to this call's slow count as a second wait, and where this call is
/// an open, the reset's microseconds and its allocator are what the line names.
/// `path` is the open's own ([`timed_open`]): a slow open is counted under the
/// path it took, and the window's slow call is named with it.
fn counted(call: Call, on: On, us: u64, nested: Nested, path: Option<Where>) {
    let thread = crate::host::thread_id();
    let holder = crate::host::submitting_tid() == thread;
    let slow = us >= SLOW_US;
    // What an open took beyond its reset: its own claim, its pools, its locks.
    let own = us.saturating_sub(nested.us);
    let mut window = lock();
    let mut row = window.calls[call as usize];
    row[0] = row[0].wrapping_add(1);
    row[1] = row[1].saturating_add(us);
    if slow {
        row[2] = row[2].wrapping_add(1);
        row[3] = row[3].saturating_add(us);
    }
    window.calls[call as usize] = row;
    if call == Call::Open
        && slow
        && let Some(path) = path
    {
        // The paths a second's slow opens came from, so a run that reads one
        // slow landed open in the longest figure knows whether it was the only
        // one and which pool it was: four adds, no allocation.
        window.slow_opens[path.place()] = window.slow_opens[path.place()].wrapping_add(1);
    }
    if call == Call::Open && slow && nested.us >= SLOW_US && own < SLOW_US {
        // One wait, one slow call: the open's own part was under the bar and
        // the reset inside it was not, so the reset is that call — where the
        // open was slow in its own right too, both are counted, being two
        // waits.
        window.contained[0] = window.contained[0].wrapping_add(1);
        window.contained[1] = window.contained[1].saturating_add(nested.us);
    }
    let named = match call {
        // The open spent its time in its reset: that is the call into the
        // driver, and the one a reader can act on.
        Call::Open if nested.us >= SLOW_US && own < SLOW_US => (nested.us, Call::Reset, nested.on),
        // An open whose own claim was slow is named with the allocator it got,
        // where it got one.
        Call::Open if nested.on != On::Nobody => (us, call, nested.on),
        _ => (us, call, on),
    };
    let (us, call, on) = named;
    if window.longest.is_none_or(|longest| us > longest.us) {
        // The path belongs to the open, and it outlives the name: a reset that
        // speaks for the open still says which pool it was made on, and a close
        // or an `ExecuteCommandLists` has none.
        window.longest = Some(Slow { us, call, on, thread, holder, path });
    }
}

/// The window's figures, emptied for the next line: one move, so a call lands
/// wholly in one window or wholly in the next.
fn take_window() -> Window {
    std::mem::take(&mut *lock())
}

/// With `LARP_CARD_TIMES`, beside the stage rows: the host calls of this
/// second, per frame. Nothing prints when no call was made.
pub(crate) fn line(frames: f64) {
    if !metered() {
        return;
    }
    let text = text(frames, crate::frame::current(), &take_window());
    if !text.is_empty() {
        tracing::info!("{text}");
    }
}

/// The slow call in flight now, for the stall line
/// (`crate::host::submitting_now`): the one a stall is inside, with what it was
/// made on and its thread, once it has been in flight for [`SLOW_US`].
///
/// Nothing when the switch is off (no call is published then), when no call of
/// ours is being made, or when none in flight has reached the bar. One call per
/// kind can be in flight, and an open contains its reset: where both are in
/// flight on one thread the reset is named, because that is the call inside the
/// driver — the open's own claim is the other case, and is named as the open it
/// is.
pub(crate) fn in_flight() -> Option<String> {
    if !metered() {
        return None;
    }
    let now = crate::host::now_us();
    let mut worst: Option<(u64, u32, Call, On)> = None;
    for kind in 0..KINDS {
        let at = kind * FLIGHT;
        let began = IN_FLIGHT[at + 1].load(Relaxed);
        if began == 0 {
            continue;
        }
        let us = now.saturating_sub(began);
        if us < SLOW_US {
            continue;
        }
        let call = CALLS[kind];
        let thread = IN_FLIGHT[at].load(Relaxed) as u32;
        let better = match worst {
            None => true,
            // An open wraps its reset: the reset is the wait.
            Some((at_us, at_thread, at_call, _)) => {
                (call == Call::Reset && at_call == Call::Open && thread == at_thread) || us > at_us
            }
        };
        if better {
            let on = On::of([
                IN_FLIGHT[at + 2].load(Relaxed),
                IN_FLIGHT[at + 3].load(Relaxed),
                IN_FLIGHT[at + 4].load(Relaxed),
            ]);
            worst = Some((us, thread, call, on));
        }
    }
    let (us, thread, call, on) = worst?;
    Some(format!(
        "the slow host call in flight is {}{}, {:.1} ms so far, made by {}",
        NAMES[call as usize],
        on.said(),
        us as f64 / 1e3,
        thread_said(thread, crate::host::submitting_tid() == thread),
    ))
}

/// The thread that made a call, as the log names threads (`crate::stall`'s
/// `name_of`), and whether it held the submission lock when the call returned.
fn thread_said(thread: u32, holder: bool) -> String {
    let name = crate::stall::name_of(thread);
    let named = if name.is_empty() { String::new() } else { format!(" \"{name}\"") };
    match holder {
        true => format!("thread {thread}{named}, the submission lock's holder"),
        false => format!("thread {thread}{named}"),
    }
}

/// Whether a kind's microseconds are in the line's time: every one but the
/// `list.Reset` an open contains, whose microseconds are inside the open's
/// already. Its calls and its slow ones are counted like every other kind's,
/// and the pair is one slow call ([`Window::contained`]).
fn in_the_totals(call: usize) -> bool {
    call != Call::Reset as usize
}

/// The window's slow opens by the path each took ([`Where::place`]), as the
/// line says them, with a leading `; `: only the paths that had one, in the
/// order the policy tries them, or nothing when no open of the window was slow.
/// Pure, so the split's text is a function a test reads.
fn slow_paths(by: &[u64; Where::PLACES]) -> String {
    let paths: Vec<String> = [
        Where::Landed,
        Where::Grown,
        Where::Shared { out: 0 },
        Where::Forced,
    ]
    .into_iter()
    .zip(by)
    .filter(|(_, n)| **n > 0)
    .map(|(path, n)| format!("{n} from {}", path.said()))
    .collect();
    if paths.is_empty() {
        String::new()
    } else {
        format!("; of the slow opens: {}", paths.join(", "))
    }
}

/// The line [`line`] prints, or nothing when no call was made. Pure in its
/// figures — the slow call's thread is named as the log names threads, which
/// reads a description and holds nothing.
///
/// Every call is in the calls' total, the reset an open contains among them;
/// the time it took is in its open's and no second time in the total, and an
/// open whose reset was slow is that one slow call — so `0 slow of N` is a
/// measurement, not a missing one, and a window with nothing slow still says
/// how many calls there were. Every kind that was called has a row, with the
/// count of its own calls that crossed the bar. The slow call is named with the
/// kind it was, what it was made on, the path an open took (which pool it came
/// from: `crate::allocators::Where`), its thread, and whether that thread held
/// the submission lock: one call that took the second is the figure a stall
/// line and this line have to agree on. The window's slow opens are split by
/// their paths beside it, so a second in which several landed opens were slow
/// says so and not only the longest.
pub(crate) fn text(frames: f64, frame: u64, window: &Window) -> String {
    let calls = &window.calls;
    if calls.iter().all(|c| c[0] == 0) {
        return String::new();
    }
    let total: u64 = calls.iter().map(|c| c[0]).sum();
    let micros: u64 = calls.iter().enumerate().filter(|(call, _)| in_the_totals(*call)).map(|(_, c)| c[1]).sum();
    let slow: u64 = calls.iter().map(|c| c[2]).sum::<u64>().saturating_sub(window.contained[0]);
    let slow_micros: u64 = calls.iter().map(|c| c[3]).sum::<u64>().saturating_sub(window.contained[1]);
    let per = |n: u64| n as f64 / frames;
    let ms = |n: u64| n as f64 / 1e3 / frames;
    let longest = match window.longest {
        Some(slow) => format!(
            "the longest {:.1} ms ({}){}{}, made by {}",
            slow.us as f64 / 1e3,
            NAMES[slow.call as usize],
            slow.on.said(),
            match slow.path {
                // Where the pool the open was made on came from: the object
                // says which allocator, this says which kind of pool.
                Some(path) => format!(", from {}", path.said()),
                None => String::new(),
            },
            thread_said(slow.thread, slow.holder),
        ),
        None => "the longest none".to_owned(),
    };
    let paths = slow_paths(&window.slow_opens);
    let rows: Vec<String> = calls
        .iter()
        .enumerate()
        .filter(|(_, c)| c[0] > 0)
        .map(|(call, c)| {
            let slow = if c[2] > 0 { format!(", {} slow", c[2]) } else { String::new() };
            format!("{} {:.1} calls {:.2} ms{slow}", NAMES[call], per(c[0]), ms(c[1]))
        })
        .collect();
    format!(
        "the host calls on our lists and queues (LARP_CARD_TIMES), per frame over {frames:.0} frames, to frame {frame}: \
         {:.1} calls, {:.2} ms a frame, list.Reset counted as a call with its time in its open's; an open whose reset \
         was slow is that one slow call, not two; \
         {slow} slow of {total} calls at {} ms or more ({:.2} ms a frame), {longest}{paths}; {}",
        per(total),
        ms(micros),
        SLOW_US / 1000,
        ms(slow_micros),
        rows.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window built directly: its kind rows, the opens a slow reset was slow
    /// in too, and the slow call it holds (`None`: no call of it was timed).
    /// The slow opens by path are none unless a test sets them.
    fn held(calls: [[u64; 4]; KINDS], contained: [u64; 2], longest: Option<Slow>) -> Window {
        Window { calls, contained, slow_opens: [0; Where::PLACES], longest }
    }

    /// The slow call a window holds, as the figures a test compares.
    fn named(longest: Option<Slow>) -> Option<(u64, Call)> {
        longest.map(|slow| (slow.us, slow.call))
    }

    /// A call charged the way a timer charges one, without a clock.
    fn charged(call: Call, us: u64) {
        counted(call, On::Nobody, us, Nested::default(), None);
    }

    /// An open charged with the path it took: the pair `crate::allocators`
    /// hands the timer (`timed_open`'s cell, without a clock).
    fn charged_open(us: u64, path: Where) {
        counted(Call::Open, On::Nobody, us, Nested::default(), Some(path));
    }

    /// The thread these tests print: the one that made the call.
    fn this_thread() -> u32 {
        crate::host::thread_id()
    }

    /// Every call is in the total, every kind that was called has a row of its
    /// own at its calls and milliseconds a frame, and the slow ones are counted
    /// — so a window with no slow call still says how many calls there were
    /// ("0 slow of N"), which is a measurement, not a missing one. The reset an
    /// open contains is a call of the total too, and the line says where its
    /// time is.
    #[test]
    fn text_names_every_call_the_total_the_slow_ones_and_the_longest() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Open as usize] = [60, 30_000, 1, 12_000];
        calls[Call::Reset as usize] = [60, 9_000, 0, 0];
        calls[Call::Close as usize] = [2_100, 42_000, 0, 0];
        calls[Call::Execute as usize] = [60, 30_000, 0, 0];
        let longest = Slow {
            us: 12_000,
            call: Call::Open,
            on: On::Nobody,
            thread: this_thread(),
            holder: false,
            path: None,
        };
        let text = text(60.0, 4242, &held(calls, [0; 2], Some(longest)));

        assert!(text.contains("(LARP_CARD_TIMES)"), "the line says the switch it needs: {text}");
        assert!(text.contains("per frame over 60 frames, to frame 4242"), "{text}");
        // 2,280 calls (2,220 and the 60 resets an open contains) and 102 ms of
        // time over 60 frames: 38.0 a frame, 1.70 ms a frame.
        assert!(text.contains("38.0 calls, 1.70 ms a frame, list.Reset counted as a call"), "{text}");
        // One call of the 2,280 at the bar, its 12 ms 0.20 ms a frame.
        assert!(text.contains("1 slow of 2280 calls at 10 ms or more (0.20 ms a frame)"), "{text}");
        assert!(text.contains("the longest 12.0 ms (allocators::open)"), "{text}");
        assert!(text.contains(&format!(", made by thread {}", this_thread())), "the thread that made it: {text}");
        // Every kind that was called has its row, at its own figures a frame.
        assert!(text.contains("allocators::open 1.0 calls 0.50 ms, 1 slow"), "{text}");
        assert!(text.contains("list.Reset (inside an open) 1.0 calls 0.15 ms"), "{text}");
        assert!(text.contains("list.Close 35.0 calls 0.70 ms"), "{text}");
        assert!(text.contains("ExecuteCommandLists 1.0 calls 0.50 ms"), "{text}");
    }

    /// The stall this lane exists for, with the reset it contains: a driver
    /// that blocked one `Reset` was charged twice — 1,918.3 ms of a stall that
    /// was 960 ms, and "2 slow" for one blocked open. The reset is now counted
    /// in the totals like every other call, once: the open's row keeps what it
    /// spent, the slow call is the reset, and it is named with the allocator it
    /// was made onto.
    #[test]
    fn one_blocked_reset_is_one_slow_call_named_with_its_allocator() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Open as usize] = [1, 960_000, 1, 960_000];
        calls[Call::Reset as usize] = [1, 958_300, 1, 958_300];
        calls[Call::Close as usize] = [35, 700, 0, 0];
        let longest = Slow {
            us: 958_300,
            call: Call::Reset,
            on: On::Allocator { at: 0x7f2c_0040_1230, copy: true },
            thread: 740,
            holder: true,
            path: None,
        };
        let text = text(1.0, 26_408, &held(calls, [1, 958_300], Some(longest)));
        // 37 calls, every one of them: the open, the reset inside it and the
        // closes. The time is the open's and the closes' — the reset's is
        // inside its open's.
        assert!(text.contains("37.0 calls, 960.70 ms a frame"), "{text}");
        // One wait, one slow call.
        assert!(text.contains("1 slow of 37 calls at 10 ms or more (960.00 ms a frame)"), "{text}");
        assert!(!text.contains("2 slow of"), "one blocked reset is one slow call, not two: {text}");
        assert!(!text.contains("1918"), "and the stall is not charged twice: {text}");
        // The open's row still says what it spent, its reset inside it.
        assert!(text.contains("allocators::open 1.0 calls 960.00 ms, 1 slow"), "{text}");
        assert!(text.contains("list.Reset (inside an open) 1.0 calls 958.30 ms, 1 slow"), "{text}");
        // The slow call is the reset, named with the allocator it was made onto
        // and the thread that held the submission lock when it returned.
        assert!(
            text.contains(
                "the longest 958.3 ms (list.Reset (inside an open)), on the copy allocator 0x7f2c00401230"
            ),
            "{text}"
        );
        assert!(text.contains("made by thread 740, the submission lock's holder"), "{text}");
    }

    /// The run this lane exists for: one call of nearly a second among a
    /// second's cheap ones. It is named at its own kind's row and as the
    /// longest, and the total says how few of the calls were slow — the three
    /// figures the decision rule reads.
    #[test]
    fn text_names_the_slow_call_of_a_kind_and_the_bar_it_crossed() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Open as usize] = [1, 958_300, 1, 958_300];
        calls[Call::Close as usize] = [35, 700, 0, 0];
        let longest = Slow {
            us: 958_300,
            call: Call::Open,
            on: On::Nobody,
            thread: this_thread(),
            holder: false,
            path: None,
        };
        let text = text(1.0, 101_930, &held(calls, [0; 2], Some(longest)));

        assert!(text.contains("allocators::open 1.0 calls 958.30 ms, 1 slow"), "{text}");
        assert!(text.contains("1 slow of 36 calls at 10 ms or more"), "{text}");
        assert!(text.contains("the longest 958.3 ms (allocators::open)"), "{text}");
        assert!(!text.contains("ExecuteCommandLists"), "a call not made has no row: {text}");
        assert!(
            !text.contains("list.Reset (inside an open) 1.0 calls"),
            "nor does a reset not made: {text}"
        );
    }

    /// A close and an `ExecuteCommandLists` are named with what they were made
    /// on, as a reset is — the list's address, the queue and the number of
    /// lists — so the three kinds of blocking call can be told apart from the
    /// one line, and the object named is the one to look at next. Neither is
    /// named with a path: a path is a pool an open came from, and these are
    /// made on an object.
    #[test]
    fn a_close_and_an_execute_are_named_with_their_list_and_queue() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Close as usize] = [35, 2_951_000, 1, 2_951_000];
        let closing = Slow {
            us: 2_951_000,
            call: Call::Close,
            on: On::List { at: 0x7f2c_0040_9810 },
            thread: 812,
            holder: false,
            path: None,
        };
        let closed = text(1.0, 5218, &held(calls, [0; 2], Some(closing)));
        assert!(closed.contains("the longest 2951.0 ms (list.Close), on the list 0x7f2c00409810"), "{closed}");
        assert!(closed.contains("made by thread 812"), "{closed}");
        assert!(!closed.contains("the submission lock's holder"), "a worker held no submission lock: {closed}");

        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Execute as usize] = [20, 1_061_000, 1, 1_061_000];
        let submitting = Slow {
            us: 1_061_000,
            call: Call::Execute,
            on: On::Queue { queue: crate::queues::GRAPHICS, lists: 6 },
            thread: 740,
            holder: true,
            path: None,
        };
        let queued = text(1.0, 26_408, &held(calls, [0; 2], Some(submitting)));
        assert!(
            queued.contains("the longest 1061.0 ms (ExecuteCommandLists), on the graphics queue, 6 lists"),
            "{queued}"
        );
        assert!(queued.contains("made by thread 740, the submission lock's holder"), "{queued}");
    }

    /// A slow open says which pool it came from: the object names the
    /// allocator, the path names the kind of pool, and the two together are the
    /// finding — an open onto a pool whose lists had all landed was reset as
    /// far as this build can tell, where a landed open that took a driver
    /// allocation is the figure for one that was not.
    #[test]
    fn a_slow_open_is_named_with_the_path_it_took() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        charged_open(SLOW_US + 500, Where::Landed);
        let window = take_window();
        assert_eq!(
            window.slow_opens[Where::Landed.place()], 1,
            "the slow open is counted under the path it took"
        );
        let text = text(1.0, 75_392, &window);
        assert!(
            text.contains("the longest 10.5 ms (allocators::open), from an allocator whose lists had all landed"),
            "the slow open says which pool it came from: {text}"
        );
        assert!(
            text.contains("; of the slow opens: 1 from an allocator whose lists had all landed"),
            "and the window splits its slow opens by path: {text}"
        );
    }

    /// The window's slow opens are split by the path each took, in the order
    /// the policy tries them and only where there was one: a second in which
    /// two landed opens and one taken for the open were slow says so, which the
    /// single longest figure cannot. A window whose slow calls were none of
    /// them opens has no split, and a close is never counted under a path.
    #[test]
    fn the_slow_opens_are_split_by_the_paths_they_took() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        charged_open(SLOW_US + 100, Where::Landed);
        charged_open(SLOW_US + 200, Where::Landed);
        charged_open(SLOW_US + 900, Where::Grown);
        charged(Call::Close, SLOW_US + 50);
        let window = take_window();
        assert_eq!(window.slow_opens, [2, 1, 0, 0], "the slow opens by path, in `Where::place`'s order");
        let split = text(1.0, 75_392, &window);
        assert!(split.contains("4 slow of 4 calls at 10 ms or more"), "{split}");
        assert!(
            split.contains(
                "; of the slow opens: 2 from an allocator whose lists had all landed, 1 from an allocator taken \
                 for the open"
            ),
            "the paths in the order the policy tries them: {split}"
        );
        // The longest is still the longest, and names its own path.
        assert!(
            split.contains("the longest 10.9 ms (allocators::open), from an allocator taken for the open"),
            "{split}"
        );
        // None of them an open: no path to split by, and nothing invented.
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Close as usize] = [1, 2_951_000, 1, 2_951_000];
        let closing = Slow {
            us: 2_951_000,
            call: Call::Close,
            on: On::List { at: 0x10 },
            thread: this_thread(),
            holder: false,
            path: None,
        };
        let closing_text = text(1.0, 5218, &held(calls, [0; 2], Some(closing)));
        assert!(!closing_text.contains("of the slow opens"), "no slow open, no split: {closing_text}");
        assert!(!closing_text.contains(", from an allocator"), "a close has no path: {closing_text}");
    }

    /// A window in which nothing was called has no line: an empty figure is not
    /// a finding, and the frame line already carries enough.
    #[test]
    fn text_is_empty_when_no_call_was_made() {
        assert_eq!(text(60.0, 4242, &Window::default()), "");
        // A stale microsecond figure with no call behind it is not a window.
        let mut stale = [[0u64; 4]; KINDS];
        stale[Call::Open as usize] = [0, 5_000, 0, 0];
        assert_eq!(text(60.0, 4242, &held(stale, [0; 2], None)), "");
    }

    /// A window whose calls are all faster than the clock's step is still a
    /// window with a call in it: its kind is kept, where a bare microsecond
    /// figure with a sentinel kind printed "the longest 0.0 ms
    /// (allocators::open)" for a window that made no open at all.
    #[test]
    fn a_window_of_calls_under_a_microsecond_keeps_the_kind_it_timed() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        for _ in 0..3 {
            charged(Call::Close, 0);
        }
        let window = take_window();
        assert_eq!(
            named(window.longest),
            Some((0, Call::Close)),
            "a call of no whole microseconds keeps its kind"
        );
        assert_eq!(window.calls[Call::Close as usize][0], 3);
        let text = text(1.0, 7, &window);
        assert!(text.contains("3.0 calls, 0.00 ms a frame"), "{text}");
        assert!(text.contains("the longest 0.0 ms (list.Close)"), "{text}");
        assert!(!text.contains("(allocators::open)"), "a window with no open must not name one: {text}");
    }

    /// A take that raced nothing invents no kind: the window the next line
    /// holds has no longest, and the line says so instead of naming the first
    /// kind, where two independent swaps could leave a real figure under the
    /// wrong kind.
    #[test]
    fn a_window_taken_with_no_call_in_it_names_no_longest() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        charged(Call::Open, 250);
        assert_eq!(named(take_window().longest), Some((250, Call::Open)));
        assert_eq!(named(take_window().longest), None, "a taken window starts with no longest, not a sentinel kind");
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Close as usize] = [2, 400, 0, 0];
        let text = text(1.0, 9, &held(calls, [0; 2], None));
        assert!(text.contains("the longest none"), "{text}");
        assert!(!text.contains("(allocators::open)"), "a figure with no call behind it names no kind: {text}");
    }

    /// The window is taken whole: a call cannot land between the two halves of
    /// a take, so its count and its microseconds cannot be printed in
    /// different windows (and a window whose only content was such a half was
    /// an empty line after the counters had been drained).
    #[test]
    fn a_charge_cannot_land_inside_a_take() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let (while_held, taken) = std::thread::scope(|scope| {
            // A take in progress: the window's lock, as `take_window` holds it.
            let mut held = lock();
            let charge = scope.spawn(|| charged(Call::Close, 1_000));
            std::thread::yield_now();
            let while_held = held.calls[Call::Close as usize][0];
            let taken = std::mem::take(&mut *held);
            drop(held);
            charge.join().expect("the charge finished");
            (while_held, taken)
        });
        assert_eq!(while_held, 0, "the charge waits for the window a take holds");
        assert_eq!(taken.calls, [[0u64; 4]; KINDS], "the take did not see the charge");
        let next = take_window();
        assert_eq!(next.calls[Call::Close as usize][0], 1, "the charge landed in the next window, whole");
        assert_eq!(next.calls[Call::Close as usize][1], 1_000, "with its own microseconds");
    }

    /// The same invariant under load: every window a line prints is made of
    /// whole calls — its microseconds are its calls' — and no call is lost or
    /// counted twice across the windows.
    #[test]
    fn a_call_charged_while_a_window_is_taken_lands_whole_in_one_window() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        const THREADS: usize = 4;
        const EACH: usize = 5_000;
        const US: u64 = 1_000;
        let mut windows = Vec::new();
        std::thread::scope(|scope| {
            for _ in 0..THREADS {
                scope.spawn(|| {
                    for _ in 0..EACH {
                        charged(Call::Close, US);
                    }
                });
            }
            for _ in 0..2_000 {
                windows.push(take_window());
            }
        });
        // The producers have joined; what they charged after the last take is
        // the window the next line would print.
        windows.push(take_window());
        let calls: u64 = windows.iter().map(|w| w.calls[Call::Close as usize][0]).sum();
        let micros: u64 = windows.iter().map(|w| w.calls[Call::Close as usize][1]).sum();
        assert_eq!(calls, (THREADS * EACH) as u64, "no call is lost and none is counted twice");
        assert_eq!(micros, calls * US, "the microseconds of all the windows are their calls'");
        for window in &windows {
            let [n, us, slow, slow_us] = window.calls[Call::Close as usize];
            assert_eq!(us, n * US, "a window holds whole calls, {n} of them in {us} us");
            assert_eq!((slow, slow_us), (0, 0), "a 1 ms call is under the bar");
            if n > 0 {
                assert_eq!(named(window.longest), Some((US, Call::Close)), "the longest is a call the window holds");
            }
        }
    }

    /// The counter itself: every call adds its microseconds, and only a call at
    /// or over the bar raises the slow count (the bar is `>=`, not `>`), the
    /// longest of them all kept with its kind — set with the counts, in one
    /// window.
    #[test]
    fn every_call_is_counted_and_a_call_at_the_bar_is_slow() {
        let _clean = Clean::take();
        charged(Call::Close, 1_000);
        charged(Call::Close, SLOW_US - 1);
        charged(Call::Open, SLOW_US);
        charged(Call::Execute, 20_000);
        let window = take_window();
        let calls = &window.calls;

        assert_eq!(calls[Call::Close as usize][0], 2, "every call is counted");
        assert_eq!(calls[Call::Close as usize][1], 1_000 + SLOW_US - 1, "and its microseconds");
        assert_eq!(calls[Call::Close as usize][2], 0, "a call under the bar is not slow");
        assert_eq!(calls[Call::Open as usize][2], 1, "a call exactly at the bar is slow");
        assert_eq!(calls[Call::Open as usize][3], SLOW_US, "the slow calls' microseconds");
        assert_eq!(calls[Call::Execute as usize][2], 1, "and so is one over it");
        assert_eq!(named(window.longest), Some((20_000, Call::Execute)), "the longest call and the kind it was");
    }

    /// A reset charged inside its open is one wait: the open's row keeps what
    /// it spent, the reset's row its own, and the line's slow count holds it
    /// once — named as the reset, with the allocator it was made onto, because
    /// that is the call that went into the driver.
    #[test]
    fn a_reset_inside_an_open_is_one_wait_charged_once() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let nested = Cell::new(Nested::default());
        let allocator = On::Allocator { at: 0x7f2c_0040_1230, copy: false };
        let path = Cell::new(None);
        timed_open(Call::Open, On::Nobody, &nested, &path, || {
            timed_inner(Call::Reset, allocator, &nested, || {
                std::thread::sleep(std::time::Duration::from_millis(SLOW_US / 1000 + 5));
            });
            std::thread::sleep(std::time::Duration::from_millis(2));
        });
        let window = take_window();
        assert!(
            window.calls[Call::Open as usize][1] >= SLOW_US + 2_000,
            "the open holds its reset's time: {:?}",
            window.calls
        );
        assert_eq!(window.calls[Call::Reset as usize][2], 1, "the reset crossed the bar");
        assert_eq!(window.calls[Call::Open as usize][2], 1, "and so did the open around it");
        assert_eq!(window.contained[0], 1, "one wait: the open is not charged a second time for it");
        assert!(window.contained[1] >= SLOW_US, "with the reset's microseconds");
        let longest = window.longest.expect("the window holds a slow call");
        assert_eq!((longest.call, longest.on), (Call::Reset, allocator), "the reset speaks for the pair");
        let text = text(1.0, 101_930, &window);
        assert!(text.contains("1 slow of 2 calls at 10 ms or more"), "{text}");
    }

    /// An open whose own claim was the wait — its reset cheap — is the slow
    /// call itself: nothing to hand to the reset, and the line names the
    /// allocator the open did get.
    #[test]
    fn an_open_whose_reset_is_cheap_is_the_slow_call_itself() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let nested = Cell::new(Nested::default());
        let path = Cell::new(None);
        timed_open(Call::Open, On::Nobody, &nested, &path, || {
            timed_inner(Call::Reset, On::Allocator { at: 0x10, copy: false }, &nested, || {});
            std::thread::sleep(std::time::Duration::from_millis(SLOW_US / 1000 + 5));
        });
        let window = take_window();
        assert_eq!(window.contained, [0; 2], "a cheap reset is no wait taken off the open");
        let longest = window.longest.expect("the open crossed the bar");
        assert_eq!(longest.call, Call::Open, "the open's own claim is the slow call");
        assert_eq!(longest.on, On::Allocator { at: 0x10, copy: false }, "and it is named with its allocator");
    }

    /// The stall line's clause: with a call in flight past the bar it names the
    /// call, what it was made on and its thread, and it names the reset rather
    /// than the open that contains it; with no call in flight, or with the
    /// switch off, it says nothing at all.
    #[test]
    fn the_stall_line_names_the_slow_call_in_flight() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        assert_eq!(in_flight(), None, "no call is published with the switch off");

        set_on_for_test(Some(true));
        assert_eq!(in_flight(), None, "no call in flight, no clause");
        let (tx, began) = std::sync::mpsc::channel();
        let (back, wait) = std::sync::mpsc::channel();
        let allocator = On::Allocator { at: 0x7f2c_0040_1230, copy: true };
        let resetting = std::thread::spawn(move || {
            let nested = Cell::new(Nested::default());
            let path = Cell::new(None);
            timed_open(Call::Open, On::Nobody, &nested, &path, || {
                timed_inner(Call::Reset, allocator, &nested, || {
                    tx.send(()).expect("the reader waits for the call");
                    wait.recv().expect("the reader lets the call be made");
                })
            });
        });
        began.recv().expect("the reset began");
        std::thread::sleep(std::time::Duration::from_millis(SLOW_US / 1000 + 5));
        let said = in_flight().expect("a call in flight past the bar is named");
        assert!(said.contains("the slow host call in flight is list.Reset (inside an open)"), "{said}");
        assert!(said.contains("on the copy allocator 0x7f2c00401230"), "the object it is made on: {said}");
        assert!(said.contains("ms so far, made by thread "), "{said}");
        assert!(!said.contains("the submission lock's holder"), "no submission lock is held here: {said}");
        back.send(()).expect("the call is made");
        resetting.join().expect("the thread finished");
        assert_eq!(in_flight(), None, "a call made is no call in flight");
    }

    /// A counter that has wrapped is not a panic: the counts add, the
    /// microseconds saturate, and the line still prints — a run that somehow
    /// wraps a figure gets a line, not a crash in the middle of a frame.
    #[test]
    fn a_wrapped_counter_is_no_panic_and_still_a_line() {
        let _clean = Clean::take();
        charged(Call::Close, u64::MAX);
        charged(Call::Close, u64::MAX);
        charged(Call::Close, u64::MAX);
        let window = take_window();
        assert_eq!(window.calls[Call::Close as usize][0], 3, "the calls are counted");
        assert_eq!(window.calls[Call::Close as usize][1], u64::MAX, "the microseconds saturate, they do not wrap");
        assert_eq!(window.calls[Call::Close as usize][2], 3, "every one of them slow");
        let text = text(1.0, 7, &window);
        assert!(text.contains("3.0 calls"), "{text}");
        assert!(text.contains("3 slow of 3 calls"), "{text}");
    }

    /// A call is charged whether it succeeds or fails: the timing wraps the
    /// call, not its `Ok`.
    #[test]
    fn a_call_is_counted_whether_it_succeeds_or_fails() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let made: Result<(), u8> = timed(Call::Close, On::Nobody, || Ok(()));
        assert!(made.is_ok());
        let failed: Result<(), u8> = timed(Call::Close, On::Nobody, || Err(1));
        assert!(failed.is_err());
        let window = take_window();
        assert_eq!(
            window.calls[Call::Close as usize][0], 2,
            "the failed call is counted too: {:?}",
            window.calls
        );
    }

    /// The switch: off, the call is made and its value given, and nothing is
    /// counted (no clock read, no atomic touched, no word of the flight table
    /// written) so no line prints; on, the same call is counted and the line
    /// names it.
    #[test]
    fn nothing_is_counted_while_the_switch_is_off() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        assert!(!metered(), "the test override is off; a latch here would make the phase below a lie");
        assert_eq!(timed(Call::Open, On::Nobody, || 7), 7, "the call is still made, and its value given");
        assert_eq!(take_window().calls, [[0; 4]; KINDS], "no call lands with the switch off");
        assert_eq!(text(60.0, 4242, &Window::default()), "", "an empty window is no line");

        set_on_for_test(Some(true));
        assert!(metered(), "the test override is on");
        assert_eq!(timed(Call::Open, On::Nobody, || 7), 7);
        let window = take_window();
        assert_eq!(window.calls[Call::Open as usize][0], 1, "the same call is counted with the switch on");
        assert!(
            text(1.0, 7, &window).contains("allocators::open 1.0 calls"),
            "the line names it"
        );
    }

    /// The module's globals, clean for one test and clean again after it —
    /// panics included — so no test's figures depend on the order the harness
    /// ran them in. One test at a time on them.
    struct Clean(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

    impl Clean {
        fn take() -> Clean {
            static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            reset_for_test();
            Clean(one)
        }
    }

    impl Drop for Clean {
        fn drop(&mut self) {
            reset_for_test();
        }
    }
}
