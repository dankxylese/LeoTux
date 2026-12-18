//! Where the card's time goes: as zones in the profiler (builds that are
//! its client, `larp_tracy::ON`), and in any build with
//! `LARP_CARD_TIMES` set as sums by what ran, printed with the frame
//! line ([`report`]). Nothing otherwise.
//!
//! A host list recorded while a profiler is connected, or with the sums
//! on, takes a timestamp
//! of the card's clock at its start ([`START`]) and wherever the work
//! recorded into it becomes another kind ([`mark`]): draws into another set of targets, dispatches of
//! another program, work of the layer's own, the title's next render
//! phase ([`title_records`]). Each of these places ends the host's render
//! pass anyway, or follows a call that did. The list's close takes the last
//! one and copies them all into a buffer of the list's that stays mapped.
//!
//! Nothing waits for them. When the list's flight lands
//! ([`landed`], the thread that lands flights) the values are there, and
//! each stretch between two of them goes to the profiler as a zone on the
//! row of the host queue that ran the list, inside a zone for the title's
//! phase where one was named.
//!
//! What a zone's length is: the time between two timestamps on one queue.
//! The card runs both queues at once, so a zone holds whatever the other
//! queue's work took from it.
//! A list holds at most [`limit`] marks; what it records past them is in
//! the last zone.
//!
//! The layer's own lists, those no title list is recorded into, take
//! timestamps the same way ([`layer`]): each is one kind of work under a
//! name of its own, its first timestamp at its start, the last at its
//! close ([`layer_close`]). They are the sends ahead of a submission's
//! lists on the graphics queue (uploads into texture objects, the texture
//! events' uploads, readback objects' bytes,
//! card copies brought up to date, copies between card copies), and among
//! its lists on its queue the title's waits recorded again, the state
//! preludes, the copies back behind the lists, the compare of card copies,
//! and the present's copy. A send ahead may be folded into the submission's
//! ExecuteCommandLists ahead of its title lists ([`layer_folded`]): its run
//! is then counted with the submission's [`Sending`] and placed before its
//! first title list. Their marks are kept on the thread that
//! prepares the submission ([`LAYERS`]) and go with its flight
//! ([`layers_sent`]), whose landing lands them in the order the queues ran
//! them ([`layers_landed`]). The time between two lists' zones on a queue
//! is the card idle, or lists that take no timestamps: the copy queue's
//! (below), the relay's fetch of card copies' pieces, which is no flight's,
//! and every list of a submission that was waited for at once, which lands
//! nothing.
//!
//! Frame generation's lists are no flight's either: with the sums on they
//! keep their marks themselves ([`OwnerLanded`]), and their owner lands each
//! once its fence says the list has run, when it next looks: at the title's
//! next present, before the next list it records, where its pacer wakes,
//! and when frame generation goes off. That is later than the flights
//! around it land, so a list that ran right before a report is summed in
//! the next one, and its time is in the time between lists of the first as
//! well: at most the lists of one of the title's frames.
//!
//! The copy queue's lists take none. Its timestamps are a query heap of
//! their own kind, and under vkd3d-proton the copy queue is the card's
//! transfer-only queue family where it has one (`device.c`,
//! `VKD3D_QUEUE_FAMILY_TRANSFER`), while the runtime resets and reads a
//! timestamp heap with `vkCmdResetQueryPool` and
//! `vkCmdCopyQueryPoolResults` in the list's own command buffer
//! (`command.c`, `d3d12_command_list_EndQuery`, `_ResolveQueryData`),
//! commands Vulkan allows on graphics and compute queues only. With them
//! on the copy queue's lists the card stopped at the third frame on the
//! NVIDIA driver. What the copy queue costs the host queues is in the time
//! their submissions stand behind a wait for it ([`behind`]).
//!
//! The sums (`LARP_CARD_TIMES`, [`times`]): each stretch between two
//! timestamps is added to its mark's name when the list lands, by queue, and
//! the frame line is followed by the heaviest forty. Dispatches go under
//! their program, and with the sums on so do draws, under their pipeline's
//! programs (not their set of targets, the profiler's coarser zones): a
//! timestamp wherever the draws change pipeline. Under vkd3d-proton that
//! does not end its render pass: a timestamp whose index the list has not
//! used yet is written inside the open pass, its reset moved to the list's
//! start (`d3d12_command_list_EndQuery`). A stretch runs to the
//! next mark, so it holds what the title recorded after the work it is
//! named for (clears, copies, barriers) and the layer's own work there.
//! The layer's upscaler is the exception: a mark behind it
//! ([`AFTER_UPSCALER`]) ends its stretch where its work ends.
//! Marks a full list could not take are counted ([`FULL`]): their work is
//! in the stretch of the list's last mark. With the sums on, the time
//! between the end of one list and the start of the next on a queue goes
//! there too ([`BETWEEN`], [`between`]): what no timestamp accounts for.
//! It is told apart by how the next list came to the queue ([`sending`]):
//! between two lists of one submission, which the queue had together;
//! before a submission's first list, the part before the submission was
//! sent, where the queue had nothing to run, and the part after, where it
//! had the list and did not begin it, by the waits the queue was told to
//! make ahead of the submission ([`behind`]: for the copy queue's fence,
//! the other queue's, the relay's fetch), with how long the submission
//! had been sent when the list ahead of it ended: one sent long before
//! did not stand for work that was sent just ahead of it. What else stands where the queue
//! had the list: lists that take no timestamps, the host's own step from
//! one list to the next, and the read-back of the list before, which is
//! behind its last timestamp. That last is measured: one
//! close in [`PROBE_EVERY`] reads its timestamps back twice with a
//! timestamp between, and the report scales what the first took.

use crate::host::HostList;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_READBACK, D3D12_QUERY_HEAP_DESC,
    D3D12_QUERY_HEAP_TYPE_TIMESTAMP, D3D12_QUERY_TYPE_TIMESTAMP, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER,
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ID3D12GraphicsCommandList, ID3D12QueryHeap,
    ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::Interface;

/// The mark at the start of a list ([`own`]): what the title records before
/// its first draw or dispatch there (clears, copies, barriers).
pub(crate) const START: &str = "list start, before a draw or dispatch";

/// The mark behind the layer's answer to the title's upscaler dispatch
/// ([`own`]; `crate::dlss`, `crate::fsr`): what the title records from
/// there to its next draw or dispatch (copies, clears, barriers), which
/// the stretches of the upscaler and of the layer's work with it would
/// hold otherwise.
pub(crate) const AFTER_UPSCALER: &str = "the title's work behind its upscaler dispatch";

/// Whether the card's time is summed by what ran (`LARP_CARD_TIMES`
/// set and not 0), or a draw's pass is described once an interval
/// ([`pass_names`]), whose line is read from those same sums.
pub(crate) fn times() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("LARP_CARD_TIMES").is_ok_and(|value| !value.is_empty() && value != "0") || pass_names()
    })
}

/// Whether a draw's pass is described once an interval (`LARP_PASS_NAME`:
/// `1`, `on`, `true` or `yes`; read once). It turns the sums on too, and a
/// draw is marked by its pipeline rather than by its targets.
/// `LARP_PASS_COUNTS` turns it on too, its line being the pairs this one
/// names.
pub(crate) fn pass_names() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| larp_core::switch::on("LARP_PASS_NAME") || pass_counts())
}

/// Whether the indirect draws' argument records are read back behind the
/// pass-name line (`LARP_PASS_COUNTS`: the switch words, read once). Default
/// off. It turns `LARP_PASS_NAME` on, whose program pairs its line names.
pub(crate) fn pass_counts() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| larp_core::switch::on("LARP_PASS_COUNTS"))
}

/// Whether lists take timestamps at all in this run.
#[inline(always)]
fn on() -> bool {
    larp_tracy::ON || times()
}

/// Whether a draw is marked by its pipeline and not by its targets.
#[inline(always)]
pub(crate) fn draws_by_pipeline() -> bool {
    times()
}

/// Marks a list keeps: one timestamp each and one at the close. By
/// pipeline a list marks far more often than for the profiler's zones.
fn limit() -> usize {
    if times() { 4095 } else { 255 }
}

/// Marks not taken since the last report because their list was full.
static FULL: AtomicU64 = AtomicU64::new(0);

/// Frames presented since the last report: what the sums are divided by.
/// (The frame line's own count is of its last second only, and the line
/// and the report come every five.)
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// At each frame presented.
#[inline(always)]
pub(crate) fn frame() {
    if times() {
        FRAMES.fetch_add(1, Ordering::Relaxed);
    }
}

thread_local! {
    /// What the title is recording on this thread ([`title_records`]).
    static SCOPE: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Says what the title records on this thread from here on (`None`:
/// nothing named), and what was said before: the name of a zone around
/// the work recorded meanwhile. For a hook around a stretch of the
/// title's recording, which puts back what it got.
pub fn title_records(what: Option<&'static str>) -> Option<&'static str> {
    SCOPE.replace(what)
}

/// The timestamps of a list and where they are read.
struct Stamps {
    heap: ID3D12QueryHeap,
    /// Room for the heap's timestamps twice: a close reads them back into
    /// the first half, and a close that measures the read-back
    /// ([`PROBE_EVERY`]) into the second half first.
    back: ID3D12Resource,
    /// `back`, mapped for as long as it lives.
    at: *const u64,
    /// The heap's timestamps: the bytes of half of `back`, over 8.
    count: u32,
}

/// A place in a list where its work became another kind.
struct Mark {
    scope: Option<&'static str>,
    name: Cow<'static, str>,
}

/// A list's marks: where they are on the card, and the bookkeeping of them
/// and of the draws they hold (`LARP_PASS_NAME`, whose rule lives in
/// [`larp_core::passname::Ledger`]).
struct Marks {
    stamps: Option<Stamps>,
    /// Mark `i` is at timestamp `i`, and its key is the ledger's.
    ledger: larp_core::passname::Ledger<Mark>,
    /// Whether this recording takes timestamps: a profiler was connected
    /// at its first mark.
    on: bool,
    /// Timestamps the close copied out (0: none): one for each mark and
    /// the close's.
    closed: usize,
    /// The close measured its read-back ([`PROBE_EVERY`]): one more
    /// timestamp is behind those, taken after a read-back.
    probed: bool,
}

impl Default for Marks {
    fn default() -> Self {
        Marks {
            stamps: None,
            ledger: larp_core::passname::Ledger::new(limit() as u32),
            on: false,
            closed: 0,
            probed: false,
        }
    }
}

// SAFETY: the pointer is into a mapped buffer the struct owns.
unsafe impl Send for Marks {}

/// A host list's marks.
#[derive(Default)]
pub(crate) struct OnList {
    marks: Mutex<Marks>,
}

impl OnList {
    fn marks(&self) -> std::sync::MutexGuard<'_, Marks> {
        self.marks.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// For a list taken into use again.
    pub(crate) fn reset(&self) {
        if !on() {
            return;
        }
        let mut m = self.marks();
        m.ledger.reset();
        (m.on, m.closed, m.probed) = (false, 0, false);
    }
}

/// Discards any recorded marks on a list that is skipped without submission,
/// so `landed` does not read stale or unpopulated GPU timestamps for it.
pub(crate) fn discard(list: &HostList) {
    list.zones.reset();
}

/// A heap of `count` timestamps for a list and its read-back buffer: one
/// for each mark the list may take, the close's, and the one a close that
/// measures its read-back takes.
fn stamps(count: u32) -> Option<Stamps> {
    let device = &crate::host::host()?.device;
    let mut heap: Option<ID3D12QueryHeap> = None;
    let mut back: Option<ID3D12Resource> = None;
    let readback = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: u64::from(count) * 8 * 2,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut at = std::ptr::null_mut();
    // SAFETY: plain object creation; a read-back buffer may stay mapped.
    unsafe {
        device
            .CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 },
                &mut heap,
            )
            .ok()?;
        device
            .CreateCommittedResource(&readback, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back)
            .ok()?;
        back.as_ref()?.Map(0, None, Some(&mut at)).ok()?;
    }
    crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &readback, back.as_ref()?);
    Some(Stamps { heap: heap?, back: back?, at: at.cast(), count })
}

/// What `LARP_PASS_NAME` adds to a mark: the pipeline's formats and the
/// counts of the draw being recorded.
#[derive(Default, Clone, Copy)]
struct Extra {
    formats: Option<&'static str>,
    drawn: Option<larp_core::passname::Drawn>,
}

thread_local! {
    /// The draw being recorded on this thread and what it asks for, for the
    /// mark it is recorded under (`LARP_PASS_NAME`).
    static DRAWN: Cell<Option<larp_core::passname::Drawn>> = const { Cell::new(None) };
}

/// Before a draw's pipeline is bound: what the draw asks for, taken by the
/// mark it is recorded under ([`mark_draw`]). False when the switch is off (the
/// one atomic load a draw pays), so the caller need not clear it with
/// [`drawn_end`].
#[inline(always)]
pub(crate) fn drawn(topology: u32, shape: larp_core::passname::Shape) -> bool {
    if !pass_names() {
        return false;
    }
    DRAWN.with(|d| d.set(Some(larp_core::passname::Drawn { topology, shape })));
    true
}

/// After the draw: what no mark took is dropped, so a draw that was dropped
/// is not counted with the next one.
#[inline(always)]
pub(crate) fn drawn_end() {
    DRAWN.with(|d| d.set(None));
}

/// Before work of kind `what` (not 0) is recorded into `list`: a mark
/// named by `name` if the last one was for another kind or under another
/// phase of the title's.
#[inline(always)]
pub(crate) fn mark(list: &HostList, what: u64, name: impl FnOnce() -> Cow<'static, str>) {
    mark_of(list, what, Extra::default(), name);
}

/// [`mark`] for a draw of `p` (with the sums on, a draw is marked by its
/// pipeline and not by its targets): with `LARP_PASS_NAME` the pipeline's
/// formats and the counts the draw recorded ([`drawn`]) go with the mark — or
/// with the mark already open, when it is the same pipeline again.
///
/// The counts are there only when the switch was on ([`drawn`] puts them
/// there), so the switch is not read a second time here: a draw pays one
/// atomic load, not two.
#[inline(always)]
pub(crate) fn mark_draw(list: &HostList, p: &crate::pipeline::host::HostPipeline) {
    let extra = match DRAWN.with(|d| d.replace(None)) {
        Some(drawn) => Extra {
            // (A guard, not a state a run can show: every graphics pipeline
            // records its formats when the switch is on, and a pipeline
            // without them — compute's — never records counts.)
            formats: Some(p.pass.unwrap_or(larp_core::passname::NOT_RECORDED)),
            drawn: Some(drawn),
        },
        None => Extra::default(),
    };
    mark_of(list, p.pso.as_raw() as u64, extra, || pipeline(p));
}

/// [`mark`], with what `LARP_PASS_NAME` adds to it: the ledger decides whether
/// this work takes a mark of its own, joins the mark already open, or is
/// counted as not taken.
#[inline(always)]
fn mark_of(list: &HostList, what: u64, extra: Extra, name: impl FnOnce() -> Cow<'static, str>) {
    if !on() {
        return;
    }
    let scope = SCOPE.get();
    let key = (what ^ scope.map_or(0, |s| (s.as_ptr() as u64).rotate_left(32))) | 1;
    open_mark(&list.list, &list.zones, key, scope, name, extra);
}

/// [`mark`] for work of the layer's own, by its name.
#[inline(always)]
pub(crate) fn own(list: &HostList, name: &'static str) {
    mark(list, name.as_ptr() as u64, || Cow::Borrowed(name));
}

/// A mark of `zones`, the marks of `list`, open: the ledger's answer for work
/// of `key`, and the timestamp under it when a mark is taken.
///
/// The ledger writes the key a list's marks end on — when a mark is opened,
/// and to 0 for work it takes none for — so a key can never outlive its mark
/// and put one pipeline's counts in another's line (`passname::Ledger`).
fn open_mark(
    list: &ID3D12GraphicsCommandList,
    zones: &OnList,
    key: u64,
    scope: Option<&'static str>,
    name: impl FnOnce() -> Cow<'static, str>,
    extra: Extra,
) {
    let mut m = zones.marks();
    if m.ledger.taken() == 0 && !m.on {
        m.on = times() || larp_tracy::connected();
        if m.on && m.stamps.is_none() {
            m.stamps = stamps(limit() as u32 + 2);
            m.on = m.stamps.is_some();
        }
    }
    // (No timestamps: no mark, and the ledger holds no key for this work.)
    if !m.on {
        return;
    }
    match m.ledger.arrive(key, extra.formats, extra.drawn) {
        larp_core::passname::Place::Take => {
            let at = m.ledger.taken();
            if let Some(stamps) = &m.stamps {
                // SAFETY: an open list and its own heap.
                unsafe { list.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, at) };
            }
            m.ledger.open(key, Mark { scope, name: name() }, extra.formats, extra.drawn);
        }
        larp_core::passname::Place::Full => {
            FULL.fetch_add(1, Ordering::Relaxed);
        }
        larp_core::passname::Place::Again | larp_core::passname::Place::Nothing => {}
    }
}

/// At the close of `list`, behind everything recorded into it: the last
/// timestamp, and all of them into the list's buffer.
pub(crate) fn close(list: &HostList) {
    if !on() {
        return;
    }
    close_on(&list.list, &list.zones);
}

/// [`close`] of `list`, whose marks are `zones`.
fn close_on(list: &ID3D12GraphicsCommandList, zones: &OnList) {
    let mut m = zones.marks();
    let count = m.ledger.taken();
    if !m.on || count == 0 {
        return;
    }
    let Some(stamps) = &m.stamps else {
        return;
    };
    // One close in so many measures what the read-back takes: the same
    // read-back first, into the buffer's second half, and a timestamp
    // behind it. The read-back that counts then takes that timestamp too.
    let probed = times() && PROBES.fetch_add(1, Ordering::Relaxed) % PROBE_EVERY == 0;
    // SAFETY: an open list, its own heap and read-back buffer.
    unsafe {
        list.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, count);
        if probed {
            let half = u64::from(stamps.count) * 8;
            list.ResolveQueryData(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, count + 1, &stamps.back, half);
            list.EndQuery(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, count + 1);
        }
        list.ResolveQueryData(&stamps.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, count + 1 + u32::from(probed), &stamps.back, 0);
    }
    (m.closed, m.probed) = (count as usize + 1, probed);
}

/// A list's read-back of its timestamps is on the card behind its last
/// timestamp, in the time before the next list ([`between`]). One close in
/// this many measures it, on lists as they come.
const PROBE_EVERY: u64 = 8;

/// The closes since the start, for [`PROBE_EVERY`].
static PROBES: AtomicU64 = AtomicU64::new(0);

/// What the measured read-backs took since the last report, per host queue.
static READ_BACKS: [Mutex<Sum>; 2] = [const { Mutex::new(Sum { stretches: 0, ticks: 0, longest: 0 }) }; 2];

/// A list of the layer's own ([`layer`]), one recording of it: its one
/// mark, the host queue that runs it, and where among its submission's
/// lists it runs.
pub(crate) struct Layer {
    /// The list, for [`layer_close`] to find it by.
    list: usize,
    zones: OnList,
    queue: usize,
    /// Sent to the graphics queue at once, ahead of its submission's
    /// lists; else among them, on the submission's queue.
    ahead: bool,
    /// Folded into the submission's ExecuteCommandLists before its title
    /// lists ([`layer_folded`]); ahead of its lists like `ahead`, but sent as
    /// the submission's own, its run counted with the submission's
    /// [`Sending`].
    folded: bool,
    /// Among them: before the submission's title list of this place in
    /// the order they run (their number: behind all of them). Set by
    /// [`layers_before`].
    at: Option<usize>,
    /// Sent ahead: how it was sent, a submission of its own. Among the
    /// submission's lists, it is sent as they are.
    sent: Sending,
}

thread_local! {
    /// The layer's own lists recorded on this thread for the submission
    /// it prepares, in the order they were closed ([`layers_sent`] takes
    /// them).
    static LAYERS: RefCell<Vec<Layer>> = const { RefCell::new(Vec::new()) };
}

/// Layers whose runs were read, or will not be: their timestamps are
/// used again by the next [`layer`].
static SPARE: Mutex<Vec<Layer>> = Mutex::new(Vec::new());

/// At the start of `list`, a list of the layer's own, open and recorded
/// while a submission is prepared on this thread (or, the present's copy,
/// right before it): its first timestamp, under `name`. `ahead`: the list
/// goes to the graphics queue at once, ahead of the submission's lists;
/// else it runs among them. [`layer_close`] takes its last.
pub(crate) fn layer(list: &ID3D12GraphicsCommandList, ahead: bool, name: &'static str) {
    if !on() || !(times() || larp_tracy::connected()) {
        return;
    }
    let spare = SPARE.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let mut layer = match spare {
        Some(layer) => layer,
        None => {
            // One mark, the close's, and a measured read-back's.
            let Some(stamps) = stamps(3) else {
                return;
            };
            let zones = OnList::default();
            zones.marks().stamps = Some(stamps);
            Layer { list: 0, zones, queue: 0, ahead: false, folded: false, at: None, sent: Sending::default() }
        }
    };
    layer.zones.reset();
    (layer.list, layer.queue, layer.ahead, layer.folded, layer.at) =
        (list.as_raw() as usize, crate::queues::GRAPHICS, ahead, false, None);
    layer.sent = Sending::default();
    open_mark(list, &layer.zones, key(name), None, || Cow::Borrowed(name), Extra::default());
    LAYERS.with(|l| l.borrow_mut().push(layer));
}

/// Before `list`, a list of the layer's own that [`layer`] began, is
/// closed: [`close`] for it.
pub(crate) fn layer_close(list: &ID3D12GraphicsCommandList) {
    if !on() {
        return;
    }
    let at = list.as_raw() as usize;
    LAYERS.with(|layers| {
        if let Some(layer) = layers.borrow_mut().iter_mut().rev().find(|x| x.list == at && x.zones.marks().closed == 0) {
            close_on(list, &layer.zones);
            // (A send ahead goes to its queue right after its close.)
            if layer.ahead
                && times()
                && let Some(host) = crate::host::host()
            {
                layer.sent = Sending::now(host, crate::queues::GRAPHICS);
            }
        }
    });
}

/// [`layer`] for a list of the layer's own folded into its submission's
/// ExecuteCommandLists before its title lists (`crate::host`'s fold of the
/// sends ahead): it runs among the submission's lists, its run counted with
/// the submission's [`Sending`] ([`layers_landed`]), at the place before the
/// submission's first title list.
pub(crate) fn layer_folded(list: &ID3D12GraphicsCommandList, name: &'static str) {
    layer(list, false, name);
    if !on() {
        return;
    }
    let at = list.as_raw() as usize;
    LAYERS.with(|layers| {
        if let Some(layer) = layers.borrow_mut().iter_mut().rev().find(|x| x.list == at && x.zones.marks().closed == 0) {
            (layer.at, layer.folded) = (Some(0), true);
        }
    });
}

/// What a mark of the layer's own work under `name` is told from the one
/// before it by (the ledger's key).
fn key(name: &'static str) -> u64 {
    name.as_ptr() as u64 | 1
}

/// Marks a list its owner lands keeps ([`OwnerLanded`]): frame generation's
/// take two.
const OWNER_LANDED_MARKS: usize = 2;

/// The marks of a list of the layer's own that is no flight's (frame
/// generation's, `crate::dlssfg`): its owner sends it to the graphics
/// queue itself, and lands it once it knows the list has run. With the
/// sums on only; nothing otherwise.
#[derive(Default)]
pub(crate) struct OwnerLanded {
    zones: OnList,
    /// How the list was sent, a submission of its own.
    sent: Sending,
}

impl OwnerLanded {
    /// At the start of `list`, open: its first timestamp, under `name`.
    /// The marks of a run before it that did not land ([`Self::landed`])
    /// are dropped.
    pub(crate) fn begin(&mut self, list: &ID3D12GraphicsCommandList, name: &'static str) {
        if !times() {
            return;
        }
        self.zones.reset();
        {
            let mut m = self.zones.marks();
            if m.stamps.is_none() {
                // Its marks, the close's, and a measured read-back's.
                m.stamps = stamps(OWNER_LANDED_MARKS as u32 + 2);
            }
            if m.stamps.is_none() {
                return;
            }
        }
        open_mark(list, &self.zones, key(name), None, || Cow::Borrowed(name), Extra::default());
    }

    /// Before work of another kind is recorded into `list`: a mark under
    /// `name`, if the last one was under another. Nothing if [`Self::begin`]
    /// took no timestamp; a mark past [`OWNER_LANDED_MARKS`] is not taken
    /// but counted ([`FULL`]).
    pub(crate) fn mark(&self, list: &ID3D12GraphicsCommandList, name: &'static str) {
        if !times() {
            return;
        }
        let key = key(name);
        // (Its own cap, two marks: the ledger's limit is the sums' own.)
        let (last, taken) = {
            let m = self.zones.marks();
            (m.ledger.key(), m.ledger.taken())
        };
        if last == key {
            return;
        }
        if taken == 0 {
            return;
        }
        if taken as usize == OWNER_LANDED_MARKS {
            FULL.fetch_add(1, Ordering::Relaxed);
            return;
        }
        open_mark(list, &self.zones, key, None, || Cow::Borrowed(name), Extra::default());
    }

    /// Before `list` is closed and sent to the graphics queue, behind
    /// everything recorded into it: [`close`] for it, and how it is sent.
    pub(crate) fn close(&mut self, host: &crate::host::Host, list: &ID3D12GraphicsCommandList) {
        if !times() {
            return;
        }
        close_on(list, &self.zones);
        if self.zones.marks().closed != 0 {
            self.sent = Sending::now(host, crate::queues::GRAPHICS);
        }
    }

    /// The list was closed and not sent after all: nothing of it lands.
    pub(crate) fn not_sent(&mut self) {
        if times() {
            self.zones.reset();
        }
    }

    /// The card has run the list, which the caller knows by the fence it
    /// signalled behind it: [`landed`] for it, once for each run. Lists of
    /// one owner land in the order they ran.
    pub(crate) fn landed(&mut self) {
        if !times() {
            return;
        }
        landed_on(crate::queues::GRAPHICS, &self.zones, self.sent);
        self.zones.reset();
    }
}

/// A wait a host queue was told to make before it runs what is sent to it
/// from then on ([`behind`]): for the copy queue's fence.
pub(crate) const WAIT_COPY: u8 = 1;
/// For the other host queue's fence.
pub(crate) const WAIT_OTHER: u8 = 2;
/// The compute queue's, for the relay's fetch of card copies.
pub(crate) const WAIT_FETCH: u8 = 4;

/// The waits (`WAIT_`) and their copy-class attribution for each host queue
/// since a submission's first lists were last sent to it. Low eight bits are
/// wait flags; high eight bits are the classes of copies behind `WAIT_COPY`.
/// One atomic word makes recording, taking and clearing one indivisible
/// snapshot: a concurrent producer belongs wholly to the old or new snapshot.
static WAITS: [AtomicU16; 2] = [const { AtomicU16::new(0) }; 2];

/// How many sets of copy-class bits the report tells apart.
const COPY_WAIT_SETS: usize = crate::host::COPY_WAIT_SETS;
const _: () = assert!(COPY_WAIT_SETS <= (u8::MAX as usize) + 1);

trait QueueWaitWord {
    fn record(&self, bits: u16);
    fn take(&self) -> u16;
    fn clear(&self);
}

impl QueueWaitWord for AtomicU16 {
    fn record(&self, bits: u16) {
        self.fetch_or(bits, Ordering::Relaxed);
    }

    fn take(&self) -> u16 {
        self.swap(0, Ordering::Relaxed)
    }

    fn clear(&self) {
        self.store(0, Ordering::Relaxed);
    }
}

fn record_copy_wait(waits: &impl QueueWaitWord, classes: u8) {
    let bits = u16::from(WAIT_COPY) | (u16::from(classes) << 8);
    waits.record(bits);
}

fn record_queue_wait(waits: &impl QueueWaitWord, what: u8) {
    waits.record(u16::from(what));
}

fn take_queue_waits(waits: &impl QueueWaitWord) -> (u8, u8) {
    let snapshot = waits.take();
    (snapshot as u8, (snapshot >> 8) as u8)
}

fn clear_queue_waits(waits: &impl QueueWaitWord) {
    waits.clear();
}

/// Host queue `queue` was told to wait for the copy queue's fence, at a
/// value whose copies not yet run carried `classes`
/// (`crate::host::copy_wait_classes` bits). With the sums on only.
pub(crate) fn behind_copies(queue: usize, classes: u8) {
    if times() {
        record_copy_wait(&WAITS[queue], classes);
    }
}

/// Host queue `queue` was told to make the wait `what` (a `WAIT_`): the
/// next submission sent to it stands behind it. With the sums on only.
pub(crate) fn behind(queue: usize, what: u8) {
    if times() {
        record_queue_wait(&WAITS[queue], what);
    }
}

/// What a submission stood behind, for the report: the waits `behind`
/// (`WAIT_` bits) put on its queue ahead of it.
fn behind_name(behind: u8) -> &'static str {
    match behind {
        0 => "no wait put on the queue",
        WAIT_COPY => "behind a wait for the copy queue",
        WAIT_OTHER => "behind a wait for the other queue",
        WAIT_FETCH => "behind a wait for the relay's fetch",
        _ => "behind waits of several kinds",
    }
}

/// How lists came to their queue: the submission they were sent as, by a
/// number of its own (0: none taken); what the queue's clock read before
/// the call that sent its first lists (0: not read); and the waits put on
/// the queue ahead of them (`WAIT_` bits).
#[derive(Clone, Copy, Default)]
pub(crate) struct Sending {
    submission: u64,
    clock: u64,
    behind: u8,
    /// Of a wait for the copy queue among `behind`: what its copies not
    /// yet run carried (`crate::host::copy_wait_classes` bits).
    copies: u8,
}

impl Sending {
    /// A submission about to go to host queue `queue`.
    fn now(host: &crate::host::Host, queue: usize) -> Self {
        static SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
        let (behind, copies) = take_queue_waits(&WAITS[queue]);
        Sending {
            submission: SUBMISSIONS.fetch_add(1, Ordering::Relaxed) + 1,
            clock: host.queue_clock(queue).map_or(0, |(now, _)| now),
            behind,
            copies,
        }
    }
}

thread_local! {
    /// How the submission this thread prepares was sent, from its first
    /// lists' send on.
    static SENT: Cell<Sending> = const { Cell::new(Sending { submission: 0, clock: 0, behind: 0, copies: 0 }) };
}

/// Before lists of the submission this thread prepares go to host queue
/// `queue`: noted at the first of them, for the time between lists
/// ([`between`]). With the sums on only.
pub(crate) fn sending(host: &crate::host::Host, queue: usize) {
    if !times() {
        return;
    }
    if SENT.get().submission == 0 {
        SENT.set(Sending::now(host, queue));
    } else {
        // A wait put between a submission's sends holds lists inside it,
        // not the next submission.
        clear_queue_waits(&WAITS[queue]);
    }
}

/// What [`sending`] noted for the submission this thread prepared, for its
/// flight, which lands its lists with it ([`landed`]).
pub(crate) fn sent_at() -> Sending {
    SENT.take()
}

/// In a submission's preparing on host queue `queue`, once the lists of
/// the layer's own that run before its title list of place `run` (in the
/// order they run) are recorded: those not placed yet are placed there.
pub(crate) fn layers_before(run: usize, queue: usize) {
    if !on() {
        return;
    }
    LAYERS.with(|layers| {
        for layer in layers.borrow_mut().iter_mut().filter(|x| !x.ahead && x.at.is_none()) {
            (layer.at, layer.queue) = (Some(run), queue);
        }
    });
}

/// At the end of a submission's preparing on host queue `queue`, with
/// `runs` title lists: the lists of the layer's own it recorded, those not
/// placed yet behind every title list, in the order the queues run them
/// (the sends ahead first). For its flight, which lands them
/// ([`layers_landed`]).
pub(crate) fn layers_sent(runs: usize, queue: usize) -> Vec<Layer> {
    if !on() {
        return Vec::new();
    }
    layers_before(runs, queue);
    let mut layers = LAYERS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    // Sent ahead on their own first, then the folded ones (before every
    // title list, as the submission's own call runs them), then the rest.
    let rank = |l: &Layer| if l.ahead { 0 } else if l.folded { 1 } else { 2 };
    layers.sort_by_key(|l| (l.at.unwrap_or(0), rank(l)));
    layers
}

/// At the end of a submission waited for at once, once it has run: the
/// lists of the layer's own it recorded are not read, as its title lists
/// are not.
pub(crate) fn layers_unread() {
    if !on() {
        return;
    }
    SENT.take();
    let layers = LAYERS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    SPARE.lock().unwrap_or_else(|e| e.into_inner()).extend(layers);
}

/// As a flight lands, before its title list of place `run` in the order
/// they ran (`usize::MAX`: behind the last): its lists of the layer's own
/// that ran before it ([`layers_sent`]), each as [`landed`] lands a list.
/// `sent`: the flight's [`sent_at`].
pub(crate) fn layers_landed(layers: &mut Vec<Layer>, run: usize, sent: Sending) {
    if layers.is_empty() {
        return;
    }
    let n = layers.iter().take_while(|l| l.at.unwrap_or(0) <= run).count();
    let done: Vec<Layer> = layers.drain(..n).collect();
    for layer in &done {
        landed_on(layer.queue, &layer.zones, if layer.ahead { layer.sent } else { sent });
    }
    SPARE.lock().unwrap_or_else(|e| e.into_inner()).extend(done);
}

/// A host queue's row in the profiler, and when the profiler was last told
/// what the queue's clock reads.
struct Row {
    row: larp_tracy::CardRow,
    synced: Mutex<std::time::Instant>,
}

/// Host queue `queue`'s row, made at its first use; the profiler is told
/// the clock's reading again every second.
fn row(queue: usize) -> Option<&'static larp_tracy::CardRow> {
    static ROWS: [OnceLock<Option<Row>>; 2] = [const { OnceLock::new() }; 2];
    let host = crate::host::host()?;
    let row = ROWS[queue]
        .get_or_init(|| {
            let made = host.queue_clock(queue).and_then(|(now, hz)| {
                let name = ["card: graphics queue", "card: compute queue"][queue];
                larp_tracy::CardRow::new(name, now as i64, (1e9 / hz.max(1) as f64) as f32)
            });
            if made.is_none() {
                tracing::warn!(queue, "card time zones: none for this queue; its clock could not be read against ours");
            }
            made.map(|row| Row { row, synced: Mutex::new(std::time::Instant::now()) })
        })
        .as_ref()?;
    let mut synced = row.synced.lock().unwrap_or_else(|e| e.into_inner());
    if synced.elapsed().as_secs() >= 1
        && let Some((now, _)) = host.queue_clock(queue)
    {
        row.row.sync(now as i64);
        *synced = std::time::Instant::now();
    }
    Some(&row.row)
}

/// After the card ran `list` on host queue `queue`, lists in the order it
/// ran them: the list's zones, to the profiler. `sent`: how the list's
/// submission was sent ([`sent_at`]).
pub(crate) fn landed(queue: usize, list: &HostList, sent: Sending) {
    if !on() {
        return;
    }
    landed_on(queue, &list.zones, sent);
}

/// [`landed`] for a list whose marks are `zones`.
fn landed_on(queue: usize, zones: &OnList, sent: Sending) {
    let m = zones.marks();
    let Some(stamps) = m.stamps.as_ref().filter(|_| m.closed == m.ledger.marks().len() + 1) else {
        return;
    };
    // SAFETY: the mapped buffer the list's run copied `closed` timestamps
    // into; the run is over.
    let t = unsafe { std::slice::from_raw_parts(stamps.at, m.closed + usize::from(m.probed)) };
    if times() {
        sum(queue, m.ledger.marks(), m.ledger.tallies(), t);
        // The list's end: its close, or behind the read-back a close that
        // measured it took first, so that the time to the next list holds
        // one read-back as any list's does.
        let mut end = t[m.closed - 1];
        if m.probed {
            READ_BACKS[queue].lock().unwrap_or_else(|e| e.into_inner()).add(t[m.closed].saturating_sub(end));
            end = end.max(t[m.closed]);
        }
        SPANS[queue].lock().unwrap_or_else(|e| e.into_inner()).spans.push(Span {
            start: t[0],
            end,
            sent,
            last: m.ledger.marks()[m.ledger.marks().len() - 1].name.clone(),
        });
    }
    if !larp_tracy::ON || !larp_tracy::connected() {
        return;
    }
    let Some(row) = row(queue) else {
        return;
    };
    let same = |a: Option<&str>, b: Option<&str>| a.map(str::as_ptr) == b.map(str::as_ptr);
    let mut i = 0;
    let marks = m.ledger.marks();
    while i < marks.len() {
        let scope = marks[i].scope;
        let end = (i + 1..marks.len()).find(|&j| !same(marks[j].scope, scope)).unwrap_or(marks.len());
        if let Some(scope) = scope {
            row.begin(scope, t[i] as i64);
        }
        for k in i..end {
            row.begin(&marks[k].name, t[k] as i64);
            row.end(t[k + 1] as i64);
        }
        if scope.is_some() {
            row.end(t[end] as i64);
        }
        i = end;
    }
}

/// What the card's time by what ran holds of one kind of work on one queue
/// since the last report: its stretches, their ticks, the longest one's.
#[derive(Default, Clone, Copy)]
struct Sum {
    stretches: u64,
    ticks: u64,
    longest: u64,
}

/// [`Sum`]s by mark name, per host queue.
static SUMS: [Mutex<Option<std::collections::HashMap<String, Sum>>>; 2] = [const { Mutex::new(None) }; 2];

/// The card's time and the draws of each program pair since the last report
/// (`LARP_PASS_NAME`), per host queue, by the pair's two strings — a name and
/// a pipeline's formats, both made once and kept for the run ([`pipeline`],
/// [`pipeline_pass`]), so the pair is their two addresses.
static PAIRS: [Mutex<Option<std::collections::HashMap<(usize, usize), Found>>>; 2] = [const { Mutex::new(None) }; 2];

/// What one program pair came to since the last report.
struct Found {
    name: &'static str,
    formats: &'static str,
    /// The card's time in its draws.
    ticks: u64,
    pass: larp_core::passname::Pass,
}

/// One indirect draw execution's argument records, as the layer knows them
/// when it records the execution (`LARP_PASS_COUNTS`): the program pair, the
/// record kind, stride and max the title gave, and the host copies of the
/// arguments (and of the count buffer, where the title gave one) with their
/// offsets.
struct IndirectUse {
    pair: &'static str,
    kind: u32,
    stride: u32,
    max: u32,
    args: std::sync::Arc<crate::shadow::Shadow>,
    at: u64,
    count: Option<(std::sync::Arc<crate::shadow::Shadow>, u64)>,
}

/// The key one [`IndirectUse`] is counted under: two executions of one pair
/// over the same copies, offsets and layout are one entry with their count.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct IndirectKey {
    pair: usize,
    kind: u32,
    stride: u32,
    max: u32,
    args: usize,
    at: u64,
    count: Option<(usize, u64)>,
}

/// Indirect draw executions since the last report, by what they execute
/// (`LARP_PASS_COUNTS`). `None` until the switch records one.
static INDIRECT: Mutex<Option<std::collections::HashMap<IndirectKey, (IndirectUse, u64)>>> =
    Mutex::new(None);

/// The most bytes of one argument range the report reads: a guard on the
/// title's `max` (52,428 20-byte indexed records).
const INDIRECT_READ_MOST: u64 = 1 << 20;

/// Records one indirect draw execution (`LARP_PASS_COUNTS`): the pipeline's
/// program pair, the argument layout, and the host copies the arguments and
/// count live in. Nothing is read and nothing waits here.
pub(crate) fn indirect_draw(
    p: &crate::pipeline::host::HostPipeline,
    (kind, stride, max): (u32, u32, u32),
    args: &std::sync::Arc<crate::shadow::Shadow>,
    at: u64,
    count: Option<(&std::sync::Arc<crate::shadow::Shadow>, u64)>,
) {
    let pair = match pipeline(p) {
        Cow::Borrowed(name) => name,
        Cow::Owned(name) => Box::leak(name.into_boxed_str()),
    };
    let key = IndirectKey {
        pair: pair.as_ptr() as usize,
        kind,
        stride,
        max,
        args: std::sync::Arc::as_ptr(args) as usize,
        at,
        count: count.map(|(s, o)| (std::sync::Arc::as_ptr(s) as usize, o)),
    };
    let mut all = INDIRECT.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(Default::default);
    match all.get_mut(&key) {
        Some((_, n)) => *n = n.saturating_add(1),
        None => {
            all.insert(
                key,
                (
                    IndirectUse {
                        pair,
                        kind,
                        stride,
                        max,
                        args: args.clone(),
                        at,
                        count: count.map(|(s, o)| (s.clone(), o)),
                    },
                    1,
                ),
            );
        }
    }
}

/// With `LARP_PASS_COUNTS`, behind the pass-name line: what the indirect
/// draws' argument records ask for, read from the host copies of the
/// arguments, per program pair (heaviest first).
fn indirect_report(frames: f64) {
    let taken = INDIRECT.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(taken) = taken else {
        return;
    };
    if taken.is_empty() {
        return;
    }
    let mut pairs: std::collections::BTreeMap<&'static str, larp_core::passname::IndirectTotals> = Default::default();
    for (use_, executions) in taken.into_values() {
        let totals = pairs.entry(use_.pair).or_default();
        let mut named = u64::from(use_.max);
        let counter_ok = match &use_.count {
            Some((shadow, at)) => {
                let mut word = [0u8; 4];
                if shadow.cpu_bytes(*at, &mut word) {
                    named = named.min(u64::from(u32::from_le_bytes(word)));
                    true
                } else {
                    false
                }
            }
            None => true,
        };
        if !counter_ok {
            totals.unreadable(executions, named);
            continue;
        }
        let bytes_len = named.saturating_mul(u64::from(use_.stride)).min(INDIRECT_READ_MOST);
        let mut bytes = vec![0u8; usize::try_from(bytes_len).unwrap_or(0)];
        if use_.args.cpu_bytes(use_.at, &mut bytes) {
            let counts = larp_core::passname::indirect_counts(use_.kind, use_.stride, named, &bytes);
            totals.add(executions, named, &counts);
        } else {
            totals.unreadable(executions, named);
        }
    }
    if pairs.is_empty() {
        return;
    }
    let mut pairs: Vec<(&'static str, larp_core::passname::IndirectTotals)> = pairs.into_iter().collect();
    pairs.sort_by(|a, b| b.1.executions.cmp(&a.1.executions).then_with(|| a.0.cmp(b.0)));
    let text: Vec<String> = pairs
        .iter()
        .map(|(name, totals)| larp_core::passname::indirect_pair_text(name, totals, frames))
        .collect();
    tracing::info!(
        "the indirect draws' argument records read back (LARP_PASS_COUNTS), per frame over {frames:.0} frames: {}",
        text.join("; ")
    );
}

/// Adds a landed list's draws to the sums of `queue`: each draw mark's
/// stretch under its name and its pipeline's formats, and its counts. One
/// hash lookup a draw mark, under the queue's lock.
fn passes(queue: usize, marks: &[Mark], tallies: &[larp_core::passname::Tally], t: &[u64]) {
    let mut pairs = PAIRS[queue].lock().unwrap_or_else(|e| e.into_inner());
    let pairs = pairs.get_or_insert_with(Default::default);
    for tally in tallies {
        // (A draw's name is the pipeline's, kept for the run: a pair is two
        // addresses.)
        let Some(&Mark { name: Cow::Borrowed(name), .. }) = marks.get(tally.mark) else {
            continue;
        };
        let ticks = t[tally.mark + 1].saturating_sub(t[tally.mark]);
        let found = pairs
            .entry((name.as_ptr() as usize, tally.formats.as_ptr() as usize))
            .or_insert(Found { name, formats: tally.formats, ticks: 0, pass: larp_core::passname::Pass::default() });
        found.ticks = found.ticks.saturating_add(ticks);
        found.pass.merge(&tally.pass);
    }
}

/// Adds a landed list's stretches to the sums of `queue`.
fn sum(queue: usize, marks: &[Mark], tallies: &[larp_core::passname::Tally], t: &[u64]) {
    if pass_names() {
        passes(queue, marks, tallies, t);
    }
    let mut sums = SUMS[queue].lock().unwrap_or_else(|e| e.into_inner());
    let sums = sums.get_or_insert_with(Default::default);
    for (k, mark) in marks.iter().enumerate() {
        let ticks = t[k + 1].saturating_sub(t[k]);
        let s = match sums.get_mut(mark.name.as_ref()) {
            Some(s) => s,
            None => sums.entry(mark.name.as_ref().to_owned()).or_default(),
        };
        s.stretches += 1;
        s.ticks += ticks;
        s.longest = s.longest.max(ticks);
    }
}

/// The name of the time on a queue between its lists ([`between`]).
const BETWEEN: &str = "between lists";

/// A list landed on a host queue: its first and last timestamp, how it was
/// sent, and the name of its last mark.
struct Span {
    start: u64,
    end: u64,
    sent: Sending,
    last: Cow<'static, str>,
}

/// A host queue's lists landed since the last report, and of those before
/// the one that reached furthest: its last timestamp, its last mark and
/// its submission.
struct Spans {
    spans: Vec<Span>,
    reach: u64,
    last: Cow<'static, str>,
    submission: u64,
}

/// [`Spans`] per host queue.
static SPANS: [Mutex<Spans>; 2] =
    [const { Mutex::new(Spans { spans: Vec::new(), reach: 0, last: Cow::Borrowed(""), submission: 0 }) }; 2];

/// The time on a host queue that no landed list's timestamps cover
/// ([`between`]).
struct Gaps {
    all: Sum,
    /// Between two lists of one submission.
    inside: Sum,
    /// Before a submission's first list, until the submission was sent:
    /// the queue had nothing to run.
    unsent: Sum,
    /// Before a submission's first list, from when it was sent; and by the
    /// waits put on the queue ahead of the submission (`WAIT_` bits).
    sent: Sum,
    sent_behind: [Sum; 8],
    /// Of `sent_behind`, the stretches before a submission sent less than
    /// [`SENT_LATE_MS`] before the list ahead of it ended, or after: what
    /// the queue was told to wait for may still have been running.
    sent_late: [Sum; 8],
    /// By the same waits: how long a submission had been sent when the
    /// list ahead of it ended, of those sent before that.
    sent_lead: [Sum; 8],
    /// Of `sent_behind` with a wait for the copy queue among the waits:
    /// by what the copies the queue waited for and the copy queue had not
    /// run yet carried (`crate::host::copy_wait_classes` bits), and of them
    /// the stretches as in `sent_late`.
    copy_by: [Sum; COPY_WAIT_SETS],
    copy_late: [Sum; COPY_WAIT_SETS],
    /// Before a submission's first list, when it was sent not read.
    unknown: Sum,
    /// `inside` and `sent`, by the last kind of work before the stretch.
    after: std::collections::HashMap<String, Sum>,
}

impl Default for Gaps {
    fn default() -> Self {
        Self {
            all: Sum::default(),
            inside: Sum::default(),
            unsent: Sum::default(),
            sent: Sum::default(),
            sent_behind: [Sum::default(); 8],
            sent_late: [Sum::default(); 8],
            sent_lead: [Sum::default(); 8],
            copy_by: [Sum::default(); COPY_WAIT_SETS],
            copy_late: [Sum::default(); COPY_WAIT_SETS],
            unknown: Sum::default(),
            after: std::collections::HashMap::new(),
        }
    }
}

fn copy_wait_set_index(classes: u8) -> usize {
    usize::from(classes) % COPY_WAIT_SETS
}

impl Sum {
    fn add(&mut self, ticks: u64) {
        if ticks > 0 {
            self.stretches += 1;
            self.ticks += ticks;
            self.longest = self.longest.max(ticks);
        }
    }
}

/// A submission sent less than this before the list ahead of it ended is
/// counted apart ([`Gaps`]): the copies and the other queue's work it was
/// put behind are sent just ahead of it, and take about this long or less.
const SENT_LATE_MS: u64 = 1;

/// The time on host queue `queue` since the last report that no landed
/// list's timestamps cover: each stretch from the end of one list to the
/// start of the next, in the order of their timestamps, by how the next
/// came to the queue ([`Gaps`]). The clock at a send is read on the
/// sending thread before the call that sends, so what the host's own
/// queueing of the call takes counts as time the queue had the list.
/// `late`: [`SENT_LATE_MS`] in the queue's ticks.
fn between(queue: usize, late: u64) -> Gaps {
    let mut spans = SPANS[queue].lock().unwrap_or_else(|e| e.into_inner());
    let mut landed = std::mem::take(&mut spans.spans);
    landed.sort_unstable_by_key(|s| s.start);
    let mut gaps = Gaps::default();
    for s in landed {
        if spans.reach != 0 && s.start > spans.reach {
            let gap = s.start - spans.reach;
            gaps.all.add(gap);
            let had = if s.sent.submission != 0 && s.sent.submission == spans.submission {
                gaps.inside.add(gap);
                gap
            } else if s.sent.clock == 0 {
                gaps.unknown.add(gap);
                0
            } else {
                let cut = s.sent.clock.clamp(spans.reach, s.start);
                gaps.unsent.add(cut - spans.reach);
                gaps.sent.add(s.start - cut);
                let behind = usize::from(s.sent.behind & 7);
                gaps.sent_behind[behind].add(s.start - cut);
                let lead = spans.reach.saturating_sub(s.sent.clock);
                gaps.sent_lead[behind].add(lead);
                if lead < late {
                    gaps.sent_late[behind].add(s.start - cut);
                }
                if s.sent.behind & WAIT_COPY != 0 {
                    let set = copy_wait_set_index(s.sent.copies);
                    gaps.copy_by[set].add(s.start - cut);
                    if lead < late {
                        gaps.copy_late[set].add(s.start - cut);
                    }
                }
                s.start - cut
            };
            if had > 0 {
                match gaps.after.get_mut(spans.last.as_ref()) {
                    Some(sum) => sum.add(had),
                    None => gaps.after.entry(spans.last.as_ref().to_owned()).or_default().add(had),
                }
            }
        }
        if s.end >= spans.reach {
            (spans.reach, spans.last, spans.submission) = (s.end, s.last, s.sent.submission);
        }
    }
    gaps
}

/// With `LARP_CARD_TIMES`, behind the frame line: the card's time since
/// the last report by what ran, over the frames presented since. Per queue the sum of all
/// stretches a frame and the marks full lists did not take; then the
/// heaviest forty kinds of both queues with their milliseconds a frame,
/// stretches a frame and longest stretch, the time between lists
/// ([`between`]) among them but not in the queue's sum (all of it, its
/// parts, what the lists' read-backs took by those measured, and on the
/// graphics queue the three heaviest kinds of work that the time a list
/// was the queue's and not begun followed); then the draws
/// summed over all pipelines by the program of their last stage, the
/// heaviest thirty.
///
/// With `LARP_PASS_NAME` too ([`pass_names`]), one line more: the heaviest
/// draw program pairs, each with its milliseconds a frame, its draws and
/// what they draw, its topology and its pipeline's targets, depth, samples
/// and key — what a reader needs to say what the pass is.
pub(crate) fn report() {
    if !times() {
        return;
    }
    let frames = FRAMES.swap(0, Ordering::Relaxed).max(1) as f64;
    let mut all: Vec<(f64, f64, f64, String)> = Vec::new();
    let mut queues = [(0.0, 0); 2];
    // The draws again by the program of their last stage: one pixel
    // program is in many pipelines, each too light for the forty.
    let mut last_stage: std::collections::HashMap<String, f64> = Default::default();
    // Per queue, by the waits put on it: how its submissions stood.
    let mut stood: Vec<String> = Vec::new();
    for queue in 0..2 {
        let hz = crate::host::host_if_initialized()
            .and_then(|h| h.queue_clock(queue))
            .map(|(_, hz)| hz)
            .filter(|&hz| hz != 0);
        let gaps = between(queue, hz.map_or(0, |hz| hz * SENT_LATE_MS / 1000));
        let Some(sums) = SUMS[queue].lock().unwrap_or_else(|e| e.into_inner()).take() else {
            continue;
        };
        let Some(hz) = hz else {
            continue;
        };
        let ms = |ticks: u64| ticks as f64 * 1e3 / hz as f64;
        queues[queue] = (sums.values().map(|s| ms(s.ticks)).sum::<f64>() / frames, sums.len());
        let tag = ["", " (compute queue)"][queue];
        for (name, s) in &sums {
            if let Some(programs) = name.strip_prefix(DRAWS) {
                let last = programs.rsplit(" + ").next().unwrap_or(programs);
                *last_stage.entry(last.to_owned()).or_default() += ms(s.ticks) / frames;
            }
        }
        all.extend(
            sums.into_iter()
                .map(|(name, s)| (ms(s.ticks) / frames, s.stretches as f64 / frames, ms(s.longest), format!("{name}{tag}"))),
        );
        let mut gap = |s: Sum, name: String| {
            if s.stretches > 0 {
                all.push((ms(s.ticks) / frames, s.stretches as f64 / frames, ms(s.longest), name));
            }
        };
        gap(gaps.all, format!("{BETWEEN}{tag}"));
        gap(gaps.inside, format!("{BETWEEN}: lists of one submission{tag}"));
        gap(gaps.unsent, format!("{BETWEEN}: a submission not yet sent{tag}"));
        gap(gaps.sent, format!("{BETWEEN}: a submission sent and not begun{tag}"));
        for (behind, s) in gaps.sent_behind.into_iter().enumerate() {
            if s.stretches > 0 {
                let (late, lead) = (gaps.sent_late[behind], gaps.sent_lead[behind]);
                stood.push(format!(
                    "{}{tag} {:.3} ms in {:.1} stretches, of them {:.3} ms in {:.1} before a submission sent under \
                     {SENT_LATE_MS} ms before the list ahead of it ended or after; {:.1} were sent before that, by {:.2} \
                     ms on average and {:.2} at most",
                    behind_name(behind as u8),
                    ms(s.ticks) / frames,
                    s.stretches as f64 / frames,
                    ms(late.ticks) / frames,
                    late.stretches as f64 / frames,
                    lead.stretches as f64 / frames,
                    ms(lead.ticks) / lead.stretches.max(1) as f64,
                    ms(lead.longest),
                ));
            }
            gap(s, format!("{BETWEEN}: a submission sent and not begun, {}{tag}", behind_name(behind as u8)));
        }
        for (set, s) in gaps.copy_by.into_iter().enumerate() {
            if s.stretches > 0 {
                let late = gaps.copy_late[set];
                let what = crate::host::copy_wait_classes_name(set as u8);
                stood.push(format!(
                    "of the waits for the copy queue, for copies {what}{tag} {:.3} ms in {:.1} stretches, of them \
                     {:.3} ms in {:.1} before a submission sent under {SENT_LATE_MS} ms before the list ahead of it \
                     ended or after",
                    ms(s.ticks) / frames,
                    s.stretches as f64 / frames,
                    ms(late.ticks) / frames,
                    late.stretches as f64 / frames,
                ));
                gap(
                    s,
                    format!(
                        "{BETWEEN}: a submission sent and not begun, behind a wait for the copy queue, for copies \
                         {what}{tag}"
                    ),
                );
            }
        }
        gap(gaps.unknown, format!("{BETWEEN}: when a submission was sent not read{tag}"));
        // What the read-backs of all the lists took, by those measured.
        let mut read = std::mem::take(&mut *READ_BACKS[queue].lock().unwrap_or_else(|e| e.into_inner()));
        (read.ticks, read.stretches) = (read.ticks * PROBE_EVERY, read.stretches * PROBE_EVERY);
        gap(read, format!("{BETWEEN}: the lists' read-backs of their timestamps, by one in {PROBE_EVERY} measured{tag}"));
        if queue == crate::queues::GRAPHICS {
            let mut after: Vec<(String, Sum)> = gaps.after.into_iter().collect();
            after.sort_by_key(|(_, s)| std::cmp::Reverse(s.ticks));
            for (name, s) in after.into_iter().take(3) {
                gap(s, format!("{BETWEEN}: a list the queue had and not begun, after {name}"));
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let heaviest: Vec<String> =
        all.iter().take(40).map(|(ms, n, longest, name)| format!("{name} {ms:.3} ({n:.1}, {longest:.3})")).collect();
    let mut last_stage: Vec<(String, f64)> = last_stage.into_iter().collect();
    last_stage.sort_by(|a, b| b.1.total_cmp(&a.1));
    let draws: Vec<String> = last_stage.iter().take(30).map(|(name, ms)| format!("{name} {ms:.3}")).collect();
    tracing::info!(
        "the card's time by what ran (LARP_CARD_TIMES), per frame over {frames:.0} frames: graphics queue {:.2} ms in {} kinds, compute \
         queue {:.2} ms in {} kinds, {:.1} marks not taken (list full); the heaviest as ms a frame (stretches a \
         frame, the longest stretch in ms): {}; the draws of all pipelines by their last stage's program (the pixel \
         program where there is one), the heaviest thirty of {} as ms a frame: {}",
        queues[0].0,
        queues[0].1,
        queues[1].0,
        queues[1].1,
        FULL.swap(0, Ordering::Relaxed) as f64 / frames,
        heaviest.join("; "),
        last_stage.len(),
        draws.join("; ")
    );
    // `LARP_PASS_NAME`: what the heaviest draws are, from the counts each
    // was recorded with and its pipeline's formats.
    if pass_names() {
        let mut pairs = Vec::new();
        for queue in 0..2 {
            let found = std::mem::take(&mut *PAIRS[queue].lock().unwrap_or_else(|e| e.into_inner()));
            let Some(hz) = crate::host::host_if_initialized()
                .and_then(|host| host.queue_clock(queue))
                .map(|(_, hz)| hz)
                .filter(|&hz| hz != 0)
            else {
                continue;
            };
            pairs.extend(found.into_iter().flat_map(|found| found.into_values()).map(|found| {
                larp_core::passname::Pair {
                    name: found.name,
                    formats: found.formats,
                    pass: found.pass,
                    ms: found.ticks as f64 * 1e3 / hz as f64 / frames,
                }
            }));
        }
        if !pairs.is_empty() {
            let pairs = larp_core::passname::heaviest(pairs, frames, PASSES_SHOWN);
            tracing::info!(
                "the pass of the heaviest draws (LARP_PASS_NAME), per frame over {frames:.0} frames, as ms a frame \
                 with what each draws and into what: {}",
                pairs.join("; ")
            );
        }
    }
    // `LARP_PASS_COUNTS`: what the indirect draws' argument records ask for.
    if pass_counts() {
        indirect_report(frames);
    }
    crate::framewaits::report(frames);
    crate::tablefill::report(frames);
    crate::descriptor::stage::ways::report(frames);
    if !stood.is_empty() {
        tracing::info!(
            "the time submissions stood sent and not begun (LARP_CARD_TIMES), per frame over {frames:.0} frames, by the \
             waits put on their queue ahead of them: {}",
            stood.join("; ")
        );
    }
}

/// What the name of a graphics pipeline's work starts with ([`pipeline`];
/// [`report`] finds the draws by it).
const DRAWS: &str = "draws: ";

/// How many of the heaviest draw program pairs the pass-name line prints
/// (`LARP_PASS_NAME`): one of them is the pass a reader is looking for, and
/// the line is read by a person.
const PASSES_SHOWN: usize = 8;

/// What a pipeline's work goes under: its programs, each by [`program`]
/// and joined by " + ". Made once per pipeline and kept.
pub(crate) fn pipeline(p: &crate::pipeline::host::HostPipeline) -> Cow<'static, str> {
    Cow::Borrowed(p.card_name.get_or_init(|| {
        let stages: Vec<(&str, &str)> = p.stages.iter().map(|s| (s.shader.stage, s.shader.hash.as_str())).collect();
        let programs: Vec<Cow<'static, str>> = stages.iter().map(|&(stage, hash)| program(stage, hash)).collect();
        let text = match (p.compute, programs.is_empty()) {
            (true, true) => "dispatches".to_owned(),
            (true, false) => programs.join(" + "),
            (false, true) => "draws".to_owned(),
            (false, false) => format!("{DRAWS}{}", programs.join(" + ")),
        };
        if pass_names() {
            note_shader_files(&text, &stages);
        }
        Box::leak(text.into_boxed_str())
    }))
}

/// Logs once per program pair the shader files `LARP_SHADER_SAVE` writes for
/// its stages ([`larp_core::passname::shader_files_line`]).
fn note_shader_files(pair: &str, stages: &[(&str, &str)]) {
    static SEEN: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(std::collections::HashSet::new()));
    let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
    if larp_core::passname::first_sighting(&mut seen, pair) {
        tracing::info!("{}", larp_core::passname::shader_files_line(pair, stages));
    }
}

/// A pipeline's formats as the pass-name line gives them (`LARP_PASS_NAME`),
/// made once per pipeline and kept for the run: the text of
/// [`larp_core::passname::pipeline_text`] over the names it gives the
/// formats' numbers and the parsed depth/rasteriser state.
pub(crate) fn pipeline_pass(
    topology_type: u32,
    targets: &[larp_core::passname::Target],
    depth: u32,
    samples: u32,
    state: larp_core::passname::DepthState,
    key: &str,
) -> &'static str {
    let formats = larp_core::passname::Formats { topology_type, targets, depth, samples, state, key };
    Box::leak(larp_core::passname::pipeline_text(&formats).into_boxed_str())
}

/// A program's name in a mark: the name the names file gives its hash
/// (`LARP_SHADER_NAMES`: a file of lines `hash<TAB>name`, read once),
/// else its stage and hash. With the sums on, the stage and hash follow a
/// name: the sums are read to find a program by.
pub(crate) fn program(stage: &str, hash: &str) -> Cow<'static, str> {
    static NAMES: OnceLock<std::collections::HashMap<String, String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let text = std::env::var_os("LARP_SHADER_NAMES").and_then(|path| std::fs::read_to_string(path).ok());
        text.iter()
            .flat_map(|t| t.lines())
            .filter_map(|line| {
                let mut columns = line.split('\t');
                let (hash, name) = (columns.next()?, columns.next()?);
                (!name.is_empty()).then(|| (hash.to_owned(), name.to_owned()))
            })
            .collect()
    });
    match names.get(hash) {
        Some(name) if times() => Cow::Owned(format!("{name} [{stage} {hash}]")),
        Some(name) => Cow::Owned(name.clone()),
        None => Cow::Owned(format!("{stage} {hash}")),
    }
}

#[cfg(test)]
mod name_tests {
    use super::{AFTER_UPSCALER, START};
    use crate::ffx::Library;

    /// The card's time is summed by a mark's name: two kinds of work under
    /// one name are one row, and a name changed changes the rows a report
    /// is read by.
    #[test]
    fn the_upscalers_and_the_work_around_them_have_card_names_of_their_own() {
        let names = [
            START,
            crate::dlss::CARD_UPSCALING,
            crate::fsr::card_name(Library::Amd),
            crate::fsr::card_name(Library::Ditto),
            crate::dlssfg::CARD_INPUTS,
            AFTER_UPSCALER,
            crate::hudless::CARD_COPY,
        ];
        let wanted = [
            "list start, before a draw or dispatch",
            "layer: DLSS upscaling",
            "layer: FSR upscaling",
            "layer: DittoSR upscaling",
            "layer: frame generation's copies of depth and motion vectors",
            "the title's work behind its upscaler dispatch",
            "layer: frame generation's copy of the colour without the interface",
        ];
        assert_eq!(names, wanted);
    }
}

#[cfg(test)]
mod passname_tests {
    use larp_core::passname;

    /// The numbers `larp-core` names formats by are the SDK's: bound here to
    /// the constants the pipelines are made with, so a table that drifted
    /// from them fails where the line would have been wrong.
    #[test]
    fn the_format_names_are_the_windows_ones() {
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_D32_FLOAT,
            DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R11G11B10_FLOAT,
            DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_UNORM, DXGI_FORMAT_R16G16_FLOAT,
            DXGI_FORMAT_R16G16_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R32_FLOAT,
            DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R8G8B8A8_UINT, DXGI_FORMAT_R8G8B8A8_UNORM,
            DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_R8_UINT, DXGI_FORMAT_R8_UNORM,
            DXGI_FORMAT_UNKNOWN,
        };
        for (format, name) in [
            (DXGI_FORMAT_R32G32B32A32_FLOAT, "R32G32B32A32_FLOAT"),
            (DXGI_FORMAT_R16G16B16A16_FLOAT, "R16G16B16A16_FLOAT"),
            (DXGI_FORMAT_R16G16B16A16_UNORM, "R16G16B16A16_UNORM"),
            (DXGI_FORMAT_D32_FLOAT_S8X24_UINT, "D32_FLOAT_S8X24_UINT"),
            (DXGI_FORMAT_R10G10B10A2_UNORM, "R10G10B10A2_UNORM"),
            (DXGI_FORMAT_R11G11B10_FLOAT, "R11G11B10_FLOAT"),
            (DXGI_FORMAT_R8G8B8A8_UNORM, "R8G8B8A8_UNORM"),
            (DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, "R8G8B8A8_UNORM_SRGB"),
            (DXGI_FORMAT_R8G8B8A8_UINT, "R8G8B8A8_UINT"),
            (DXGI_FORMAT_R16G16_FLOAT, "R16G16_FLOAT"),
            (DXGI_FORMAT_R16G16_UNORM, "R16G16_UNORM"),
            (DXGI_FORMAT_D32_FLOAT, "D32_FLOAT"),
            (DXGI_FORMAT_R32_FLOAT, "R32_FLOAT"),
            (DXGI_FORMAT_R32_UINT, "R32_UINT"),
            (DXGI_FORMAT_D24_UNORM_S8_UINT, "D24_UNORM_S8_UINT"),
            (DXGI_FORMAT_R8_UNORM, "R8_UNORM"),
            (DXGI_FORMAT_R8_UINT, "R8_UINT"),
            (DXGI_FORMAT_B8G8R8A8_UNORM, "B8G8R8A8_UNORM"),
        ] {
            assert_eq!(passname::format_name(format.0 as u32), Some(name), "format {}", format.0);
        }
        assert_eq!(passname::format_name(DXGI_FORMAT_UNKNOWN.0 as u32), None, "none is no format");
    }

    /// The console's own topologies are the layer's numbers (`crate::draw`'s
    /// constants), so a draw set to one is named here as the layer reads it.
    #[test]
    fn the_console_topologies_are_named_as_the_layer_reads_them() {
        assert_eq!(passname::topology_name(crate::draw::TRIANGLE_FAN), Some("triangle fan"));
        assert_eq!(passname::topology_name(crate::draw::RECTANGLES), Some("rectangles"));
        assert_eq!(passname::topology_name(crate::draw::LINE_LOOP), Some("line loop"));
        assert_eq!(passname::topology_name(crate::draw::QUADS), Some("quads"));
        assert_eq!(passname::topology_name(crate::draw::QUAD_STRIP), Some("quad strip"));
        assert_eq!(passname::topology_name(4), Some("triangle list"));
        assert_eq!(passname::topology_name(5), Some("triangle strip"));
    }

    /// Blend operations are D3D12's own numbers.
    #[test]
    fn the_blend_operations_are_the_windows_ones() {
        use windows::Win32::Graphics::Direct3D12::{
            D3D12_BLEND_OP_ADD, D3D12_BLEND_OP_MAX, D3D12_BLEND_OP_MIN, D3D12_BLEND_OP_REV_SUBTRACT,
            D3D12_BLEND_OP_SUBTRACT,
        };
        for (op, name) in [
            (D3D12_BLEND_OP_ADD, "add"),
            (D3D12_BLEND_OP_SUBTRACT, "subtract"),
            (D3D12_BLEND_OP_REV_SUBTRACT, "reverse subtract"),
            (D3D12_BLEND_OP_MIN, "min"),
            (D3D12_BLEND_OP_MAX, "max"),
        ] {
            assert_eq!(passname::blend_op_name(op.0 as u32), Some(name), "op {}", op.0);
        }
    }

    /// Depth comparison functions, depth write masks and cull modes are
    /// D3D12's own numbers.
    #[test]
    fn the_depth_cull_and_write_mask_names_are_the_windows_ones() {
        use windows::Win32::Graphics::Direct3D12::{
            D3D12_COMPARISON_FUNC_ALWAYS, D3D12_COMPARISON_FUNC_EQUAL, D3D12_COMPARISON_FUNC_GREATER,
            D3D12_COMPARISON_FUNC_GREATER_EQUAL, D3D12_COMPARISON_FUNC_LESS,
            D3D12_COMPARISON_FUNC_LESS_EQUAL, D3D12_COMPARISON_FUNC_NEVER,
            D3D12_COMPARISON_FUNC_NOT_EQUAL, D3D12_CULL_MODE_BACK, D3D12_CULL_MODE_FRONT,
            D3D12_CULL_MODE_NONE, D3D12_DEPTH_WRITE_MASK_ALL, D3D12_DEPTH_WRITE_MASK_ZERO,
        };
        for (func, name) in [
            (D3D12_COMPARISON_FUNC_NEVER, "never"),
            (D3D12_COMPARISON_FUNC_LESS, "less"),
            (D3D12_COMPARISON_FUNC_EQUAL, "equal"),
            (D3D12_COMPARISON_FUNC_LESS_EQUAL, "less_equal"),
            (D3D12_COMPARISON_FUNC_GREATER, "greater"),
            (D3D12_COMPARISON_FUNC_NOT_EQUAL, "not_equal"),
            (D3D12_COMPARISON_FUNC_GREATER_EQUAL, "greater_equal"),
            (D3D12_COMPARISON_FUNC_ALWAYS, "always"),
        ] {
            assert_eq!(passname::depth_func_name(func.0 as u32), Some(name), "func {}", func.0);
        }
        for (mask, name) in [
            (D3D12_DEPTH_WRITE_MASK_ZERO, "zero"),
            (D3D12_DEPTH_WRITE_MASK_ALL, "all"),
        ] {
            assert_eq!(passname::depth_write_mask_name(mask.0 as u32), Some(name), "mask {}", mask.0);
        }
        for (cull, name) in [
            (D3D12_CULL_MODE_NONE, "none"),
            (D3D12_CULL_MODE_FRONT, "front"),
            (D3D12_CULL_MODE_BACK, "back"),
        ] {
            assert_eq!(passname::cull_mode_name(cull.0 as u32), Some(name), "cull {}", cull.0);
        }
    }

    /// The console's rectangles and quads are made as triangles, so the line
    /// names the type the pipeline *was made with*: the field is the PSO
    /// topology **type** (pipeline-state subobject 14), whose console values
    /// are `host`'s own (`RECTANGLES = 19`, `QUADS = 32`), not `draw`'s IA
    /// list topologies (`17` / `19`; register row S26). A rectangle pipeline
    /// reads `type triangle`, never the raw number, and the name cannot
    /// contradict the pipeline it describes.
    #[test]
    fn a_rectangle_pipeline_is_named_by_the_type_it_was_made_with() {
        use crate::pipeline::host::{GraphicsState, QUADS, RECTANGLES, topology_type};
        use windows::Win32::Graphics::Direct3D12::{
            D3D12_PRIMITIVE_TOPOLOGY_TYPE, D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        };
        let mut g = GraphicsState::default();
        g.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE(RECTANGLES);
        assert_eq!(topology_type(&g).0, 3, "rectangles are made as triangles");
        assert_eq!(passname::topology_type_name(topology_type(&g).0 as u32), Some("triangle"));
        g.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE(QUADS);
        assert_eq!(topology_type(&g).0, 3, "quads are made as triangles");
        g.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        assert_eq!(topology_type(&g).0, 3);
        g.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE;
        assert_eq!(topology_type(&g).0, 2, "a line pipeline is a line pipeline");
        // 17 is the IA rectangle-list topology, not a PSO type, but a console
        // value must never reach the driver's topology type unmapped either.
        g.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE(17);
        assert_eq!(topology_type(&g).0, 3, "a console value never reaches the driver unmapped");
    }
}

#[cfg(test)]
mod owner_landed_tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_FENCE_FLAG_NONE, D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_STATE_COMMON, ID3D12CommandAllocator, ID3D12Fence,
    };

    const NOTHING: &str = "test: nothing recorded";
    const FIRST: &str = "test: the first copies";
    const SECOND: &str = "test: the second copies";
    const REFUSED: &str = "test: a mark past the list's two";
    const UNSENT: &str = "test: a list not sent";
    const UNLANDED: &str = "test: a run not landed";

    /// The bytes of each buffer the copies read and write.
    const BYTES: u64 = 256 << 20;

    /// A buffer of [`BYTES`] on the card.
    fn buffer(host: &crate::host::Host) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: BYTES,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        let state = D3D12_RESOURCE_STATE_COMMON;
        // SAFETY: plain object creation.
        unsafe {
            host.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                state,
                None,
                &mut made,
            )
        }
        .expect("a buffer on the card");
        made.expect("a buffer on the card")
    }

    /// The sum under `name` on the graphics queue, if a list landed one.
    fn summed(name: &str) -> Option<Sum> {
        let sums = SUMS[crate::queues::GRAPHICS].lock().unwrap();
        sums.as_ref().and_then(|sums| sums.get(name).copied())
    }

    /// With a D3D12 device and the sums on (the switch is read once, so it
    /// is set for the whole process):
    /// `LARP_CARD_TIMES=1 <larp-gpu test binary> --ignored owner_landed`.
    /// Without the switch nothing is taken and there is nothing to check.
    #[test]
    #[ignore = "requires a D3D12 device and LARP_CARD_TIMES=1"]
    fn a_list_its_owner_lands_is_summed_stretch_by_stretch_under_its_names() {
        if !times() {
            eprintln!("skipped: LARP_CARD_TIMES is not set, so no list takes timestamps");
            return;
        }
        let host = crate::host::host().expect("a D3D12 device");
        // SAFETY: plain object creation.
        let (allocator, list, fence) = unsafe {
            let allocator: ID3D12CommandAllocator = host
                .device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .unwrap();
            let list: ID3D12GraphicsCommandList = host
                .device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .unwrap();
            list.Close().unwrap();
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            (allocator, list, fence)
        };
        let (from, to) = (buffer(host), buffer(host));
        let copies = || {
            for _ in 0..4 {
                // SAFETY: an open list and two live buffers of this size.
                unsafe { list.CopyBufferRegion(&to, 0, &from, 0, BYTES) };
            }
        };
        let open = || {
            // SAFETY: the list's last run is over, or it never ran.
            unsafe {
                allocator.Reset().unwrap();
                list.Reset(&allocator, None).unwrap();
            }
        };
        let run = |value: u64| {
            // SAFETY: an open list, closed before it runs; our fence.
            unsafe { list.Close().unwrap() };
            host.run_own(&list, &fence, value).unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            // SAFETY: our fence.
            while unsafe { fence.GetCompletedValue() } < value {
                assert!(std::time::Instant::now() < until, "the list did not run");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let mut marks = OwnerLanded::default();

        // Work behind the second mark only; a third mark is not taken but
        // counted (other tests' lists may count theirs meanwhile).
        open();
        marks.begin(&list, NOTHING);
        marks.mark(&list, FIRST);
        copies();
        let full = FULL.load(Ordering::Relaxed);
        marks.mark(&list, REFUSED);
        assert!(FULL.load(Ordering::Relaxed) > full);
        marks.close(host, &list);
        run(1);
        marks.landed();

        // A run that is not landed: the list's next run drops its marks.
        open();
        marks.begin(&list, UNLANDED);
        marks.close(host, &list);
        run(2);

        // Work behind the first mark; the same name again is no mark; a
        // second landing of one run adds nothing.
        open();
        marks.begin(&list, SECOND);
        copies();
        marks.mark(&list, SECOND);
        marks.close(host, &list);
        run(3);
        marks.landed();
        marks.landed();

        // A list closed and not sent lands nothing.
        open();
        marks.begin(&list, UNSENT);
        marks.close(host, &list);
        // SAFETY: an open list.
        unsafe { list.Close().unwrap() };
        marks.not_sent();
        marks.landed();

        let (first, second) = (summed(FIRST).expect(FIRST), summed(SECOND).expect(SECOND));
        let nothing = summed(NOTHING).expect(NOTHING);
        eprintln!(
            "ticks: {NOTHING} {}, {FIRST} {}, {SECOND} {}",
            nothing.ticks, first.ticks, second.ticks
        );
        assert_eq!(
            (first.stretches, second.stretches, nothing.stretches),
            (1, 1, 1)
        );
        assert!(first.ticks > 0 && second.ticks > 0);
        // The control: a stretch holds the work behind its own mark only.
        assert!(nothing.ticks < first.ticks / 100);
        for name in [REFUSED, UNSENT, UNLANDED] {
            assert!(summed(name).is_none(), "{name}");
        }
    }
}

#[cfg(test)]
mod copy_wait_tests {
    use super::{
        COPY_WAIT_SETS, QueueWaitWord, WAIT_COPY, WAIT_OTHER, clear_queue_waits, copy_wait_set_index,
        record_copy_wait, record_queue_wait, take_queue_waits,
    };
    use std::sync::atomic::AtomicU16;

    #[test]
    fn copy_wait_sets_preserve_all_class_and_truncation_bits() {
        for bits in 0..COPY_WAIT_SETS {
            assert_eq!(copy_wait_set_index(bits as u8), bits);
        }
        let flags = crate::host::COPY_BEHIND_TILES | crate::host::COPY_WAIT_TRUNCATED;
        assert!(usize::from(flags) < COPY_WAIT_SETS);
        assert_eq!(copy_wait_set_index(flags), usize::from(flags));
        let max_mask = u8::try_from(COPY_WAIT_SETS - 1).expect("6-bit mask fits in u8");
        let name = crate::host::copy_wait_classes_name(max_mask);
        assert!(name.contains("truncated"), "{name}");
        assert!(
            name.ends_with("tile mappings on the graphics queue)"),
            "{name}"
        );
    }

    #[test]
    fn intra_submission_reset_clears_stale_copy_wait_classes() {
        let waits = AtomicU16::new(0);

        record_copy_wait(&waits, 0b0010_0101);
        clear_queue_waits(&waits);
        assert_eq!(take_queue_waits(&waits), (0, 0));

        record_queue_wait(&waits, WAIT_OTHER);
        assert_eq!(take_queue_waits(&waits), (WAIT_OTHER, 0));

        record_copy_wait(&waits, 0b1000);
        assert_eq!(take_queue_waits(&waits), (WAIT_COPY, 0b1000));
        assert_eq!(take_queue_waits(&waits), (0, 0));
    }
}
