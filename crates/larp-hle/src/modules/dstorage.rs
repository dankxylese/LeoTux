//! The console's DirectStorage (`XCRDAPI.dll`): a factory that opens files
//! and creates request queues and status arrays the title polls. Its
//! interfaces have grown since 2020 (new interface ids, new slots); the
//! slots here are the ones the title calls, read from its call
//! sites. Slots nobody has needed yet log their offset.
//!
//! Submitted requests of every queue run on one pool of workers, as the
//! console's hardware runs them: in parallel, started in queue order,
//! queues served by weighted round robin over their priorities (about 10x
//! per level, counted in bytes), with at most the staging buffer's worth of
//! compressed source in flight. Each request reads its source (a file or
//! memory), inflates zlib data and/or unpacks BCPack data, and writes the
//! destination, an address (a request whose destination is physical pages
//! fails, [`execute`]). Requests of one queue whose sources are contiguous in
//! the same file share one read when `LARP_DSTORAGE_COALESCE` is on
//! ([`Merge`], [`Group`]); otherwise the read path is one read a request.
//! Completion is what stays
//! in order: a status entry is written once every request enqueued before
//! it on its queue has finished, with the first failure (in queue order)
//! since the previous status entry, or success.
//!
//! A BCPack request from a file is served from the decoded-result store
//! when it holds the same request's bytes, and its decoded bytes are kept
//! there when not ([`store`]); every other request is decoded.
//! Diagnostics builds count the requests and their time ([`stats`]).
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, c_char, c_void};
use std::os::windows::fs::FileExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;
#[cfg(test)]
use std::sync::atomic::AtomicI64;

use larp_formats::bcpack::{self, Tables};
use larp_gpu::mips::Destination;

mod destinations;
mod stats;
mod store;

use stats::{Phase, Served, Split, Stamp};

use super::xasync::{E_INVALIDARG, E_NOTIMPL, E_PENDING};
use super::xgameruntime::{Guid, HRESULT, Methods, Object, S_OK, add_ref, missing, put};
use crate::{HleModule, hle_export};

/// The factory interface the title asks for.
const FACTORY: Guid = Guid::new(
    0x6295_9d11,
    0xd45f,
    0x4884,
    [0xa0, 0xa3, 0xf7, 0x86, 0x2e, 0xa2, 0x43, 0xae],
);
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_HANDLE_EOF)`: the source ends early.
const END_OF_FILE: HRESULT = 0x8007_0026_u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_INVALID_DATA)`: a bad compressed stream.
const INVALID_DATA: HRESULT = 0x8007_000D_u32 as i32;
/// What a request reports when running it panicked on a worker
/// (`execute_guarded`, `landed_guarded`): the worker fails it with this
/// rather than dying and leaving its lane's staging held, its status
/// unwritten and `close_lane` waiting on its `running` set forever.
/// `E_FAIL`: the panic is a fault on our side, not something wrong with
/// the title's request, so it is not reported as `E_INVALIDARG`.
const WORKER_PANICKED: HRESULT = E_FAIL;

type Out = *mut *mut c_void;

static FACTORY_OBJECT: Object = Object::new("dstorage factory", &FACTORY_VTABLE);

pub extern "system" fn DStorageGetFactory(iid: *const Guid, out: Out) -> HRESULT {
    // SAFETY: the title passes a GUID (null tolerated).
    match unsafe { iid.as_ref() } {
        Some(&iid) if iid == FACTORY => {
            put(out, std::ptr::from_ref(&FACTORY_OBJECT).cast_mut().cast())
        }
        iid => {
            tracing::warn!(iid = ?iid.map(Guid::to_string), "DStorageGetFactory: unknown interface");
            E_NOINTERFACE
        }
    }
}

/// One of our objects with state: the runtime's object header (method
/// table first), a reference count, then `T`.
#[repr(C)]
struct Instance<T> {
    base: Object,
    refs: AtomicU32,
    state: T,
}

impl<T> Instance<T> {
    fn create(base: Object, state: T) -> *mut c_void {
        Box::into_raw(Box::new(Instance {
            base,
            refs: AtomicU32::new(1),
            state,
        }))
        .cast()
    }
}

extern "system" fn add_ref_instance<T>(this: *const Instance<T>) -> u32 {
    // SAFETY: an instance we created and the title still holds.
    unsafe { &*this }.refs.fetch_add(1, Ordering::Relaxed) + 1
}

extern "system" fn release<T>(this: *mut Instance<T>) -> u32 {
    // SAFETY: as above.
    let left = unsafe { &*this }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // SAFETY: the last reference; created by `Instance::create`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

fn iid_text(iid: *const Guid) -> String {
    // SAFETY: the title passes a GUID (null tolerated).
    unsafe { iid.as_ref() }.map_or_else(|| "null".into(), Guid::to_string)
}

/// `HRESULT_FROM_WIN32` of a host error.
fn from_win32(error: &std::io::Error) -> HRESULT {
    error
        .raw_os_error()
        .map_or(E_INVALIDARG, |e| (0x8007_0000 | (e as u32 & 0xffff)) as i32)
}

// The factory.

type Factory = *const Object;

/// Opens `path` for reading; the file object owns the handle.
extern "system" fn open_file(_: Factory, path: *const u16, iid: *const Guid, out: Out) -> HRESULT {
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    if path.is_null() {
        return E_INVALIDARG;
    }
    // Goes through `files`, so paths on our virtual drives work too.
    let handle = super::files::CreateFileW(
        path,
        GENERIC_READ,
        FILE_SHARE_READ,
        std::ptr::null(),
        OPEN_EXISTING,
        0,
        std::ptr::null_mut(),
    );
    // SAFETY: the title passes a NUL-terminated path.
    let name = unsafe {
        let len = (0..).take_while(|&i| *path.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(path, len))
    };
    if handle as isize == -1 {
        let error = std::io::Error::last_os_error();
        tracing::warn!(path = name, %error, "dstorage: opening a file failed");
        return from_win32(&error);
    }
    // SAFETY: a handle we just opened and nobody else owns.
    let file = unsafe { std::fs::File::from_raw_handle(handle) };
    // What the volume answers, and — with the host's device class — what the
    // arm comes to. A failed query is not an answer: `auto` takes a handle
    // per worker then, unless the host said the device is spinning.
    let answer = seek_penalty(&file);
    let switch = applied_seek_switch();
    let (resolved, first_reader) = resolution_for(&file, switch.arm, answer);
    tracing::debug!(
        path = name,
        iid = iid_text(iid),
        seek_penalty = ?answer,
        handles = ?resolved.handles,
        "dstorage: file opened"
    );
    if !FIRST_OPEN.swap(true, Ordering::Relaxed) {
        let asked = match answer {
            Some(false) => "reports no seek penalty".to_string(),
            Some(true) => "reports a seek penalty".to_string(),
            None => "could not be asked whether it pays for seeks (the ioctl failed)".to_string(),
        };
        tracing::info!(
            "dstorage read handles: the volume under {name} {asked}; the host's device class is {}; {}",
            applied_device_class().word(),
            stats::seek_clause(switch, resolved)
        );
    }
    let id = store::FileId::of(&name, &file);
    let state = File::new(file, resolved.handles, id);
    // The handle the resolution probed is the pool's first reader, so the
    // proof that one can be opened is not thrown away.
    if let Some(reader) = first_reader {
        state.readers.lock().unwrap_or_else(|e| e.into_inner()).push(reader);
    }
    let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
    put(out, file)
}

/// The arm the pool's first file settles, and the handle that settled it (a
/// handle per worker is the only arm whose feasibility the host decides, so
/// it is the only one probed). Every later file is given the same arm, which
/// is what makes the start line's clause the pool's and not one file's.
///
/// A probe that is refused is not an error: the file keeps the handle it has,
/// a warning names the limit, and — for `auto`, whose arm this open decided —
/// the start line says the pool is on one handle and why. `none` keeps its
/// per-file fallback, so the line still says the arm it forced. Nothing here
/// can fail an open.
fn resolution_for(
    file: &std::fs::File,
    arm: SeekArm,
    answer: Option<bool>,
) -> (ResolvedSeek, Option<std::fs::File>) {
    if let Some(resolved) = RESOLVED.get() {
        return (*resolved, None);
    }
    let device = applied_device_class();
    // The intent first, so a handle is only probed for where it would be used:
    // `seek` and `auto`-on-a-spinning-disk never pay for one.
    let intent = resolve_seek(arm, answer, device, ReaderProbe::NotProbed);
    let probe = if intent.handles == Handles::PerWorker { reopen(file) } else { None };
    let probed = match &probe {
        Some(_) => ReaderProbe::Opened,
        None if intent.handles == Handles::PerWorker => ReaderProbe::Refused,
        None => ReaderProbe::NotProbed,
    };
    let resolved = resolve_seek(arm, answer, device, probed);
    if resolved.why == SeekWhy::ReaderLimit {
        // A warning and not a debug line: an arm that asked for a handle per
        // worker and got one handle is a result, and a release log keeps
        // warnings. It names the reason, because the limit is the host's.
        tracing::warn!(
            error = %std::io::Error::last_os_error(),
            "dstorage: a handle per worker could not be opened for a file (the host's open-handle \
             limit); its reads go through the one handle, and the start line names the pool's arm"
        );
    }
    // `none` keeps the per-file fallback it has always had: the file whose
    // handle was refused reads through its one handle (`File::new` above),
    // and the next file tries again — so a refusal that was about one file
    // costs that file and nothing else, and the start line still says the arm
    // the switch forced. `auto` settles the pool instead: its arm was a
    // decision this open made, and the line has to say what it came to.
    let settled = if arm == SeekArm::NoSeek && resolved.why == SeekWhy::ReaderLimit {
        ResolvedSeek { handles: Handles::PerWorker, why: SeekWhy::Forced }
    } else {
        resolved
    };
    // Set once, by the first file: a later open does not move the arm the
    // line has already described.
    let _ = RESOLVED.set(settled);
    (resolved, probe)
}

/// Whether the first file has been opened: one line a run, naming the volume's
/// answer and the arm the files read through (`LARP_DSTORAGE_SEEK_PENALTY`).
/// The pool's start line names the switch; this names what the files were
/// opened with, which is the same arm and the answer behind it.
static FIRST_OPEN: AtomicBool = AtomicBool::new(false);

/// `(capacity, name, iid, out)`.
extern "system" fn create_status_array(
    _: Factory,
    capacity: u32,
    name: *const c_char,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    tracing::debug!(
        capacity,
        name = text(name),
        iid = iid_text(iid),
        "dstorage: status array"
    );
    let entries = (0..capacity).map(|_| AtomicI32::new(S_OK)).collect();
    let array = Instance::create(
        Object::new("dstorage status array", &STATUS_VTABLE),
        StatusArray { entries },
    );
    put(out, array)
}

/// The queue's description: as in 2020 (source type, capacity, priority,
/// name), plus a field the title sets to 1.
#[repr(C)]
struct QueueDesc {
    source_type: u64,
    capacity: u16,
    priority: i8,
    name: *const c_char,
    unknown: u64,
}

extern "system" fn create_queue(
    _: Factory,
    desc: *const QueueDesc,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    // SAFETY: the title passes its description (null tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    let name = text(desc.name);
    tracing::debug!(
        source = desc.source_type,
        capacity = desc.capacity,
        priority = desc.priority,
        name,
        unknown = desc.unknown,
        iid = iid_text(iid),
        "dstorage: queue"
    );
    let Some(scheduler) = scheduler() else {
        return E_OUTOFMEMORY;
    };
    let mut lanes = scheduler.lock();
    let id = lanes.next_id;
    lanes.next_id += 1;
    let lane = Lane::new(desc.priority, desc.capacity);
    lanes.lanes.insert(id, lane);
    drop(lanes);
    put(
        out,
        Instance::create(Object::new("dstorage queue", &QUEUE_VTABLE), Queue { id }),
    )
}

fn staging_override() -> Option<u64> {
    #[cfg(test)]
    match STAGING_TEST.load(Ordering::Relaxed) {
        0 => return None,
        bytes if bytes > 0 => return Some(bytes as u64),
        _ => {}
    }
    static BYTES: OnceLock<Option<u64>> = OnceLock::new();
    *BYTES.get_or_init(|| {
        std::env::var("LARP_DSTORAGE_STAGING_MB")
            .or_else(|_| std::env::var("DARNER_DSTORAGE_STAGING_MB"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|mb| mb.clamp(16, 512) << 20)
    })
}

/// The staging override a test has put in the environment's place (tests
/// only): `-1` the environment's, `0` none, else the bytes. The switch is read
/// once and latched, so a test of the start line's source cannot set it in the
/// environment — this is what `store_stats` and `mipstore::on` do for theirs,
/// and it is what lets the test name the arm it is proving.
#[cfg(test)]
static STAGING_TEST: AtomicI64 = AtomicI64::new(-1);

/// Puts a staging override in the environment's place, for one test: `None`
/// restores the environment's, `Some(None)` forces none, `Some(Some(bytes))`
/// forces that size. Tests only, and taken with the module's serial slate
/// (`start_line_tests::Slate`).
#[cfg(test)]
fn set_staging_for_test(staging: Option<Option<u64>>) {
    STAGING_TEST.store(
        match staging {
            None => -1,
            Some(None) => 0,
            Some(Some(bytes)) => bytes.min(i64::MAX as u64) as i64,
        },
        Ordering::Relaxed,
    );
}

/// The pool's worker priority: `LARP_DSTORAGE_PRIORITY`'s arm.
///
/// The pool ran its workers at `THREAD_PRIORITY_BELOW_NORMAL` from the import,
/// on the theory that a pool below the title cannot take the frame's CPU. Under
/// Wine a Windows priority becomes a Linux nice value and therefore an I/O
/// scheduling weight: a below-normal pool loses the disk to the title's own
/// normal-priority threads, which is not what that theory assumed. The runs of
/// 2026-12-11 measured the pool inside its timed phases for 29–40 % of the wall
/// at 4 % of that wall as CPU, 26 % of thread samples in kernel `D`, ten cores
/// idle (`logs/2026-12-11-run-stutter-cpu2.md`, `-run-stutter-sda.md`). A
/// sibling project forked from the same base (`skuza-oss/vodka`) changed this
/// one line to `THREAD_PRIORITY_NORMAL` and its changelog records
/// "DirectStorage audio/streaming slowdown on busy CPUs (#185)" as fixed by it.
///
/// So `normal` is the default and `below` keeps the old arm for an A/B; the
/// pool's start line names the one applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WorkerPriority {
    Below,
    Normal,
}

impl WorkerPriority {
    /// The switch's word for it: what the pool's start line prints.
    const fn word(self) -> &'static str {
        match self {
            WorkerPriority::Below => "below",
            WorkerPriority::Normal => "normal",
        }
    }
}

/// `LARP_DSTORAGE_PRIORITY`'s word to the pool's priority: `below` (any case,
/// trimmed) is the old arm; `normal`, an unset or empty value and every word
/// the switch does not know are `normal`, the default — a typo cannot move the
/// pool on a run that meant to leave it alone.
///
/// Pure, so the switch's grammar is tested off the device; the
/// `SetThreadPriority` call that applies it is in a worker and is not (`work`).
fn worker_priority(word: Option<&str>) -> WorkerPriority {
    match word.map(str::trim) {
        Some(word) if word.eq_ignore_ascii_case("below") => WorkerPriority::Below,
        _ => WorkerPriority::Normal,
    }
}

/// The priority the pool's workers were started at: the switch read once, where
/// the pool is made, and handed to every worker. The value the start line names
/// (`stats::start_line_for`) is this one, so the line cannot state an arm the
/// workers were not started at, and nothing on a read's path reads it.
fn applied_priority() -> WorkerPriority {
    static APPLIED: OnceLock<WorkerPriority> = OnceLock::new();
    *APPLIED.get_or_init(|| {
        let word = std::env::var("LARP_DSTORAGE_PRIORITY").ok();
        worker_priority(word.as_deref())
    })
}

/// `LARP_DSTORAGE_SEEK_PENALTY`'s arms: whether a file's reads go through a
/// handle of their own per worker, or through the one handle the file was
/// opened with.
///
/// A synchronous file object serves one read at a time, so every worker
/// reading an archive through the handle the factory opened waits for the
/// others' reads. Upstream measured what that costs (`larpcity/larp`
/// 447b9cb1, on NVMe, four cold-cache runs an arm): 0.54 → 0.12 ms per
/// request, Submit-to-completion p99 329 → 89 ms, inflate unchanged. Its
/// guard was the volume's own answer to whether it pays for seeks, and under
/// Wine that ioctl fails with `ERROR_NOT_SUPPORTED` (measured 2026-12-09),
/// which is where this tree closed the port: `seek_penalty` was `None`,
/// nothing opened a reader, and the port read as inert.
///
/// [`SeekArm::Auto`] no longer takes that failure for an answer. A volume
/// that could not be asked is not a volume that pays for seeks: one handle
/// for the pool is the arm a device that does *not* pay for seeks cannot
/// afford (this tree's own comment on `File::readers`, and 19.9 ms a pread
/// against a 0.3 ms floor in the 2026-12-12 dig), so [`resolve_seek`] takes
/// a handle per worker unless something answers that the device is
/// rotational. Two things can: `LARP_DSTORAGE_DEVICE`, which the launcher
/// reads off `/sys/block/<dev>/queue/rotational` on the host — the same
/// question, asked where Wine cannot lose the call — and the volume's own
/// property where a host answers it. The switch stays the A/B lever over
/// both, and the pool's start line prints which arm it got and why.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SeekArm {
    /// Whichever arm fits the device: the host's device class first, the
    /// volume's answer where the host gave none, and a handle per worker
    /// where neither answered (see [`resolve_seek`]).
    Auto,
    /// A handle per worker, whatever the volume answers: the arm under
    /// measurement.
    NoSeek,
    /// One handle for the pool, whatever the volume answers: the negative
    /// control, and what `auto` used to do here.
    Seek,
}

impl SeekArm {
    /// The switch's words, in the order its refusals list them.
    const WORDS: [&'static str; 3] = ["auto", "none", "seek"];

    /// The switch's word for it: what the pool's start line prints.
    const fn word(self) -> &'static str {
        match self {
            SeekArm::Auto => "auto",
            SeekArm::NoSeek => "none",
            SeekArm::Seek => "seek",
        }
    }
}

/// The handles a file's workers read through: the one the file was opened
/// with, or one each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Handles {
    One,
    PerWorker,
}

/// What the host says the device the store lives on is, asked where the
/// question is free: `/sys/block/<dev>/queue/rotational`, read by the
/// launcher at launch and handed in as `LARP_DSTORAGE_DEVICE`. Under Wine
/// there is no other honest way to ask — the volume's own property is the
/// ioctl Wine refuses (`seek_penalty`), and a file handle cannot be followed
/// to a block device from inside the guest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DeviceClass {
    /// The host was not asked, or would not say.
    Unknown,
    /// A spinning disk: reads side by side pay for seeks.
    Rotational,
    /// Solid state: nothing to pay for; a handle per worker is free.
    SolidState,
}

impl DeviceClass {
    /// The word `LARP_DSTORAGE_DEVICE` carries, as the launcher writes it.
    fn from_word(word: Option<&str>) -> Self {
        match word.map(str::trim) {
            Some(word) if word.eq_ignore_ascii_case("ssd") => DeviceClass::SolidState,
            Some(word) if word.eq_ignore_ascii_case("hdd") => DeviceClass::Rotational,
            _ => DeviceClass::Unknown,
        }
    }

    /// What the start line calls it when it says the host answered.
    const fn word(self) -> &'static str {
        match self {
            DeviceClass::Unknown => "unknown",
            DeviceClass::Rotational => "hdd",
            DeviceClass::SolidState => "ssd",
        }
    }
}

/// Whether a handle of its own could be opened for a worker: the one part of
/// the arm the host decides rather than the switch. A pool at its open-handle
/// limit cannot have one, and a run must not fail to start over it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ReaderProbe {
    /// Not asked — the arm would not use a handle, or no file was opened yet.
    NotProbed,
    /// One opened, and it is the pool's first reader.
    Opened,
    /// The host refused one.
    Refused,
}

/// Why the files got the handles they got: a value, not a string, so the
/// reason is decided with the arm and the line that prints it cannot drift
/// from it. `stats::seek_clause` is the only place it becomes words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SeekWhy {
    /// `none` or `seek`: the switch named the arm.
    Forced,
    /// The volume answered that it pays for seeks.
    VolumeSeekPenalty,
    /// The volume answered that it does not.
    VolumeNoSeekPenalty,
    /// The host's device class says the device is spinning.
    DeviceRotational,
    /// The host's device class says the device is solid state.
    DeviceSolidState,
    /// The volume could not be asked and the host did not say: a handle per
    /// worker, the arm a failed query does not argue against.
    QueryFailed,
    /// A handle per worker would not open (the host's handle limit): one
    /// handle, so the run starts.
    ReaderLimit,
    /// No file had been opened when the line was printed, so nothing was
    /// asked yet. The arm is still a handle per worker: the one a file that
    /// opens later is given.
    NotAskedYet,
}

/// The arm as resolved, and why.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ResolvedSeek {
    handles: Handles,
    why: SeekWhy,
}

/// What the switch and the device came to: a pure function of the arm, what
/// the volume answered, what the host says the device is, and whether a
/// handle of its own could be opened.
///
/// Pure because the files are the title's: a decision tested only by a run is
/// a decision tested by nothing until the run, and this one changes the read
/// path of every archive the title streams.
///
/// `auto` asks the host's device class first — it is the question the ioctl
/// was trying to ask, answered off sysfs where Wine cannot refuse the call —
/// then the volume's own property, and then takes a handle per worker: a
/// failed query says nothing about the device, and the arm a failed query
/// must not leave behind is the one that serialises ten workers on an SSD.
/// `none` and `seek` are the forced arms: the device neither moves nor
/// silences them, and a handle that will not open leaves `none` on one
/// handle with the reason recorded rather than the run failed.
fn resolve_seek(arm: SeekArm, answer: Option<bool>, device: DeviceClass, probe: ReaderProbe) -> ResolvedSeek {
    let (handles, why) = match arm {
        SeekArm::NoSeek => (Handles::PerWorker, SeekWhy::Forced),
        SeekArm::Seek => (Handles::One, SeekWhy::Forced),
        SeekArm::Auto => match device {
            DeviceClass::SolidState => (Handles::PerWorker, SeekWhy::DeviceSolidState),
            DeviceClass::Rotational => (Handles::One, SeekWhy::DeviceRotational),
            DeviceClass::Unknown => match answer {
                Some(true) => (Handles::One, SeekWhy::VolumeSeekPenalty),
                Some(false) => (Handles::PerWorker, SeekWhy::VolumeNoSeekPenalty),
                None => (Handles::PerWorker, SeekWhy::QueryFailed),
            },
        },
    };
    // Fail closed, and never fail the run: an arm that wanted a handle per
    // worker but could not open one keeps the handle the file already has.
    if handles == Handles::PerWorker && probe == ReaderProbe::Refused {
        return ResolvedSeek { handles: Handles::One, why: SeekWhy::ReaderLimit };
    }
    ResolvedSeek { handles, why }
}

/// `LARP_DSTORAGE_DEVICE`: the host's answer to what the store's device is,
/// read once. Unset is [`DeviceClass::Unknown`] and is not a fault — a host
/// that did not say leaves `auto` on the volume's property, and then on its
/// own default.
fn applied_device_class() -> DeviceClass {
    static APPLIED: OnceLock<DeviceClass> = OnceLock::new();
    *APPLIED.get_or_init(|| {
        let word = std::env::var("LARP_DSTORAGE_DEVICE").ok();
        let device = DeviceClass::from_word(word.as_deref());
        if device == DeviceClass::Unknown && word.as_deref().is_some_and(|word| !word.trim().is_empty()) {
            // Loud once, and in a release log: the start line's reason reads
            // the same either way ("the host did not say"), and a run whose
            // launcher meant to say something should not read as one that
            // said nothing.
            tracing::warn!(
                word = ?word,
                "LARP_DSTORAGE_DEVICE: none of ssd, hdd; the store's device class is not known here"
            );
        }
        device
    })
}

/// What the first file's open settled, and what every later file is given:
/// one arm a pool, decided once, so the start line's clause is the arm the
/// files read through and not one file's.
static RESOLVED: OnceLock<ResolvedSeek> = OnceLock::new();

/// The arm the files were given, or — before any file is opened — the arm
/// one would be given: nothing is asked of a volume with no file, so that
/// case says so ([`SeekWhy::NotAskedYet`]) instead of claiming a query
/// failed.
fn resolved_seek() -> ResolvedSeek {
    if let Some(resolved) = RESOLVED.get() {
        return *resolved;
    }
    let arm = applied_seek_switch().arm;
    let device = applied_device_class();
    if arm == SeekArm::Auto && device == DeviceClass::Unknown {
        return ResolvedSeek { handles: Handles::PerWorker, why: SeekWhy::NotAskedYet };
    }
    resolve_seek(arm, None, device, ReaderProbe::NotProbed)
}

/// `LARP_DSTORAGE_SEEK_PENALTY`'s word and what it came to: the arm, and the
/// word it refused when it was none of them.
#[derive(Debug)]
struct SeekSwitch {
    arm: SeekArm,
    /// The value as given, when it named no arm (`None`: unset, empty, or one
    /// of the three). The arm is [`SeekArm::Auto`] then, and the pool's start
    /// line names the refusal, so a run says which word it could not use.
    refused: Option<String>,
}

/// `LARP_DSTORAGE_SEEK_PENALTY`'s word to the arm: `none` and `seek` (any
/// case, trimmed) are the forced arms; `auto`, an unset or empty value are
/// the arm that fits the device; every other word is refused — `auto` with
/// the refusal kept for the start line — so a typo never enters an arm under
/// measurement.
///
/// Pure, so the switch's grammar is tested off the device; the files that act
/// on it are opened by the title and are not.
fn seek_switch(word: Option<&str>) -> SeekSwitch {
    let Some(raw) = word else {
        return SeekSwitch { arm: SeekArm::Auto, refused: None };
    };
    let said = raw.trim();
    match SeekArm::WORDS.iter().copied().find(|w| w.eq_ignore_ascii_case(said)) {
        Some("none") => SeekSwitch { arm: SeekArm::NoSeek, refused: None },
        Some("seek") => SeekSwitch { arm: SeekArm::Seek, refused: None },
        Some(_) => SeekSwitch { arm: SeekArm::Auto, refused: None },
        None if said.is_empty() => SeekSwitch { arm: SeekArm::Auto, refused: None },
        None => SeekSwitch { arm: SeekArm::Auto, refused: Some(raw.to_owned()) },
    }
}

/// The switch read once, where the pool is made or the first file opened,
/// and handed to every file: nothing on a read's path reads the environment.
/// The value the start line names (`stats::start_line_for`) is this one, so
/// the line cannot state an arm the files were not given.
fn applied_seek_switch() -> &'static SeekSwitch {
    static APPLIED: OnceLock<SeekSwitch> = OnceLock::new();
    APPLIED.get_or_init(|| {
        let word = std::env::var("LARP_DSTORAGE_SEEK_PENALTY").ok();
        let switch = seek_switch(word.as_deref());
        if let Some(refused) = &switch.refused {
            // Loud, and in a release log: a word the switch does not know
            // never enters an arm under measurement, and the run says so
            // rather than reading as the arm the typo meant.
            tracing::error!(
                "LARP_DSTORAGE_SEEK_PENALTY: {refused:?} is none of {}; the read path stays as it was (one handle per file)",
                SeekArm::WORDS.join(", ")
            );
        }
        switch
    })
}

// Coalescing.

/// The switch's most a merge may reach, its least and its ceiling: 256 KiB,
/// 64 KiB and 8 MiB.
const MERGE_BYTES: u64 = 256 << 10;
const MERGE_BYTES_MIN: u64 = 64 << 10;
const MERGE_BYTES_MAX: u64 = 8 << 20;
/// The switch's default wait cap and its ceiling: 2 ms, and one second.
const MERGE_WAIT_US: u64 = 2_000;
const MERGE_WAIT_MAX_US: u64 = 1_000_000;

/// `LARP_DSTORAGE_COALESCE`'s bounds: the most bytes one read may cover, and
/// the longest a head-of-queue request may have waited before it takes the
/// requests behind it in. `bytes` of zero is the switch off, and then the read
/// path is the one it has always had — one read a request.
///
/// The merge is one read for the requests of one queue that are **contiguous in
/// the file they read** and must read it ([`mergeable`] leaves out what the
/// decoded store may serve) — the title's streaming batches are contiguous, ask
/// after ask —
/// because that is the shape the device and the kernel's readahead both want
/// and the shape a burst of 33.8 KB preads is not: fourlanes-2 read 2,089,390
/// of them at a mean 33.8 KB, `read` 80.1 % of the phase wall, and the windows
/// where the pool was inside `pread` (16:28:06, 5.8 of 10 workers) are the ones
/// this switch is for (`run-dirs/fleet/2026-12-12-stream-freeze-dig.md`). It
/// is not a lever on the run's 2–4 s stops: those are memory and one SATA SSD,
/// with the pool stopped, not its read shape.
///
/// Two bounds keep it honest, and both are the *head's*:
/// - the byte cap, so the read a request waits for is bounded;
/// - the wait cap, so a request that has already waited past it reads alone
///   rather than having its own read grown by its neighbours' bytes.
///
/// Nothing waits for a neighbour to arrive: a group is built from what is
/// already submitted and queued when its head starts. The head's own bytes are
/// at the front of the span, so a merge never reorders the queue, and a group
/// that cannot be read (a span past the file's end, a failing read) falls back
/// to one read a request — see [`read_span`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Merge {
    /// Bytes one merged read may cover: zero is the switch off.
    bytes: u64,
    /// Microseconds a head may have waited in its queue before it takes no
    /// neighbour at all.
    wait_us: u64,
}

impl Merge {
    /// The switch off: every request reads its own source.
    const OFF: Merge = Merge { bytes: 0, wait_us: 0 };

    /// Whether a merge may be made at all.
    fn on(&self) -> bool {
        self.bytes > 0
    }
}

/// `LARP_DSTORAGE_COALESCE` and its two numbers to the bounds: an off word, an
/// unset value and a word no switch knows are off; `1`, `on`, `true` and `yes`
/// are on, with the caps from `LARP_DSTORAGE_COALESCE_KB` and
/// `LARP_DSTORAGE_COALESCE_WAIT_US`. A number that cannot be read is the
/// default, warned about — the caps are bounds on an arm already asked for,
/// not the arm itself, so a typo in one does not silently turn the merge off
/// while the start line prints the cap it applied.
///
/// Pure, so the switch's grammar is tested off the device; the `OnceLock` that
/// reads the environment is [`applied_merge`].
fn merge_limits(switch: Option<&str>, bytes: Option<&str>, wait_us: Option<&str>) -> Merge {
    if !coalesce_word(switch) {
        return Merge::OFF;
    }
    Merge {
        bytes: merge_number(
            "LARP_DSTORAGE_COALESCE_KB",
            bytes,
            (MERGE_BYTES_MIN >> 10, MERGE_BYTES_MAX >> 10),
            MERGE_BYTES >> 10,
        ) << 10,
        wait_us: merge_number(
            "LARP_DSTORAGE_COALESCE_WAIT_US",
            wait_us,
            (0, MERGE_WAIT_MAX_US),
            MERGE_WAIT_US,
        ),
    }
}

/// The switch's word: the four on words, any case and surrounded by space, are
/// on; every other value — including a word no switch knows — is off, with the
/// refusal said. Fail-closed on purpose: a typo cannot put a run into an arm
/// under measurement.
fn coalesce_word(word: Option<&str>) -> bool {
    const WORDS: [&str; 8] = ["1", "true", "on", "yes", "0", "false", "off", "no"];
    match larp_core::switch::word_in("LARP_DSTORAGE_COALESCE", word.map(std::ffi::OsStr::new), &WORDS) {
        Some(word) => matches!(word, "1" | "true" | "on" | "yes"),
        None => false,
    }
}

/// A cap from its switch's text, clamped into `(least, most)`: the default
/// where the value is unset, empty or no number (warned about), so the start
/// line's figure is always a cap the pool actually runs with.
fn merge_number(name: &str, value: Option<&str>, (least, most): (u64, u64), default: u64) -> u64 {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return default;
    };
    match value.parse::<u64>() {
        Ok(number) => number.clamp(least, most),
        Err(_) => {
            tracing::warn!("{name}: {value:?} is no number of bytes or microseconds; {default} instead");
            default
        }
    }
}

/// The merge this process's pool runs with: the switch read once, where the
/// pool is made, and handed to its `Lanes` — nothing on a read's path reads the
/// environment. The value the start line names (`stats::start_line_for`) is
/// this one, so the line cannot state limits the pool was not given.
fn applied_merge() -> Merge {
    static APPLIED: OnceLock<Merge> = OnceLock::new();
    *APPLIED.get_or_init(|| {
        let switch = std::env::var("LARP_DSTORAGE_COALESCE").ok();
        let bytes = std::env::var("LARP_DSTORAGE_COALESCE_KB").ok();
        let wait = std::env::var("LARP_DSTORAGE_COALESCE_WAIT_US").ok();
        merge_limits(switch.as_deref(), bytes.as_deref(), wait.as_deref())
    })
}

/// A request's source as a merge sees it: the file it reads, where its source
/// starts, and how many bytes it asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Source {
    file: usize,
    offset: u64,
    bytes: u64,
}

impl Source {
    /// Where this source ends: a neighbour starting here is contiguous.
    fn end(&self) -> u64 {
        self.offset.saturating_add(self.bytes)
    }
}

/// Whether `next` may be read by the same read as a merge that already covers
/// `merged` bytes of `file` and ends at `end` (the head's own source when the
/// merge is the head alone): the same file, a source starting exactly at
/// `end`, something to read, and a merge that stays within `max`.
///
/// Contiguity and not nearness, because a gap would have to be read into the
/// same buffer — bytes nobody asked for — and an overlap would put the same
/// bytes in it twice. The first request that does not fit ends the merge: the
/// queue is never re-ordered to find a smaller one behind it.
fn joins(end: u64, merged: u64, next: Source, file: usize, max: u64) -> bool {
    next.file == file
        && next.bytes > 0
        && next.offset == end
        && merged.saturating_add(next.bytes) <= max
}

/// Whether a request may join a merged read at all: a file source with bytes to
/// read, and no BCPack stage.
///
/// The BCPack exclusion is the decoded-result store's: a BCPack request from a
/// file may be served from it with **no read at all**, and a merged span read
/// for bytes a hit then ignores would be traffic nobody asked for. The store
/// cannot answer "is this one in me" without doing the read, so the merge stays
/// out of the requests it may serve, and what is left — plain and zlib reads —
/// is what a cold burst is made of.
fn mergeable(request: &Request) -> bool {
    request.file_source().is_some() && request.options & BCPACK == 0 && request.source_size > 0
}

/// Whether a head that has waited `waited_us` in its queue takes a neighbour at
/// all: past the cap it reads alone, so a read that must not wait is not made
/// to wait for its neighbours' bytes. This is the whole of what a merge can add
/// to a head's wait — nothing is held back waiting for a neighbour to arrive.
fn takes_neighbours(waited_us: u64, cap_us: u64) -> bool {
    waited_us <= cap_us
}

/// Bytes one read brought in for a group of requests, and where in the file
/// they start: each request takes its own range out of them, and one whose
/// range they do not cover reads the file itself.
#[derive(Clone, Copy)]
struct Prefetched<'a> {
    base: u64,
    bytes: &'a [u8],
}

impl<'a> Prefetched<'a> {
    /// The bytes of a source at `offset` of `len`, where this read covers them
    /// — `None` where it does not, which sends that request down the read path
    /// it has always had. Never bytes that are not the request's own.
    fn slice(&self, offset: u64, len: u64) -> Option<&'a [u8]> {
        let start = usize::try_from(offset.checked_sub(self.base)?).ok()?;
        let end = start.checked_add(usize::try_from(len).ok()?)?;
        self.bytes.get(start..end)
    }
}

/// The title asks for 32 MiB and stops if this fails.
extern "system" fn set_staging_buffer_size(_: Factory, size: u32) -> HRESULT {
    let effective = staging_override().unwrap_or_else(|| u64::from(size));
    tracing::debug!(requested = size, effective, "dstorage: staging buffer size");
    if let Some(scheduler) = scheduler() {
        let mut lanes = scheduler.lock();
        // The environment wins over the title wherever it is set, so the
        // title's request is only the size in force when it is not.
        let from = match staging_override() {
            Some(_) => StagingFrom::Environment,
            None => StagingFrom::Title,
        };
        // A generation bumped only where the description actually moves: the
        // per-second tick reads it to print the line again (`stats::
        // start_line_for`), and a title re-asking the same size prints none.
        if lanes.staging != effective || lanes.staging_from != from {
            lanes.staging = effective;
            lanes.staging_from = from;
            STAGING_GENERATION.fetch_add(1, Ordering::Relaxed);
        }
    }
    S_OK
}

fn text(name: *const c_char) -> String {
    if name.is_null() {
        return String::new();
    }
    // SAFETY: a NUL-terminated name from the title.
    unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

static FACTORY_VTABLE: Methods<16> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),            // 0x18 (2020: queue creation)
    open_file as *const (),               // 0x20
    create_status_array as *const (),     // 0x28
    missing::<6> as *const (),            // 0x30 (2020: CPU affinity)
    missing::<7> as *const (),            // 0x38 (2020: debug flags)
    set_staging_buffer_size as *const (), // 0x40
    missing::<9> as *const (),
    create_queue as *const (), // 0x50
    missing::<11> as *const (),
    missing::<12> as *const (),
    missing::<13> as *const (),
    missing::<14> as *const (),
    missing::<15> as *const (),
]);

// Files.

// How many times this thread has asked the host a file's length: what proves
// the length is asked once, at the first read, and not before every one
// (upstream 3771517c). A thread's own count, so a test reads its own reads
// only, whatever else runs beside it.
#[cfg(test)]
std::thread_local! {
    static LENGTH_ASKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count_length_ask() {
    LENGTH_ASKS.with(|asks| asks.set(asks.get() + 1));
}

#[cfg(test)]
fn length_asks() -> u32 {
    LENGTH_ASKS.with(std::cell::Cell::get)
}

struct File {
    file: std::fs::File,
    /// Handles the workers read through, reopened from `file` and given back
    /// after each read. A synchronous handle runs one read at a time, so
    /// workers sharing `file` would wait for each other's reads.
    readers: Mutex<Vec<std::fs::File>>,
    /// No more handles are opened: the switch's arm keeps one handle for the
    /// pool, or the host refused to reopen the file. Reads that find no
    /// reader go through `file`, one at a time as before.
    no_readers: AtomicBool,
    /// What the decoded-result store knows it by (`None`: its size and
    /// time could not be read; nothing of it is stored).
    id: Option<store::FileId>,
    /// The file's length, asked by [`File::len`] at the first read and kept
    /// (a simultaneous first read may ask again; the first answer is kept).
    len: OnceLock<u64>,
}

impl File {
    /// A file's reads go through a handle of their own per worker only where
    /// the arm resolved to that ([`ResolvedSeek`]); otherwise the one handle
    /// is kept, and the read path is the one it always was.
    fn new(file: std::fs::File, handles: Handles, id: Option<store::FileId>) -> Self {
        File {
            file,
            readers: Mutex::new(Vec::new()),
            no_readers: AtomicBool::new(handles == Handles::One),
            id,
            len: OnceLock::new(),
        }
    }

    /// The file's length: asked of the host at the first read and kept (a
    /// simultaneous first read may ask again — two workers reaching an unread
    /// file both miss — and the first answer is kept). The title's files are
    /// read-only archives, the same length while open, so the answer cannot go
    /// stale — and under Wine each ask is a wineserver round trip the workers'
    /// reads queue on (upstream measured `dstorage: read the source` at 0.051
    /// -> 1.756 ms a read with ten workers when it was asked before every
    /// read).
    ///
    /// **The one place in this module allowed to call `metadata()` on a file.**
    /// A call site that asks it directly is a per-read round trip again, and
    /// the test counts asks of this function, not asks of the host: it would
    /// notice a call site *replaced* by a bare ask, not a second one *added*
    /// beside this.
    fn len(&self) -> std::io::Result<u64> {
        if let Some(&len) = self.len.get() {
            return Ok(len);
        }
        #[cfg(test)]
        count_length_ask();
        let len = self.file.metadata()?.len();
        Ok(*self.len.get_or_init(|| len))
    }

    /// A handle of its own for one read: a returned one, else `file`
    /// reopened read-only (`None` if the arm keeps one handle or the host
    /// refuses; the read goes through `file` then).
    fn reader(&self) -> Option<std::fs::File> {
        // The latch first: with one handle kept, this is the call's whole
        // cost — one relaxed load — and the read path is untouched.
        if self.no_readers.load(Ordering::Relaxed) {
            return None;
        }
        if let Some(reader) = self.readers.lock().unwrap_or_else(|e| e.into_inner()).pop() {
            return Some(reader);
        }
        match reopen(&self.file) {
            Some(reader) => Some(reader),
            None => {
                if !self.no_readers.swap(true, Ordering::Relaxed) {
                    // A warning and not a debug line: a forced arm that fell back
                    // to one handle is a result, and a release log keeps warnings.
                    tracing::warn!(
                        error = %std::io::Error::last_os_error(),
                        "dstorage: reopening a file for a worker failed; its reads go through the one handle from now on"
                    );
                }
                None
            }
        }
    }
}

/// A handle of its own for one read: `file` reopened read-only. `None` where
/// the host refuses one — an open-handle limit, a share mode, a file that
/// moved — and the caller reads through the handle it already has. Shared by
/// the arm's probe (`resolution_for`) and the read path (`File::reader`), so
/// what the probe proves is what the reads get.
fn reopen(file: &std::fs::File) -> Option<std::fs::File> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, ReOpenFile};
    const GENERIC_READ: u32 = 0x8000_0000;
    // SAFETY: `file` is an open handle; the new one is ours alone.
    let handle = unsafe { ReOpenFile(file.as_raw_handle(), GENERIC_READ, FILE_SHARE_READ, 0) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: a handle we just opened and nobody else owns.
    Some(unsafe { std::fs::File::from_raw_handle(handle) })
}

/// Whether the drive under `file` pays for seeks (a spinning disk), where
/// reads side by side could cost more seeks than they save. `None` if the
/// host can't tell — under Wine it can't: the ioctl fails with
/// `ERROR_NOT_SUPPORTED` (measured 2026-12-09, `docs/knowledge-base/TODO.md`).
///
/// One of the two answers `auto` may act on, and the one Wine never gives:
/// the host's device class (`LARP_DSTORAGE_DEVICE`, read off
/// `/sys/block/<dev>/queue/rotational` by the launcher) is asked first, and
/// this only where the host said nothing (`resolve_seek`). It is kept as the
/// primary answer on a host that answers it natively, and because an answer
/// that disagreed with the host's would be a finding.
fn seek_penalty(file: &std::fs::File) -> Option<bool> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_GUID,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_PROPERTY_QUERY,
        StorageDeviceSeekPenaltyProperty,
    };
    // `\\?\Volume{...}\the\path`: the volume is the part before the 4th `\`.
    let mut path = vec![0u16; 512];
    loop {
        // SAFETY: `path` holds `path.len()` characters.
        let n = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, VOLUME_NAME_GUID)
        } as usize;
        match n {
            0 => return None,
            n if n >= path.len() => path.resize(n + 1, 0),
            n => break path.truncate(n),
        }
    }
    let end = path.iter().enumerate().filter(|&(_, &c)| c == u16::from(b'\\')).nth(3)?.0;
    path.truncate(end);
    path.push(0);
    // SAFETY: a NUL-terminated path; no access is asked, only queries.
    let handle = unsafe {
        CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut())
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: a handle we just opened and nobody else owns; closed on drop.
    let volume = unsafe { std::fs::File::from_raw_handle(handle) };
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut answer = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut size = 0u32;
    // SAFETY: both buffers are the sizes passed; the call is synchronous.
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of_val(&query) as u32,
            (&raw mut answer).cast(),
            size_of_val(&answer) as u32,
            &mut size,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && size as usize >= size_of_val(&answer)).then_some(answer.IncursSeekPenalty)
}

static FILE_VTABLE: Methods<8> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<File> as *const (),
    release::<File> as *const (),
    missing::<3> as *const (),
    missing::<4> as *const (),
    missing::<5> as *const (),
    missing::<6> as *const (),
    missing::<7> as *const (),
]);

// Status arrays.

struct StatusArray {
    entries: Box<[AtomicI32]>,
}

type Array = *mut Instance<StatusArray>;

/// The result of the requests before entry `index`: pending, the first
/// failure, or success.
extern "system" fn status_result(this: Array, index: u32) -> HRESULT {
    // SAFETY: an array we created and the title still holds.
    let entries = &unsafe { &*this }.state.entries;
    entries
        .get(index as usize)
        .map_or(E_INVALIDARG, |e| e.load(Ordering::Acquire))
}

/// The title polls this (entry 0, a `Sleep(1)` loop) and never
/// reads the result itself.
extern "system" fn is_complete(this: Array, index: u32) -> bool {
    status_result(this, index) != E_PENDING
}

static STATUS_VTABLE: Methods<5> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<StatusArray> as *const (),
    release::<StatusArray> as *const (),
    is_complete as *const (),   // 0x18
    status_result as *const (), // 0x20
]);

// Queues.

/// A queue object: its lane in the scheduler.
struct Queue {
    id: u64,
}

impl Drop for Queue {
    fn drop(&mut self) {
        close_lane(self.id);
    }
}

type QueueRef = *const Instance<Queue>;

/// Every queue's requests, run by a pool of workers.
struct Scheduler {
    lanes: Mutex<Lanes>,
    /// Requests to start, or staging space freed.
    work: Condvar,
    /// A request finished (for full queues and `close`).
    finished: Condvar,
}

/// Priority weights per class (low, normal, high and real-time), as the
/// console's: about 10x per level, counted against request sizes.
const PRIORITY_CLASSES: usize = 4;
const COST: [u64; PRIORITY_CLASSES] = [1000, 100, 10, 1];
/// The console's default staging buffer.
const STAGING: u64 = 32 << 20;

/// Where the staging buffer's size came from: the environment's override
/// (`LARP_DSTORAGE_STAGING_MB`, which wins wherever the title asks), the
/// title's `SetStagingBufferSize`, or [`STAGING`] because neither was made.
/// The pool's start line prints it (`stats::start_line`), so an arm can prove
/// from a release log that its switch took.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum StagingFrom {
    Environment,
    Title,
    Default,
}

/// Maximum smaller requests that may bypass a blocked minimum-virtual-time
/// winner before `Lanes::start` pauses bypasses so in-flight staging drains.
const MAX_HOL_BYPASS: usize = 4;

#[derive(Clone, Copy)]
struct BlockedWinner {
    lane: u64,
    seq: u64,
    bypasses: usize,
}

struct Lanes {
    lanes: HashMap<u64, Lane>,
    destinations: destinations::Destinations,
    next_id: u64,
    /// Submission order over all queues.
    next_seq: u64,
    /// Bytes of staging held by running requests, and the limit.
    staged: u64,
    staging: u64,
    /// Where `staging` came from: the pool's start line says so, once a run
    /// (`stats::start_line`). Written where the size is.
    staging_from: StagingFrom,
    /// A start waited for staging space since the last finish.
    starved: bool,
    /// Blocked minimum-virtual-time winner and its bypass count for HoL fairness.
    blocked: Option<BlockedWinner>,
    /// Coalescing's bounds (`LARP_DSTORAGE_COALESCE`), read where the pool was
    /// made: `Merge::OFF` is the read path as it always was.
    merge: Merge,
    /// Starts whose requests have not all finished: what the diagnostics
    /// report counts as running, and the pool's own count of workers busy. One
    /// a start — a merged group is one worker, however many reads it runs.
    in_flight: usize,
    /// Weighted round robin: each class's virtual time (bytes × cost), and
    /// the time of the last start; within a class, the lane clock of the
    /// last start.
    clock: [u64; PRIORITY_CLASSES],
    now: u64,
    lane_now: [u64; PRIORITY_CLASSES],
    /// With `LARP_STORE_STATS`: the pool's figures since the last line
    /// ([`stats::Store`]) — the queue's depth, the bytes and the phases'
    /// charges with them — written only here, under this lock.
    store: stats::Store,
}

/// A submitted read waiting for a worker: the request, where its bytes go, and
/// when it was queued — the coalescing wait cap's own clock, kept only while
/// that switch is on.
struct Waiting {
    seq: u64,
    request: QueuedRequest,
    /// When it was submitted, for the diagnostics report's waits (`Stamp` is a
    /// no-op without `LARP_STORE_STATS`).
    queued: Stamp,
    /// Its destination ([`Command::Read`]), taken when it has run.
    into: Option<Destination>,
    /// When it was queued, for [`takes_neighbours`]: `None` unless
    /// `LARP_DSTORAGE_COALESCE` is on, which is also what keeps the clock read
    /// off the path when it is off.
    since: Option<Instant>,
}

impl Waiting {
    /// Microseconds this request has waited in its queue, from the clock the
    /// coalescing switch keeps: zero when it keeps none, which is every
    /// request of a run without `LARP_DSTORAGE_COALESCE`.
    fn waited_us(&self, now: Instant) -> u64 {
        self.since
            .map_or(0, |since| u64::try_from(now.saturating_duration_since(since).as_micros()).unwrap_or(u64::MAX))
    }
}

/// A queue's requests in the scheduler.
struct Lane {
    class: usize,
    capacity: usize,
    /// Bytes started, for round robin among the lanes of a class.
    clock: u64,
    /// Enqueued, not yet submitted.
    unsubmitted: Vec<Command>,
    /// Submitted, by sequence number: reads not started (with when they
    /// were submitted, and their destination: [`Command::Read`]), status
    /// entries not written, reads running, and failures not yet reported.
    reads: VecDeque<Waiting>,
    statuses: VecDeque<(u64, Status)>,
    /// Reads running, each with its destination range if it names an
    /// address ([`Request::address_destination`]).
    running: BTreeMap<u64, Option<(usize, usize)>>,
    failures: BTreeMap<u64, HRESULT>,
    closed: bool,
}

// SAFETY: requests point into title memory and our own objects; file sources
// and status arrays count their references atomically, and title buffers stay
// valid until the title has seen them complete.
unsafe impl Send for Lane {}

/// A read a worker runs.
struct Job {
    lane: u64,
    seq: u64,
    request: QueuedRequest,
    /// Its destination ([`Command::Read`]), taken when it has run.
    into: Option<Destination>,
    staging: u64,
    queued: Stamp,
}

// SAFETY: as for `Lane`.
unsafe impl Send for Job {}

/// A worker's start: one read, and — when `LARP_DSTORAGE_COALESCE` merged them
/// — the requests behind its head in the same lane whose sources that read
/// covers too.
struct Group {
    head: Job,
    /// In queue order, each contiguous with the one before it, all read by the
    /// head's own read of `span` bytes at the head's offset. Empty when nothing
    /// was merged, and then the head reads its own source as it always did.
    behind: Vec<Job>,
    /// The bytes the head's read covers for the whole group: its own source and
    /// every `behind` member's.
    span: u64,
}

#[cfg(windows)]
fn total_ram_gib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `dwLength` is initialized to the struct size and Windows fills the buffer.
    (unsafe { GlobalMemoryStatusEx(&mut mem) } != 0).then_some(mem.ullTotalPhys >> 30)
}

#[cfg(not(windows))]
fn total_ram_gib() -> Option<u64> {
    None
}

/// Physical-RAM worker tiers matching `larp_gpu::pipeline::make::memory_cap`.
///
/// Unset `LARP_DSTORAGE_WORKERS` shares system RAM with concurrent host
/// D3D12 pipeline compilation (~400–600 MiB working set per compile worker,
/// capped by the same tiers) and DirectStorage staging (`STAGING` = 32 MiB
/// default, plus per-worker decode allocations and thread stacks). Bounding
/// default decompression workers to `memory_cap(ram_gib)` (4 at <=16 GiB,
/// 6 at <=24 GiB, 12 at <=32 GiB, 16 at <=64 GiB, 24 above, 8 if unknown;
/// `GlobalMemoryStatusEx` rounds `ullTotalPhys >> 30` down, so 16/24/32/64 GiB
/// hosts typically report 15/23/31/63 GiB) prevents thread/allocator pressure
/// on high-core-count, 16–32 GiB PCs. Explicit `LARP_DSTORAGE_WORKERS` /
/// `DARNER_DSTORAGE_WORKERS` stays uncapped by RAM (`clamp(1, 64)`). The
/// workers' priority is its own switch ([`worker_priority`]): below normal
/// until 2026-12-11, normal since.
fn memory_cap(ram_gib: Option<u64>) -> usize {
    match ram_gib {
        Some(gb) if gb <= 16 => 4,
        Some(gb) if gb <= 24 => 6,
        Some(gb) if gb <= 32 => 12,
        Some(gb) if gb <= 64 => 16,
        Some(_) => 24,
        None => 8,
    }
}

fn dstorage_workers_for(ram_gib: Option<u64>, parallelism: usize) -> usize {
    parallelism.max(1).min(memory_cap(ram_gib))
}

/// The scheduler, with its workers started on first use; `None` if not
/// even one worker could start.
fn scheduler() -> Option<&'static Scheduler> {
    static SCHEDULER: OnceLock<Option<Scheduler>> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let scheduler = SCHEDULER
        .get_or_init(|| {
            Some(Scheduler {
                lanes: Mutex::new(Lanes {
                    lanes: HashMap::new(),
                    destinations: Default::default(),
                    next_id: 0,
                    next_seq: 0,
                    staged: 0,
                    staging: staging_override().unwrap_or(STAGING),
                    staging_from: if staging_override().is_some() {
                        StagingFrom::Environment
                    } else {
                        StagingFrom::Default
                    },
                    starved: false,
                    blocked: None,
                    merge: applied_merge(),
                    in_flight: 0,
                    clock: [0; PRIORITY_CLASSES],
                    now: 0,
                    lane_now: [0; PRIORITY_CLASSES],
                    store: Default::default(),
                }),
                work: Condvar::new(),
                finished: Condvar::new(),
            })
        })
        .as_ref()?;
    STARTED.call_once(|| {
        let parallelism = std::thread::available_parallelism().map_or(4, |n| n.get());
        let default_workers = dstorage_workers_for(total_ram_gib(), parallelism);
        let asked = std::env::var("LARP_DSTORAGE_WORKERS")
            .or_else(|_| std::env::var("DARNER_DSTORAGE_WORKERS"))
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok());
        let workers = asked.map(|n| n.clamp(1, 64)).unwrap_or(default_workers);
        WORKERS_FROM_ENV.store(asked.is_some(), Ordering::Relaxed);
        // The priority switch's one read, here: the workers are handed the
        // value and nothing on a read's path ever reads it.
        let priority = applied_priority();
        let started = (0..workers)
            .filter(|i| {
                std::thread::Builder::new()
                    .name(format!("dstorage {i}"))
                    .spawn(move || work(scheduler, priority))
                    .is_ok()
            })
            .count();
        tracing::debug!(workers = started, "dstorage: workers");
        stats::workers(started);
        // The pool's streaming figures, once a second, in every build
        // (`LARP_STORE_STATS`): beside the frame line's own lines.
        larp_gpu::on_second(store_report);
        #[cfg(feature = "diagnostics")]
        larp_gpu::on_report(stats::report);
    });
    Some(scheduler)
}

impl Scheduler {
    fn lock(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Keeps BCPack requests' decoded bytes in `dir` (a folder of the cache)
/// across runs ([`store`]).
pub fn use_cache(dir: std::path::PathBuf) {
    store::open(dir);
}

/// Requests waiting for a worker and starts running, over every queue: a start
/// is a worker, however many reads a merge gave it.
#[cfg(feature = "diagnostics")]
fn depth_now() -> (usize, usize) {
    let Some(scheduler) = scheduler() else {
        return (0, 0);
    };
    let lanes = scheduler.lock();
    let waiting = lanes.lanes.values().map(|l| l.reads.len()).sum();
    (waiting, lanes.in_flight)
}

/// Whether the pool's workers came from `LARP_DSTORAGE_WORKERS` rather than
/// the machine's tier: the start line says which, so a workers arm can prove
/// its switch took (`stats::start_line`).
static WORKERS_FROM_ENV: AtomicBool = AtomicBool::new(false);

/// How many times the staging description has changed since the pool was
/// made: bumped where the size in force or its source moves, under the pool's
/// lock, so a tick reads it with the description it describes. The per-second
/// line prints the start again when it is not the generation it last printed
/// (`stats::start_line_for`), because the title can call
/// `SetStagingBufferSize` after a line said "the title set none".
static STAGING_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The staging generation the last start line named (`u64::MAX`: none yet).
/// Written by [`store_report`] where it prints the line, read at the top of
/// the next tick; module level (not the tick's own static) so a test can put
/// the tick back to its first call.
static START_PRINTED: AtomicU64 = AtomicU64::new(u64::MAX);

/// The pool's streaming line, once a second in every build
/// (`LARP_STORE_STATS`, [`stats::Store`]): what the queue held, the workers
/// busy and the source read's rate per worker, and beside it the phases' line
/// from the same window — what each phase of the read path cost, the reads
/// that entered it and the microseconds a read. Under the phases, from the same
/// window, the CPU line ([`stats::cpu_line`]): the CPU the OS charged the
/// pool's worker threads against the worker-seconds they could have used, and
/// the whole process against one core — the figure that separates a read path
/// burning CPU from a pool being descheduled. It is called from the frame
/// line's own per-second lines (`larp_gpu::on_second`), so it sits beside
/// them and shares their clock.
///
/// Its first call also prints the pool's start line, once a run and whatever
/// the switch says: the staging buffer in force and where its size came from,
/// the workers started and whether the arm set them, and the priority they
/// were started at. Both staging arms were
/// unprovable from a release log before it — the staging size was a DEBUG
/// line, and the worker count was on none. A staging description that changes
/// after it is printed again, naming the new source: the title's
/// `SetStagingBufferSize` can come after the first tick, and a line that went
/// on saying "the title set none" is the negative read as a fact.
fn store_report() {
    let printed = START_PRINTED.load(Ordering::Relaxed);
    // With the switch off this is the tick's whole cost when nothing moved —
    // two relaxed loads — and no lock: the start line is not the switch's,
    // but it is only re-issued when the staging actually changes.
    if printed != u64::MAX && !stats::store_stats() && STAGING_GENERATION.load(Ordering::Relaxed) == printed {
        return;
    }
    let Some(scheduler) = scheduler() else {
        return;
    };
    // The CPU the OS charged the pool's threads and the process over the same
    // window, taken here and not under the pool's lock: eleven calls once a
    // second, and none of them on a read's path (`stats::cpu::sample`). With
    // the switch off there is none at all.
    let cpu = stats::store_stats().then(stats::cpu::sample).flatten();
    // The arm the workers were started at, from the same read they were handed
    // (`applied_priority` — the pool started above, so this is set).
    let priority = applied_priority();
    let (start, lines, generation) = {
        let mut lanes = scheduler.lock();
        // Read under the lock the bump takes: the generation and the staging
        // it describes are one pair.
        let generation = STAGING_GENERATION.load(Ordering::Relaxed);
        let start = stats::start_line_for(
            (printed != u64::MAX).then_some(printed),
            generation,
            lanes.staging,
            lanes.staging_from,
            stats::started_workers(),
            WORKERS_FROM_ENV.load(Ordering::Relaxed),
            priority,
            applied_seek_switch(),
            resolved_seek(),
            lanes.merge,
        );
        let waiting = lanes.lanes.values().map(|l| l.reads.len()).sum();
        let lines = lanes.store.line(std::time::Instant::now(), waiting, stats::started_workers());
        (start, lines, generation)
    };
    // Out of the lock: the log's own work is not the pool's.
    if let Some(start) = start {
        START_PRINTED.store(generation, Ordering::Relaxed);
        tracing::info!("{start}");
    }
    if !lines.store.is_empty() {
        tracing::info!("{}", lines.store);
    }
    if !lines.phases.is_empty() {
        tracing::info!("{}", lines.phases);
        // The phases' line's sibling, from the same window: the worker time
        // the phases account for, and the CPU the OS charged the workers over
        // it — the two together tell a read path that burns CPU from a pool
        // that is being descheduled.
        if let Some(cpu) = &cpu {
            tracing::info!("{}", stats::cpu_line(cpu));
        }
    }
}

/// Sets the calling worker's own priority to the pool's ([`applied_priority`]).
/// Untested off the device: the call has no observable answer a host test can
/// read, so the start line's word is the only proof a run leaves that it took.
#[cfg(windows)]
fn set_own_priority(priority: WorkerPriority) {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL,
    };
    let native = match priority {
        WorkerPriority::Below => THREAD_PRIORITY_BELOW_NORMAL,
        WorkerPriority::Normal => THREAD_PRIORITY_NORMAL,
    };
    // SAFETY: pseudo-handle is valid for the current thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), native);
    }
}

/// Runs one request: the file's bytes for its source, where a merge's read
/// already brought them in ([`Prefetched`]).
type Execute =
    for<'a> fn(&Request, Option<&Destination>, Option<Prefetched<'a>>) -> Result<Served, HRESULT>;

/// A worker: runs the next read of the most deserving queue.
fn work(scheduler: &'static Scheduler, priority: WorkerPriority) {
    // The CPU line's handle on this thread, taken once and only with
    // `LARP_STORE_STATS` set (`stats::cpu::started`): the OS's own account of
    // what CPU the pool was charged is the figure the phases cannot give.
    stats::cpu::started();
    #[cfg(windows)]
    set_own_priority(priority);
    #[cfg(not(windows))]
    let _ = priority;
    let mut lanes = scheduler.lock();
    loop {
        let Some(job) = lanes.start() else {
            lanes = scheduler.work.wait(lanes).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        drop(lanes);
        lanes = run_job(scheduler, job, execute, larp_gpu::mips::landed);
    }
}

/// Runs the start's requests to their finishes: its head, then the group behind
/// it, when a merge gave it one.
///
/// A merged group's source is read once, before any of its requests runs: one
/// read for the whole span where each would have had its own. That read failing
/// is not a request failing — the group then reads one request at a time, each
/// failing (or not) exactly as it would have without the merge ([`read_span`]).
/// The counters the window prints are taken here, once a start, under the lock
/// the line reads them under.
///
/// Returns the lock the last `finish` left held, which `work` takes its next
/// start under.
fn run_job<'a>(
    scheduler: &'a Scheduler,
    group: Group,
    execute: Execute,
    landed: fn(Destination, bool),
) -> MutexGuard<'a, Lanes> {
    let Group { head, behind, span } = group;
    let base = head.request.offset;
    let merged = if behind.is_empty() { None } else { read_span(&head, span) };
    let requests = 1 + behind.len() as u64;
    let reads = if merged.is_some() { 1 } else { requests };
    let bytes = merged.as_ref().map_or(0, |bytes| bytes.len() as u64);
    let mut lanes = run_one(
        scheduler,
        head,
        merged.as_deref().map(|bytes| Prefetched { base, bytes }),
        execute,
        landed,
    );
    for member in behind {
        // No read runs under the lock the last `finish` left held: `run_one`
        // takes the pool's lock itself, and a `std::sync::Mutex` is not
        // reentrant, so holding the guard across the next member's read
        // blocked this worker on itself. Measured: every group of two or more
        // stopped in `run_one` on the way to its second member, the Wine gate
        // sat on `a_lane_of_contiguous_reads_is_read_once` for its whole 30
        // minutes, and nothing in the pool would ever have moved again — a
        // merged read could not finish once a merge happened at all. The next
        // `run_one` takes the lock again and the last one returns it, which is
        // all `work` needs of it.
        drop(lanes);
        let source = merged.as_deref().map(|bytes| Prefetched { base, bytes });
        lanes = run_one(scheduler, member, source, execute, landed);
    }
    lanes.store.merged(requests, reads, bytes);
    lanes.ended();
    lanes
}

/// One read of a start to its finish: the request, the early staging release
/// for a buffer destination, the mip landing, the phases this read ran, then
/// `finish`. `source` is the group's read, where a merge served this request.
///
/// A panic in the request or the landing fails the request
/// ([`WORKER_PANICKED`]) instead of killing this worker, after whose
/// death no job of its running ones would finish: their staging would
/// never be freed, their status never written, and their lane never
/// closed. So `finish` runs on every path, and the job's staging is
/// released exactly once on each of them: either the early
/// [`Lanes::release_staging`] takes it (zeroing `job.staging`, so
/// `finish` subtracts nothing), or `finish` subtracts it; `finish`
/// also removes the job from its lane's `running` set, once.
///
/// Returns the lock `finish` left held.
fn run_one<'a>(
    scheduler: &'a Scheduler,
    mut job: Job,
    source: Option<Prefetched<'_>>,
    execute: Execute,
    landed: fn(Destination, bool),
) -> MutexGuard<'a, Lanes> {
    stats::started(job.queued);
    let mut result = execute_guarded(&job, source, execute);
    // Release source staging budget before synchronous mip landing so another
    // queued read can enter staging without waiting on GPU upload scheduling.
    if matches!(job.into, Some(Destination::Buffer(_))) && job.staging > 0 {
        let mut lanes = scheduler.lock();
        lanes.release_staging(&mut job);
        if std::mem::take(&mut lanes.starved) {
            scheduler.work.notify_all();
        }
    }
    // A read into a mip handle's transient buffer: its bytes are in
    // (or failed), and the buffer it completes is detiled and its copy
    // queued here, before the status entry after it is written
    // (`Lanes::finish`): a view the title writes after the status never
    // names a level whose copy is not queued. Its hold on the buffer's
    // memory goes with it.
    let landed_panicked = match job.into.take() {
        Some(into) => landed_guarded(&job, into, result.is_ok(), landed),
        None => false,
    };
    if landed_panicked && result.is_ok() {
        result = Err(WORKER_PANICKED);
    }
    // The phases this read ran, taken as it ends (with the window's
    // bytes, under the pool's lock, when it is handed over below).
    let phases = stats::finished(&job.request, *result.as_ref().unwrap_or(&Served::Failed));
    // Release the file handle before taking the scheduler lock and before
    // `Lanes::finish` publishes status completion.
    job.request.release_file();
    let mut lanes = scheduler.lock();
    lanes.finish(&job, result, phases);
    if std::mem::take(&mut lanes.starved) {
        scheduler.work.notify_all();
    }
    scheduler.finished.notify_all();
    lanes
}

/// `execute` with its panic caught: the request fails
/// ([`WORKER_PANICKED`], said here) and this worker lives to its
/// `finish` in [`run_one`]. The request runs without the scheduler
/// lock held and the job is only read, so unwinding out of it leaves
/// nothing of the scheduler's locked or borrowed. It costs nothing
/// when the request returns: `catch_unwind` consults the unwind
/// table only on a panic.
fn execute_guarded(
    job: &Job,
    source: Option<Prefetched<'_>>,
    execute: Execute,
) -> Result<Served, HRESULT> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        execute(&job.request, job.into.as_ref(), source)
    })) {
        Ok(result) => result,
        Err(payload) => {
            tracing::error!(
                lane = job.lane,
                seq = job.seq,
                options = format_args!("{:#x}", job.request.options),
                offset = job.request.offset,
                source_size = job.request.source_size,
                destination_size = job.request.destination_size,
                intermediate_size = job.request.intermediate_size,
                tag = job.request.tag,
                name = text(job.request.name),
                panic = panic_text(&*payload),
                hr = format_args!("{:#010x}", WORKER_PANICKED as u32),
                "dstorage: request panicked; failing it and keeping the worker"
            );
            Err(WORKER_PANICKED)
        }
    }
}

/// `larp_gpu::mips::landed` with its panic caught (and said): whether
/// it panicked. As in [`execute_guarded`], no scheduler lock is held.
/// Our `land` phase's charge stays around the call, inside the guard, so a
/// landing that panics is still counted as a landing in the phases' line.
fn landed_guarded(job: &Job, into: Destination, ok: bool, landed: fn(Destination, bool)) -> bool {
    let timed = std::panic::AssertUnwindSafe(|| stats::timed(Phase::Land, || landed(into, ok)));
    match std::panic::catch_unwind(timed) {
        Ok(()) => false,
        Err(payload) => {
            tracing::error!(
                lane = job.lane,
                seq = job.seq,
                ok,
                destination_size = job.request.destination_size,
                name = text(job.request.name),
                panic = panic_text(&*payload),
                hr = format_args!("{:#010x}", WORKER_PANICKED as u32),
                "dstorage: landing a read panicked; failing the request and keeping the worker"
            );
            true
        }
    }
}

/// A caught panic's message, for the log.
fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown".to_owned()
    }
}

impl Lanes {
    /// Starts the next read of the class with the least virtual time, from
    /// its lane that has started the fewest bytes, if the staging buffer
    /// has room for it (or nothing else holds any). If the winning lane's
    /// front request exceeds remaining staging, allows up to `MAX_HOL_BYPASS`
    /// smaller front requests from other lanes to bypass, then pauses bypasses
    /// until in-flight staging drains enough for the blocked winner (or
    /// `staged == 0` for oversized requests).
    ///
    /// With `LARP_DSTORAGE_COALESCE` on, the start is a [`Group`]: the head and
    /// the requests behind it in its own lane whose sources are contiguous with
    /// it, joined while the byte cap and the wait cap allow ([`joins`],
    /// [`takes_neighbours`]) and the staging buffer holds them. Only what is
    /// already queued is joined — nothing waits for a neighbour to arrive, and
    /// the head is always the request the scheduler would have started.
    fn start(&mut self) -> Option<Group> {
        if let Some(blocked) = self.blocked {
            let still_front = self
                .lanes
                .get(&blocked.lane)
                .and_then(|l| l.reads.front())
                .is_some_and(|w| w.seq == blocked.seq);
            if !still_front {
                self.blocked = None;
            }
        }

        let clock = self.clock;
        let staged = self.staged;
        let limit = self.staging;
        let key = |l: &Lane, seq: u64| (clock[l.class], l.class, l.clock, seq);
        let fits = |bytes: u64| staged == 0 || staged.saturating_add(bytes) <= limit;

        let (_, winner_id, winner_seq, winner_staging) = self
            .lanes
            .iter()
            .filter_map(|(&id, l)| {
                let head = l.reads.front()?;
                Some((key(l, head.seq), id, head.seq, staging_bytes(&head.request)))
            })
            .min_by_key(|&(k, _, _, _)| k)?;

        let id = if fits(winner_staging) {
            if self.blocked.is_some_and(|b| b.seq == winner_seq) {
                self.blocked = None;
            }
            winner_id
        } else {
            // Preserve accumulated bypasses if another blocked leader takes
            // over while `staged > 0` so alternating leaders cannot starve.
            let bypasses = self.blocked.map_or(0, |b| b.bypasses);
            if self.blocked.is_none_or(|b| b.seq != winner_seq) {
                self.blocked = Some(BlockedWinner {
                    lane: winner_id,
                    seq: winner_seq,
                    bypasses,
                });
            }
            if bypasses >= MAX_HOL_BYPASS {
                self.starved = true;
                stats::refused();
                return None;
            }
            let Some(bypass_id) = self
                .lanes
                .iter()
                .filter_map(|(&id, l)| {
                    let head = l.reads.front()?;
                    fits(staging_bytes(&head.request)).then_some((key(l, head.seq), id))
                })
                .min_by_key(|&(k, _)| k)
                .map(|(_, id)| id)
            else {
                self.starved = true;
                stats::refused();
                return None;
            };
            if let Some(blocked) = &mut self.blocked {
                blocked.bypasses += 1;
            }
            bypass_id
        };
        let merge = self.merge;
        let lane = self.lanes.get_mut(&id)?;
        let class = lane.class;
        let head = lane.reads.pop_front()?;
        stats::oldest(head.queued);
        let head_staging = staging_bytes(&head.request);
        lane.running.insert(head.seq, head.request.address_destination());
        self.staged += head_staging;
        let size = u64::from(head.request.destination_size.max(head.request.source_size)).max(1);
        self.now = self.clock[class];
        self.clock[class] += size * COST[class];
        self.lane_now[class] = lane.clock;
        lane.clock += size;
        self.in_flight += 1;
        // With `LARP_STORE_STATS`: one worker more of the pool is running.
        self.store.started();

        // The group: the requests right behind the head whose own sources its
        // read covers, taken while both caps and the staging budget allow. The
        // head's own source is read whatever happens here, so a merge that is
        // refused changes nothing for it but the bytes its read covers.
        let mut behind = Vec::new();
        let mut span = u64::from(head.request.source_size);
        if merge.on() && mergeable(&head.request) && takes_neighbours(head.waited_us(Instant::now()), merge.wait_us)
        {
            let head_source = head.request.source_span();
            let mut end = head_source.end();
            loop {
                // Whether the request at the front joins, decided on the front
                // alone: the queue is not touched for a neighbour that will not
                // be taken, and the merge stops where the first one does not
                // fit.
                let staged = self.staged;
                let join = match lane.reads.front() {
                    Some(next) if mergeable(&next.request) => {
                        let source = next.request.source_span();
                        let held = staging_bytes(&next.request);
                        (joins(end, span, source, head_source.file, merge.bytes)
                            && staged.saturating_add(held) <= limit)
                            .then_some((source, held))
                    }
                    _ => None,
                };
                let Some((next_source, held)) = join else {
                    break;
                };
                let Some(next) = lane.reads.pop_front() else {
                    break;
                };
                stats::oldest(next.queued);
                lane.running.insert(next.seq, next.request.address_destination());
                let size = u64::from(next.request.destination_size.max(next.request.source_size)).max(1);
                span = span.saturating_add(u64::from(next.request.source_size));
                end = next_source.end();
                self.staged += held;
                // The bytes it started count against its class too, so a lane
                // that merges is not charged less than one that does not.
                self.clock[class] += size * COST[class];
                self.lane_now[class] = lane.clock;
                lane.clock += size;
                behind.push(Job {
                    lane: id,
                    seq: next.seq,
                    request: next.request,
                    into: next.into,
                    staging: held,
                    queued: next.queued,
                });
            }
        }

        Some(Group {
            head: Job {
                lane: id,
                seq: head.seq,
                request: head.request,
                into: head.into,
                staging: head_staging,
                queued: head.queued,
            },
            behind,
            span,
        })
    }

    /// A start's requests have all finished: one worker fewer of the pool is
    /// running, whatever the merge gave it to read.
    fn ended(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.store.ended();
    }

    fn release_staging(&mut self, job: &mut Job) {
        self.staged -= std::mem::take(&mut job.staging);
    }

    fn finish(&mut self, job: &Job, result: Result<Served, HRESULT>, phases: Split) {
        self.staged -= job.staging;
        // With `LARP_STORE_STATS`: this worker is done, and a read that came
        // from the store or copied memory read no file. With the switch off
        // nothing of this is worked out: one test of the pool's field.
        if self.store.on() {
            let stored = matches!(&result, Ok(Served::Stored));
            let memory = job.request.options & MEMORY_SOURCE != 0;
            // The window's bytes and its phases' microseconds land in this
            // one call, under this lock: a line takes them together.
            self.store.finished(u64::from(job.request.source_size), !stored && !memory, phases);
        }
        if let Some(lane) = self.lanes.get_mut(&job.lane) {
            if let Some(dest) = lane.running.remove(&job.seq) { self.destinations.remove(dest); }
            if let Err(hr) = result {
                lane.failures.insert(job.seq, hr);
            }
            lane.flush();
        }
    }

    /// Moves a queue's enqueued commands to the workers (on the title's
    /// Submit, or because the queue fills).
    fn submit(&mut self, id: u64) {
        let Some(class) = self.lanes.get(&id).map(|l| l.class) else {
            return;
        };
        // A class that had nothing waiting starts from now, not from the
        // credit it left behind.
        if !self
            .lanes
            .values()
            .any(|l| l.class == class && !l.reads.is_empty())
        {
            self.clock[class] = self.clock[class].max(self.now);
        }
        let Some(lane) = self.lanes.get_mut(&id) else {
            return;
        };
        if lane.reads.is_empty() {
            lane.clock = lane.clock.max(self.lane_now[class]);
        }
        let now = Stamp::now();
        // The coalescing wait cap's own clock: one read a submitted request,
        // and none at all with the switch off (`Merge::OFF`).
        let since = self.merge.on().then(Instant::now);
        for command in lane.unsubmitted.drain(..) {
            let seq = self.next_seq;
            self.next_seq += 1;
            match command {
                Command::Read(request, into) => {
                    lane.reads.push_back(Waiting { seq, request, queued: now, into, since })
                }
                Command::Status(mut status) => {
                    status.submitted = now;
                    lane.statuses.push_back((seq, status));
                }
            }
        }
        lane.flush();
        stats::depth(self.lanes.values().map(|l| l.reads.len()).sum());
    }
}

impl Lane {
    fn new(priority: i8, capacity: u16) -> Lane {
        Lane {
            class: priority.clamp(-1, 2).wrapping_add(1) as usize,
            capacity: usize::from(capacity),
            clock: 0,
            unsubmitted: Vec::new(),
            reads: VecDeque::new(),
            statuses: VecDeque::new(),
            running: BTreeMap::new(),
            failures: BTreeMap::new(),
            closed: false,
        }
    }

    /// Requests and status entries held, submitted or not.
    fn entries(&self) -> usize {
        self.unsubmitted.len() + self.reads.len() + self.statuses.len() + self.running.len()
    }

    /// Writes the status entries whose earlier reads have all finished.
    fn flush(&mut self) {
        while let Some(&(seq, _)) = self.statuses.front() {
            let waiting = self.reads.front().map(|w| w.seq);
            if waiting.into_iter().chain(self.running.first_key_value().map(|r| *r.0)).any(|s| s < seq) {
                return;
            }
            let Some((_, status)) = self.statuses.pop_front() else {
                return;
            };
            let later = self.failures.split_off(&seq);
            let first = std::mem::replace(&mut self.failures, later)
                .into_values()
                .next();
            status
                .entry()
                .store(first.unwrap_or(S_OK), Ordering::Release);
            stats::status_written(status.submitted);
        }
    }
}

/// Staging bytes a request holds while it runs: what it buffers between
/// the file and the destination. Plain file reads have a bounce buffer too;
/// zlib before BCPack also holds the inflated source alongside the input.
fn staging_bytes(request: &Request) -> u64 {
    let file = request.options & MEMORY_SOURCE == 0;
    let two_stages = request.options & ZLIB != 0 && request.options & BCPACK != 0;
    u64::from(file) * u64::from(request.source_size)
        + u64::from(two_stages) * u64::from(request.intermediate_size)
}

/// Notifies `larp_gpu::mips` that an unrun read's transient mip buffer failed
/// so its buffer and open mip-change counter are released. Must be called
/// without holding the scheduler lock.
fn drop_unrun(command: Command) {
    if let Command::Read(_, Some(into)) = command {
        larp_gpu::mips::landed(into, false);
    }
}

/// Ends a queue: what was not started is dropped, and this waits for the
/// reads already running (they write title memory).
fn close_lane(id: u64) {
    let Some(scheduler) = scheduler() else {
        return;
    };
    let mut dropped = Vec::new();
    let mut dropped_requests = Vec::new();
    let mut lanes = scheduler.lock();
    let Lanes { lanes: queues, destinations, .. } = &mut *lanes;
    let Some(lane) = queues.get_mut(&id) else {
        return;
    };
    lane.closed = true;
    for command in lane.unsubmitted.drain(..) {
        if let Command::Read(r, into) = command {
            destinations.remove(r.address_destination());
            dropped_requests.push(r);
            if let Some(into) = into {
                dropped.push(into);
            }
        }
    }
    for waiting in lane.reads.drain(..) {
        destinations.remove(waiting.request.address_destination());
        dropped_requests.push(waiting.request);
        if let Some(into) = waiting.into {
            dropped.push(into);
        }
    }
    lane.statuses.clear(); // releases their arrays
    while lanes.lanes.get(&id).is_some_and(|l| !l.running.is_empty()) {
        lanes = scheduler
            .finished
            .wait(lanes)
            .unwrap_or_else(|e| e.into_inner());
    }
    lanes.lanes.remove(&id);
    scheduler.finished.notify_all();
    drop(lanes);
    drop(dropped_requests);
    for into in dropped {
        larp_gpu::mips::landed(into, false);
    }
}

/// A read request as the title builds it, 0x48 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
struct Request {
    options: u64,
    /// An address, or with `PAGE_DESTINATION` an array of 64 KiB page
    /// numbers (such a request fails, [`execute`]).
    destination: *mut c_void,
    /// With `PAGE_DESTINATION`, the low 16 bits are where in the first page
    /// the destination starts.
    _page_offset: u64,
    destination_size: u32,
    /// Our file object, or with `MEMORY_SOURCE` an address.
    source: *const c_void,
    offset: u64,
    source_size: u32,
    /// Compressed size between two decompression stages; unused here.
    intermediate_size: u32,
    /// Matched by cancellation; the title leaves it 0.
    tag: u64,
    name: *const c_char,
}

impl Request {
    /// The range of title memory the read writes, if it names it by address
    /// (not with `PAGE_DESTINATION`).
    fn address_destination(&self) -> Option<(usize, usize)> {
        (self.options & PAGE_DESTINATION == 0).then_some((self.destination as usize, self.destination_size as usize))
    }

    /// Our file object for a file-backed request (`None` for memory sources,
    /// unsupported options that never dereference `source`, or null).
    fn file_source(&self) -> Option<*mut Instance<File>> {
        (self.options & !(ZLIB | BCPACK) == 0 && !self.source.is_null())
            .then(|| self.source.cast_mut().cast())
    }

    /// This request's source as a merge sees it: the file it reads — its
    /// pointer, compared and never followed — and the range it asks for. A
    /// memory source has no file, and `usize::MAX` is a file no request names,
    /// so it never joins a merge.
    fn source_span(&self) -> Source {
        Source {
            file: self.file_source().map_or(usize::MAX, |file| file as usize),
            offset: self.offset,
            bytes: u64::from(self.source_size),
        }
    }
}

/// A queued read request, holding a reference on its file source (if any) so
/// releasing an `IDStorageFile` after enqueueing cannot free it while the
/// request is still queued or running.
struct QueuedRequest {
    request: Request,
}

impl QueuedRequest {
    fn new(request: Request) -> Self {
        if let Some(file) = request.file_source() {
            add_ref_instance(file);
        }
        Self { request }
    }

    /// Releases the held file reference early (outside the scheduler lock and
    /// before status completion is published).
    fn release_file(&mut self) {
        if let Some(file) = self.request.file_source() {
            self.request.source = std::ptr::null();
            release(file);
        }
    }
}

impl Drop for QueuedRequest {
    fn drop(&mut self) {
        self.release_file();
    }
}

impl std::ops::Deref for QueuedRequest {
    type Target = Request;

    fn deref(&self) -> &Request {
        &self.request
    }
}

/// Whether a read the layer serves, enqueued and not finished or dropped,
/// writes title memory in `[at, at + len)` by address: the streaming
/// allocator's question before it hands a released block out again
/// (`larp_gpu::pager` `install`).
pub fn destination_in_flight(at: usize, len: usize) -> bool {
    let Some(scheduler) = scheduler() else {
        return false;
    };
    scheduler.lock().destinations.meets(at, len)
}

// Request options.
/// Inflate zlib (RFC 1950) data.
const ZLIB: u64 = 1;
/// Bits 1-4: decode BCPack data of this BC format number (0: none).
const BCPACK: u64 = 0xf << 1;
/// The destination is physical pages: the title's streaming pager's pool
/// named its pages so, and it does not run (`larp_gpu::pager`), so every
/// read names its destination by address. A request with it fails, said
/// once ([`execute`]).
const PAGE_DESTINATION: u64 = 1 << 21;
const MEMORY_SOURCE: u64 = 1 << 22;
// Bits 5-20 select a further transform, bit 23 a source in physical pages;
// The title's packages need neither, so requests with them fail.

enum Command {
    /// A read, with where its address destination lies, asked at its
    /// enqueue (`larp_gpu::mips::destination`; none for page
    /// destinations): from then on the request names that memory, and one
    /// in a mip handle's transient buffer holds the buffer's memory until
    /// the request has run (`larp_gpu::mips::landed`) or is dropped
    /// unrun (a queue closed).
    Read(QueuedRequest, Option<Destination>),
    Status(Status),
}


/// A status entry to write, holding a reference on its array.
struct Status {
    array: Array,
    index: u32,
    /// When the title submitted it.
    submitted: Stamp,
}

impl Drop for Status {
    fn drop(&mut self) {
        release(self.array);
    }
}

impl Status {
    fn entry(&self) -> &AtomicI32 {
        // SAFETY: we hold a reference; the index was checked when enqueued.
        &unsafe { &*self.array }.state.entries[self.index as usize]
    }
}

extern "system" fn enqueue_request(this: QueueRef, request: *const Request) {
    // SAFETY: the title passes its request (null tolerated).
    let Some(&request) = (unsafe { request.as_ref() }) else {
        return;
    };
    let into = request
        .address_destination()
        .map(|(at, len)| larp_gpu::mips::destination(at, len));
    queue(this, Command::Read(QueuedRequest::new(request), into));
}

extern "system" fn enqueue_status(this: QueueRef, array: Array, index: u32) {
    // SAFETY: the title passes an array we created (null tolerated).
    let Some(entries) = (unsafe { array.as_ref() }).map(|a| &a.state.entries) else {
        return;
    };
    let Some(entry) = entries.get(index as usize) else {
        tracing::warn!(index, "dstorage: status entry out of range");
        return;
    };
    entry.store(E_PENDING, Ordering::Release);
    add_ref_instance(array);
    queue(
        this,
        Command::Status(Status {
            array,
            index,
            submitted: Stamp::now(),
        }),
    );
}

/// Adds a command to the queue; blocks while the queue is full. A queue's
/// requests start at the title's Submit and not before.
///
/// The title fills a batch of up to 4,095 requests into a queue of 4,159
/// (`g_xmem_stream_batch_request_limit` 4095, set by sub_1428CB7D0; the
/// queue line in the log says its capacity) and only at its own Submit
/// (`xmem_pager_submit_vfn` 0x1400E88F0) makes their destinations: first
/// `xmem_pager_flush` 0x140F2C470 maps the batch's pages in its CPU window
/// (`XMemMapPhysicalPagesScatter`) and its GPU window (the page-mapping
/// copies) and writes each mapped page's physical frame into
/// `g_xmem_pager_page_frames` (`xmem_pager_set_page_frame` 0x1455AA6A0,
/// called only there), the array a page-destination request names; then
/// it enqueues the status entry and submits. A request started before
/// that reads the page array of the last mapping of those pages (no code
/// clears an entry when a page is unmapped: `xmem_pager_take_page_frame`
/// 0x14221BA60 leaves it) or zeros (`filled`), and an address destination
/// in the CPU window is written before its pages are mapped there: the
/// bytes go to the pages of the range's previous owner, and the pages the
/// title's resource gets keep what they held. The title sees the request
/// complete all the same and places the resource.
///
/// A queue submits on its own only when it is full and the title could
/// otherwise wait for room forever (never with the title's batches, which
/// fit).
fn queue(this: QueueRef, command: Command) {
    // SAFETY: a queue we created and the title still holds.
    let id = unsafe { &*this }.state.id;
    let Some(scheduler) = scheduler() else {
        drop_unrun(command);
        return;
    };
    let mut lanes = scheduler.lock();
    loop {
        let Some(lane) = lanes.lanes.get(&id).filter(|l| !l.closed) else {
            drop(lanes);
            drop_unrun(command);
            return; // closed: dropped (a status releases its array; mip reads land failed)
        };
        // One slot stays free, as the console's count of empty slots says.
        if lane.entries() + 1 < lane.capacity.max(2) {
            break;
        }
        // Full with commands the title has not submitted: nothing would
        // ever make room. They go now.
        if !lane.unsubmitted.is_empty() {
            lanes.submit(id);
            scheduler.work.notify_all();
            continue;
        }
        lanes = scheduler
            .finished
            .wait(lanes)
            .unwrap_or_else(|e| e.into_inner());
    }
    let Lanes { lanes: queues, destinations, .. } = &mut *lanes;
    let Some(lane) = queues.get_mut(&id) else {
        drop(lanes);
        drop_unrun(command);
        return;
    };
    if let Command::Read(r, _) = &command { destinations.add(r.address_destination()); }
    lane.unsubmitted.push(command);
}

extern "system" fn submit(this: QueueRef) {
    let _zone = larp_tracy::zone!("dstorage: the title submits");
    // SAFETY: as above.
    let id = unsafe { &*this }.state.id;
    let Some(scheduler) = scheduler() else {
        return;
    };
    let mut lanes = scheduler.lock();
    let pending = lanes.lanes.get(&id).map_or(0, |l| l.unsubmitted.len());
    tracing::trace!(commands = pending, "dstorage: submit");
    lanes.submit(id);
    scheduler.work.notify_all();
}

/// Ends the queue whatever its reference count: what was not started never
/// completes, and this returns once the reads already running have
/// finished. The title calls this, not `Release`.
extern "system" fn close(this: QueueRef) {
    // SAFETY: as above.
    close_lane(unsafe { &*this }.state.id);
}

/// Says why a request failed; its result.
fn fail(request: &Request, hr: HRESULT, why: &str) -> HRESULT {
    tracing::warn!(
        options = format_args!("{:#x}", request.options),
        offset = request.offset,
        source_size = request.source_size,
        destination_size = request.destination_size,
        intermediate_size = request.intermediate_size,
        tag = request.tag,
        name = text(request.name),
        hr = format_args!("{:#010x}", hr as u32),
        "dstorage: request failed: {why}"
    );
    hr
}

/// Reads, inflates and/or unpacks, and writes one request; how it was
/// served. `source` is the bytes a merge's read already brought in for this
/// request's own range, where a group was merged ([`Prefetched`]) — its own
/// read is the path every other request takes.
fn execute(
    request: &Request,
    into: Option<&Destination>,
    source: Option<Prefetched<'_>>,
) -> Result<Served, HRESULT> {
    let _zone = larp_tracy::zone!("dstorage: request", "{} B", request.destination_size);
    let options = request.options;
    let fail = |hr: HRESULT, why: &str| fail(request, hr, why);
    if options & PAGE_DESTINATION != 0 {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                options = format_args!("{options:#x}"),
                destination_size = request.destination_size,
                name = text(request.name),
                "dstorage: requests that name their destination by physical pages are not supported: they fail \
                 with their destinations unwritten"
            );
        });
        return Err(E_NOTIMPL);
    }
    if options & !(ZLIB | BCPACK | MEMORY_SOURCE) != 0 {
        return Err(fail(E_NOTIMPL, "unsupported options"));
    }
    if request.source.is_null() || request.destination.is_null() {
        return Err(fail(E_INVALIDARG, "no source or destination"));
    }
    let bc = ((options & BCPACK) >> 1) as u8;
    let size = request.destination_size as usize;
    if options & (ZLIB | BCPACK) == 0 {
        if request.source_size > request.destination_size {
            return Err(fail(E_INVALIDARG, "source larger than destination"));
        }
        let size = request.source_size as usize;
        if !matches!(into, Some(Destination::Title | Destination::Buffer(_))) {
            return Err(fail(E_INVALIDARG, "copying"));
        }
        // A file read into a title address is the kernel's write, and the
        // kernel does not fault into the GPU side's guard: a block guarded
        // again between `kernel_write_begins` and the read (the guard over all
        // the views of a page protects other views from other threads) made
        // the read fail with ERROR_INVALID_USER_BUFFER, and the title stops
        // at the failed request (runs amd-C and amd-C2, seconds after the
        // world's first frame). It is read beside and copied in: our copy
        // faults into the guard like the title's own writes.
        // Opening title pages before file I/O leaves them exposed throughout
        // the disk wait, and reports a write even if no bytes could be read.
        let bytes = if options & MEMORY_SOURCE == 0 {
            Some(read_file_bytes(request, source).map_err(|hr| fail(hr, "reading the plain source"))?)
        } else { None };
        return stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                if let Some(data) = &bytes { out.copy_from_slice(data); }
                else { read_into(request, out)?; }
                Ok(size)
            })
        })
        .map(|()| Served::Plain)
        .map_err(|hr| fail(hr, "copying"));
    }
    let tables = if bc != 0 { Some(bcpack_tables()?) } else { None };
    // The store: a BCPack request from a file it holds is written from
    // there, through the same destination path as a decode.
    let wanted = store::wanted(request, file_id(request));
    let stored = wanted.as_ref().and_then(|w| stats::timed(Phase::Store, || w.get()));
    if let (Some(wanted), Some(stored)) = (&wanted, stored) {
        let bytes = stored.bytes();
        if store::check() {
            let mut decoded = vec![0; size];
            let n = unpacked_source(request, bc, source)
                .and_then(|source| unpack(request, bc, tables, &source, &mut decoded))
                .ok();
            wanted.checked(request, bytes, n.map(|n| &decoded[..n]));
        }
        let n = bytes.len().min(size);
        stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                out[..n].copy_from_slice(&bytes[..n]);
                Ok(n)
            })
        })?;
        return Ok(Served::Stored);
    }
    let source = unpacked_source(request, bc, source)?;
    let mut kept = None;
    stats::timed(Phase::Write, || {
        into_destination(request, into, size, |out| {
            let n = unpack(request, bc, tables, &source, out)?;
            if let Some(wanted) = &wanted {
                kept = stats::timed(Phase::Store, || wanted.keep(&out[..n]));
            }
            Ok(n)
        })
    })?;
    if let (Some(wanted), Some(kept)) = (wanted, kept) {
        wanted.put(kept);
    }
    tracing::trace!(
        options = format_args!("{options:#x}"),
        offset = request.offset,
        size,
        "dstorage: request done"
    );
    Ok(Served::Decoded)
}

/// The store's name for a request's file (none for a memory source).
fn file_id(request: &Request) -> Option<&store::FileId> {
    if request.options & MEMORY_SOURCE != 0 {
        return None;
    }
    // SAFETY: a file object we created; `QueuedRequest` holds a reference on
    // it until the request finishes.
    unsafe { &*request.source.cast::<Instance<File>>() }
        .state
        .id
        .as_ref()
}

/// A compressed request's source as the last stage takes it: read, and
/// with zlib before BCPack (the console's order) inflated.
fn unpacked_source<'a>(
    request: &Request,
    bc: u8,
    source: Option<Prefetched<'a>>,
) -> Result<Cow<'a, [u8]>, HRESULT> {
    let source = read_source(request, source).map_err(|hr| fail(request, hr, "reading the source"))?;
    if bc != 0 && request.options & ZLIB != 0 {
        let mut packed = vec![0; request.intermediate_size as usize];
        let n = inflate(&source, &mut packed).map_err(|hr| fail(request, hr, "zlib"))?;
        packed.truncate(n);
        return Ok(Cow::Owned(packed));
    }
    Ok(source)
}

/// The last stage into `out` (the destination's size): BCPack with
/// `tables`, else zlib. Returns the bytes it produced.
fn unpack(request: &Request, bc: u8, tables: Option<&Tables>, source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    match tables {
        Some(tables) => stats::timed(Phase::Unpack, || bcpack::decode(bc, source, out, tables))
            .map(|()| out.len())
            .map_err(|e| fail(request, INVALID_DATA, &e.to_string())),
        None => inflate(source, out).map_err(|hr| fail(request, hr, "zlib")),
    }
}

/// Inflates a zlib stream into `out`, returning the bytes written. A stream
/// that ends short of `out` passes: the title's chunks fill it exactly, and
/// nothing says that is required.
///
/// The `inflate` phase's charge stays outside both arms, so the phases' line
/// prices whichever inflater `LARP_INFLATE` picked without knowing which one
/// ran.
fn inflate(source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    let _zone = larp_tracy::zone!("dstorage: inflate");
    stats::timed(Phase::Inflate, || inflate_into(source, out))
}

/// Which inflater the pool's zlib streams go through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Inflater {
    /// libdeflate 1.27 (`crates/larp-deflate`), the default.
    Libdeflate,
    /// `zlib-rs`, the arm from the import.
    Zlib,
}

/// `LARP_INFLATE`'s grammar: `libdeflate` (surrounding space ignored, any
/// case) is libdeflate; an unset value, an empty one and every other word are
/// zlib-rs, the default — the arm with a matched run behind it (2026-12-12:
/// the libdeflate run read worse at the floor, and the host benchmark puts
/// libdeflate only 19 % ahead on the same corpus, so the switch is opt-in
/// until a matched A/B says otherwise). A typo lands on the safer arm.
///
/// Pure, so the grammar is tested off the device; the `OnceLock` that reads the
/// environment is [`applied_inflater`].
fn inflater(word: Option<&str>) -> Inflater {
    match word.map(str::trim) {
        Some(w) if w.eq_ignore_ascii_case("libdeflate") => Inflater::Libdeflate,
        _ => Inflater::Zlib,
    }
}

/// The inflater this process's reads take: the switch read once, with one INFO
/// line naming the arm. The phases' line prints microseconds either way, so
/// this line is how a run's log says which inflater produced them.
fn applied_inflater() -> Inflater {
    static APPLIED: OnceLock<Inflater> = OnceLock::new();
    *APPLIED.get_or_init(|| {
        let word = std::env::var("LARP_INFLATE").ok();
        let arm = inflater(word.as_deref());
        match arm {
            Inflater::Libdeflate => tracing::info!(
                "dstorage: zlib streams inflated with libdeflate 1.27 (LARP_INFLATE=libdeflate)"
            ),
            Inflater::Zlib => tracing::info!(
                "dstorage: zlib streams inflated with zlib-rs, the default (LARP_INFLATE=libdeflate for libdeflate 1.27)"
            ),
        }
        arm
    })
}

fn inflate_into(source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    if applied_inflater() == Inflater::Zlib {
        return inflate_zlib(source, out);
    }
    thread_local! {
        static DECOMP: std::cell::RefCell<Option<larp_deflate::Decompressor>> =
            std::cell::RefCell::new(larp_deflate::Decompressor::new());
    }
    DECOMP.with_borrow_mut(|slot| inflate_through(slot.as_mut(), source, out, inflate_zlib))
}

/// Inflates `source` through `d`, or through `fallback` when no decompressor
/// could be made for this thread (`None`: `libdeflate_alloc_decompressor`
/// failed) — a read never fails for want of the faster inflater.
fn inflate_through<F>(
    d: Option<&mut larp_deflate::Decompressor>,
    source: &[u8],
    out: &mut [u8],
    fallback: F,
) -> Result<usize, HRESULT>
where
    F: FnOnce(&[u8], &mut [u8]) -> Result<usize, HRESULT>,
{
    let Some(d) = d else {
        tracing::debug!("dstorage: no libdeflate decompressor on this thread; zlib-rs takes the stream");
        return fallback(source, out);
    };
    // libdeflate cannot be handed an empty destination either; like the zlib
    // arm, a 1-byte scratch lets a valid empty stream read as `0` rather than
    // as a full buffer.
    let out_len = out.len();
    let mut scratch = [0u8; 1];
    let dest = if out_len == 0 { &mut scratch[..] } else { out };
    match d.zlib(source, dest) {
        Ok(written) if written <= out_len => Ok(written),
        other => {
            tracing::debug!(?other, "dstorage: libdeflate zlib stream");
            Err(INVALID_DATA)
        }
    }
}

fn inflate_zlib(source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    thread_local! {
        static INFLATE: std::cell::RefCell<zlib_rs::Inflate> =
            std::cell::RefCell::new(zlib_rs::Inflate::new(true, 15));
    }
    INFLATE.with_borrow_mut(|state| {
        state.reset(true);
        // `Inflate::decompress` cannot distinguish a valid empty stream from
        // an insufficient buffer when `avail_out == 0`, so use a 1-byte scratch
        // destination and verify `written <= out_len` afterward.
        let out_len = out.len();
        let mut scratch = [0u8; 1];
        let dest = if out_len == 0 { &mut scratch[..] } else { out };
        let (mut in_pos, mut out_pos) = (0usize, 0usize);
        let status = loop {
            match state.decompress(
                &source[in_pos..],
                &mut dest[out_pos..],
                zlib_rs::InflateFlush::NoFlush,
            ) {
                Ok(zlib_rs::Status::StreamEnd) => break Ok(zlib_rs::Status::StreamEnd),
                Ok(zlib_rs::Status::Ok) => {
                    let next_in = state.total_in() as usize;
                    let next_out = state.total_out() as usize;
                    if next_in == in_pos && next_out == out_pos {
                        break Ok(zlib_rs::Status::BufError);
                    }
                    in_pos = next_in;
                    out_pos = next_out;
                }
                other => break other,
            }
        };
        let written = state.total_out() as usize;
        match status {
            Ok(zlib_rs::Status::StreamEnd) if written <= out_len => Ok(written),
            other => {
                tracing::debug!(?other, "dstorage: zlib stream");
                Err(INVALID_DATA)
            }
        }
    })
}

/// The BCPack format's constant tables, parsed once for the process. If
/// they do not parse every BCPack request fails: one warning, then debug.
fn bcpack_tables() -> Result<&'static Tables, HRESULT> {
    static TABLES: OnceLock<Result<Tables, String>> = OnceLock::new();
    static WARNED: AtomicBool = AtomicBool::new(false);
    match TABLES.get_or_init(load_bcpack_tables) {
        Ok(tables) => Ok(tables),
        Err(why) if !WARNED.swap(true, Ordering::Relaxed) => {
            tracing::warn!("dstorage: BCPack requests fail: {why}");
            Err(E_NOTIMPL)
        }
        Err(_) => {
            tracing::trace!("dstorage: BCPack request failed: no tables");
            Err(E_NOTIMPL)
        }
    }
}

/// The tables larp ships with.
fn load_bcpack_tables() -> Result<Tables, String> {
    Tables::builtin().map_err(|e| format!("the built-in BCPack tables: {e}"))
}

/// Reads `request.source`'s file for `source_size` bytes at `offset` — out of
/// `source`, the bytes a merge's read already brought in, where they cover
/// this request's own range.
///
/// The range is checked against the file's length first: a request past the
/// end fails with [`END_OF_FILE`] instead of allocating the size it asked for
/// (a title ask can be `u32::MAX`, 4 GiB) on the way to failing. The length
/// itself is asked of the host once and kept ([`File::len`]).
fn read_file_bytes<'a>(
    request: &Request,
    source: Option<Prefetched<'a>>,
) -> Result<Cow<'a, [u8]>, HRESULT> {
    let size = request.source_size as usize;
    if size == 0 {
        return Ok(Cow::Owned(Vec::new()));
    }
    // A merged read's bytes for this request, when it holds them whole: no
    // allocation and no read at all.
    if let Some(bytes) = source.and_then(|span| span.slice(request.offset, u64::from(request.source_size))) {
        return Ok(Cow::Borrowed(bytes));
    }
    // SAFETY: a file object we created; `QueuedRequest` holds a reference on
    // it until the request finishes.
    let state = &unsafe { &*request.source.cast::<Instance<File>>() }.state;
    let file_len = state.len().map_err(|error| from_win32(&error))?;
    if request
        .offset
        .checked_add(u64::from(request.source_size))
        .is_none_or(|end| end > file_len)
    {
        return Err(END_OF_FILE);
    }
    let mut bytes = vec![0; size];
    read_into(request, &mut bytes)?;
    Ok(Cow::Owned(bytes))
}

/// A compressed request's source: borrowed from memory, or read from the
/// file.
fn read_source<'a>(request: &Request, source: Option<Prefetched<'a>>) -> Result<Cow<'a, [u8]>, HRESULT> {
    let _zone = larp_tracy::zone!("dstorage: read the source");
    let size = request.source_size as usize;
    if request.options & MEMORY_SOURCE != 0 {
        // SAFETY: the title's source holds `size` bytes until completion.
        let bytes = unsafe { std::slice::from_raw_parts(request.source.cast(), size) };
        return Ok(Cow::Borrowed(bytes));
    }
    read_file_bytes(request, source)
}

/// Fills `out` (the source size) from the request's file or memory, and
/// counts what it asked for.
fn read_into(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    let _zone = larp_tracy::zone!("dstorage: read");
    // All of `out` is asked of the source at the start, so a read that fails
    // part-way counts its whole source; the requests line's `failed` is how
    // a window says whether any did. A memory source is a copy, not disk
    // traffic, and the same line's `memory` count says how much of it there
    // was. A store hit never comes through here — its decoded bytes come
    // back from the store instead — which is why the rate is the read
    // path's alone.
    stats::read_bytes(out.len() as u64);
    stats::timed(Phase::Read, || read_from(request, out))
}

fn read_from(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    if request.options & MEMORY_SOURCE != 0 {
        // SAFETY: the title's source holds `out.len()` bytes until completion.
        out.copy_from_slice(unsafe { std::slice::from_raw_parts(request.source.cast(), out.len()) });
        return Ok(());
    }
    // SAFETY: a file object we created; `QueuedRequest` holds a reference on
    // it until the request finishes.
    let state = &unsafe { &*request.source.cast::<Instance<File>>() }.state;
    fill_from(state, request.offset, out)
}

/// Fills `out` from `state`'s file at `offset`: the read a request's source and
/// a merged group's span both go through, through a handle of its own where the
/// arm opens them, so concurrent workers do not queue behind one synchronous
/// file object (`File::reader`).
fn fill_from(state: &File, offset: u64, out: &mut [u8]) -> Result<(), HRESULT> {
    let reader = state.reader();
    let file = reader.as_ref().unwrap_or(&state.file);
    let mut done = 0;
    let read = loop {
        if done == out.len() {
            break Ok(());
        }
        match file.seek_read(&mut out[done..], offset + done as u64) {
            Ok(0) => break Err(END_OF_FILE),
            Ok(n) => done += n,
            Err(error) => break Err(from_win32(&error)),
        }
    };
    if let Some(reader) = reader {
        state.readers.lock().unwrap_or_else(|e| e.into_inner()).push(reader);
    }
    read
}

/// Reads `span` bytes of the head's source file from the head's offset: one
/// read for a group where each request would have had its own.
///
/// `None` if the read fails or comes short, and then the group reads one
/// request at a time — each failing, or not, exactly as it would have without
/// the merge. So a span past the file's end costs one failed read and never a
/// request served bytes it did not ask for, and nothing here is a cache: the
/// bytes live as long as the group that asked for them.
fn read_span(head: &Job, span: u64) -> Option<Vec<u8>> {
    let _zone = larp_tracy::zone!("dstorage: read a merged span", "{} B", span);
    let size = usize::try_from(span).ok().filter(|&size| size > 0)?;
    // SAFETY: a file object we created; the head's `QueuedRequest` holds a
    // reference on it until it has run.
    let state = &unsafe { &*head.request.source.cast::<Instance<File>>() }.state;
    let mut bytes = vec![0; size];
    match stats::timed(Phase::Read, || fill_from(state, head.request.offset, &mut bytes)) {
        Ok(()) => {
            // The window's bytes are what was read, once: `read_into` counts
            // a request's own read, and this is the read that replaced them.
            stats::read_bytes(span);
            Some(bytes)
        }
        Err(_) => None,
    }
}

/// Runs `fill` on the destination's first `len` bytes; `fill` returns how
/// many it produced. GPU-visible destinations are host memory like the
/// rest (GPU address = CPU address), so the address is written in place.
/// `into` is where the destination lies, asked at the request's enqueue
/// ([`Command::Read`]). One inside a mip handle's transient buffer
/// (`larp_gpu::mips::read_into`) is the layer's own memory: written
/// there, with nothing announced. One that is a handle, or that runs past
/// such a buffer, is no memory to write: the request fails.
fn into_destination(
    request: &Request,
    into: Option<&Destination>,
    len: usize,
    fill: impl FnOnce(&mut [u8]) -> Result<usize, HRESULT>,
) -> Result<(), HRESULT> {
    let _zone = larp_tracy::zone!("dstorage: into the destination");
    match into {
        Some(Destination::Title) => {}
        Some(Destination::Buffer(_)) => {
            // SAFETY: the buffer holds the request's `destination_size`
            // bytes, at least `len`, and the request's hold keeps them until
            // it has run.
            let out = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), len) };
            return fill(out).map(drop);
        }
        // (None: a page destination, which `execute` fails before.)
        Some(Destination::Refused) | None => return Err(E_INVALIDARG),
    }
    // Opens the guarded blocks. `fill` writes from user mode (a file read is
    // read beside first, see `execute`), so a block guarded again meanwhile
    // faults into the guard instead of failing the write.
    larp_gpu::kernel_write_begins(request.destination as usize, len);
    // SAFETY: the title's destination holds `destination_size` bytes, at
    // least `len`, and nothing else writes it until completion.
    let out = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), len) };
    let done = fill(out);
    // The GPU side is told the bytes changed once they are in: `fill` reads
    // the file and decodes, and told before it a submission or a texture
    // drain that began meanwhile took the destination half written, with
    // nothing to tell it again. (After a failure too: part may be written.)
    larp_gpu::kernel_wrote(request.destination as usize, len);
    done.map(drop)
}

/// Slots by the 2020 order, which the argument shapes at
/// the title's call sites match (0x18, 0x20, 0x30 and 0x40 are called).
/// Spare slots follow, as on the factory: a method a newer interface adds
/// logs its offset instead of jumping into whatever lies past the table.
static QUEUE_VTABLE: Methods<16> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<Queue> as *const (),
    release::<Queue> as *const (),
    enqueue_request as *const (), // 0x18
    enqueue_status as *const (),  // 0x20
    missing::<5> as *const (),    // 0x28 (2020: fence signal)
    submit as *const (),          // 0x30
    missing::<7> as *const (),    // 0x38 (2020: cancel by tag)
    close as *const (),           // 0x40
    missing::<9> as *const (),    // 0x48 (2020: error event)
    missing::<10> as *const (),   // 0x50 (2020: error record)
    missing::<11> as *const (),   // 0x58 (2020: queue info)
    missing::<12> as *const (),
    missing::<13> as *const (),
    missing::<14> as *const (),
    missing::<15> as *const (),
]);

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dstorage",
        dlls: &["xcrdapi.dll"],
        exports: vec![hle_export!(DStorageGetFactory)],
    }
}

#[cfg(test)]
mod priority_tests {
    use super::{WorkerPriority, worker_priority};

    /// The switch's grammar: `below` is the pool's old arm; `normal`, an
    /// unset or empty value and every word the switch does not know are
    /// `normal`, so the default is what a typo gets and cannot move the pool
    /// by accident on a run whose whole point was to leave it alone.
    #[test]
    fn the_priority_switch_reads_below_and_everything_else_is_normal() {
        assert_eq!(worker_priority(Some("below")), WorkerPriority::Below);
        assert_eq!(worker_priority(Some("BELOW")), WorkerPriority::Below, "the word's case is not the switch's");
        assert_eq!(worker_priority(Some(" below\n")), WorkerPriority::Below, "nor is its space");
        assert_eq!(worker_priority(Some("normal")), WorkerPriority::Normal);
        assert_eq!(worker_priority(Some("1")), WorkerPriority::Normal, "a number is no arm");
        for word in [None, Some(""), Some("   "), Some("Normal"), Some("high"), Some("below1")] {
            assert_eq!(
                worker_priority(word),
                WorkerPriority::Normal,
                "{word:?} is not the old arm: the default"
            );
        }
    }

    /// The start line's word is the parse's own: a value that parses to an
    /// arm prints as that arm, so the line cannot name one priority while the
    /// workers run at the other, and the unset switch says what it applied.
    #[test]
    fn each_priority_prints_the_word_it_parsed_from() {
        assert_eq!(WorkerPriority::Below.word(), "below");
        assert_eq!(WorkerPriority::Normal.word(), "normal");
        for word in ["below", "normal"] {
            assert_eq!(worker_priority(Some(word)).word(), word);
        }
        assert_eq!(worker_priority(None).word(), "normal", "unset prints the default it applied");
    }
}

#[cfg(test)]
mod seek_tests {
    use super::{
        DeviceClass, Handles, ReaderProbe, ResolvedSeek, SeekArm, SeekSwitch, SeekWhy, resolve_seek, seek_switch,
    };

    /// The switch's grammar: `none` and `seek` force an arm, `auto`, an unset
    /// or empty value are the arm that fits the device, and every other word
    /// is refused — `auto`, with the word kept for the start line. No typo
    /// enters an arm under measurement.
    #[test]
    fn the_seek_switch_reads_its_three_words_and_refuses_the_rest() {
        assert_eq!(seek_switch(None).arm, SeekArm::Auto, "unset is the read path as it was");
        assert_eq!(seek_switch(Some("")).arm, SeekArm::Auto, "an empty value too");
        assert_eq!(seek_switch(Some("   ")).arm, SeekArm::Auto, "and one of spaces");
        assert_eq!(seek_switch(Some("auto")).arm, SeekArm::Auto);
        assert_eq!(seek_switch(Some("AUTO")).arm, SeekArm::Auto, "the word's case is not the switch's");
        assert_eq!(seek_switch(Some(" none\n")).arm, SeekArm::NoSeek, "nor is its space");
        assert_eq!(seek_switch(Some("SEEK")).arm, SeekArm::Seek);
        for word in [None, Some(""), Some("auto"), Some("none"), Some("seek")] {
            assert_eq!(seek_switch(word).refused, None, "{word:?} is a word the switch knows");
        }
        // Refused: the arm is the one that changes nothing, and the word is
        // kept exactly as given, for the line that has to say so.
        for word in ["nnoe", "1", "0", "off", "nos", "seekk", "auto1"] {
            let switch = seek_switch(Some(word));
            assert_eq!(switch.arm, SeekArm::Auto, "{word:?} is no arm: the read path as it was");
            assert_eq!(switch.refused.as_deref(), Some(word), "{word:?} is named as refused");
        }
        assert_eq!(
            seek_switch(Some(" NNOE ")).refused.as_deref(),
            Some(" NNOE "),
            "the refused word prints as it was set, not trimmed"
        );
    }

    /// The resolution, purely: the arm `auto` takes out of every answer the
    /// device can give, and why it took it. The four answers a run can meet —
    /// the volume says it pays for seeks, says it does not, does not answer
    /// at all (Wine's ioctl), and a handle per worker that will not open —
    /// are the table; the host's device class and the probe are the axes.
    ///
    /// This is the whole of the change tested off the device: the files are
    /// the title's, so a resolution proved only by a run is proved by nothing
    /// until that run.
    #[test]
    fn auto_resolves_to_the_arm_the_device_answers_for() {
        // The volume answered: its property decides, either way.
        assert_eq!(
            resolve_seek(SeekArm::Auto, Some(true), DeviceClass::Unknown, ReaderProbe::NotProbed),
            ResolvedSeek { handles: Handles::One, why: SeekWhy::VolumeSeekPenalty }
        );
        assert_eq!(
            resolve_seek(SeekArm::Auto, Some(false), DeviceClass::Unknown, ReaderProbe::NotProbed),
            ResolvedSeek { handles: Handles::PerWorker, why: SeekWhy::VolumeNoSeekPenalty }
        );
        // No answer — the ioctl Wine refuses — is not "pays for seeks": the
        // arm is a handle per worker, and the line says the query failed
        // rather than reading as a choice the device made.
        for probe in [ReaderProbe::NotProbed, ReaderProbe::Opened] {
            assert_eq!(
                resolve_seek(SeekArm::Auto, None, DeviceClass::Unknown, probe),
                ResolvedSeek { handles: Handles::PerWorker, why: SeekWhy::QueryFailed },
                "a volume that could not be asked is not one that pays for seeks"
            );
        }
        // The host's device class decides first, and the volume's answer does
        // not move it: it is the same fact, asked where Wine cannot lose the
        // call.
        for answer in [None, Some(true), Some(false)] {
            assert_eq!(
                resolve_seek(SeekArm::Auto, answer, DeviceClass::SolidState, ReaderProbe::Opened),
                ResolvedSeek { handles: Handles::PerWorker, why: SeekWhy::DeviceSolidState },
                "an SSD is a handle per worker whatever the ioctl said ({answer:?})"
            );
            assert_eq!(
                resolve_seek(SeekArm::Auto, answer, DeviceClass::Rotational, ReaderProbe::NotProbed),
                ResolvedSeek { handles: Handles::One, why: SeekWhy::DeviceRotational },
                "a spinning disk keeps one handle whatever the ioctl said ({answer:?})"
            );
        }
        // Fail closed: an arm that wanted a handle per worker gets one handle
        // when the host will not open one, the reason names the limit, and
        // the run starts.
        for (answer, device) in
            [(None, DeviceClass::Unknown), (Some(false), DeviceClass::Unknown), (None, DeviceClass::SolidState)]
        {
            assert_eq!(
                resolve_seek(SeekArm::Auto, answer, device, ReaderProbe::Refused),
                ResolvedSeek { handles: Handles::One, why: SeekWhy::ReaderLimit },
                "a refused handle is one handle, not a failed run ({answer:?}, {device:?})"
            );
        }
    }

    /// `seek` and `none` behave exactly as they did: the switch names the
    /// arm, and neither the volume nor the host's device class moves it. Only
    /// a handle that will not open turns `none` into one handle — recorded as
    /// the reason, never as a failed run.
    #[test]
    fn the_forced_arms_ignore_the_device() {
        for answer in [None, Some(true), Some(false)] {
            for device in [DeviceClass::Unknown, DeviceClass::Rotational, DeviceClass::SolidState] {
                assert_eq!(
                    resolve_seek(SeekArm::Seek, answer, device, ReaderProbe::NotProbed),
                    ResolvedSeek { handles: Handles::One, why: SeekWhy::Forced },
                    "seek is the control: one handle ({answer:?}, {device:?})"
                );
                assert_eq!(
                    resolve_seek(SeekArm::NoSeek, answer, device, ReaderProbe::Opened),
                    ResolvedSeek { handles: Handles::PerWorker, why: SeekWhy::Forced },
                    "none is a handle per worker ({answer:?}, {device:?})"
                );
            }
        }
        assert_eq!(
            resolve_seek(SeekArm::NoSeek, None, DeviceClass::Unknown, ReaderProbe::Refused),
            ResolvedSeek { handles: Handles::One, why: SeekWhy::ReaderLimit },
            "a forced arm with no handle to open keeps the one it has"
        );
    }

    /// `LARP_DSTORAGE_DEVICE`'s two words and nothing else: a host that says
    /// neither is a host that did not answer, and the resolution falls
    /// through to the volume's property — not to a guess at a typo's meaning.
    #[test]
    fn the_device_class_reads_two_words_and_no_others() {
        for word in ["ssd", "SSD", " ssd\n"] {
            assert_eq!(DeviceClass::from_word(Some(word)), DeviceClass::SolidState, "{word:?}");
        }
        for word in ["hdd", "HDD", " hdd "] {
            assert_eq!(DeviceClass::from_word(Some(word)), DeviceClass::Rotational, "{word:?}");
        }
        for word in [None, Some(""), Some("   "), Some("rotational"), Some("0"), Some("1"), Some("nvme")] {
            assert_eq!(DeviceClass::from_word(word), DeviceClass::Unknown, "{word:?} is no answer");
        }
        assert_eq!(DeviceClass::SolidState.word(), "ssd", "the word the line quotes back");
        assert_eq!(DeviceClass::Rotational.word(), "hdd");
    }

    /// Each arm prints the word the switch reads, so the start line cannot
    /// name one arm while the files were given another.
    #[test]
    fn each_arm_prints_the_word_that_parsed_to_it() {
        for (word, arm) in [("auto", SeekArm::Auto), ("none", SeekArm::NoSeek), ("seek", SeekArm::Seek)] {
            assert_eq!(arm.word(), word);
            assert_eq!(seek_switch(Some(word)).arm.word(), word);
        }
        assert_eq!(seek_switch(None).arm.word(), "auto", "unset prints the arm it applied");
        // The three words are the three arms and nothing else: a fourth word
        // is a refusal by construction (`SeekArm::WORDS`).
        assert_eq!(SeekArm::WORDS.len(), 3);
        assert_eq!(SeekSwitch { arm: SeekArm::Auto, refused: None }.arm.word(), "auto");
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    /// The switch and its two numbers: an off word, an unset value and a word
    /// no switch takes read as off, the four on words as on, and the caps come
    /// from their own numbers — a number the parse cannot read is the default
    /// and not a cap of zero, so a run that meant to coalesce keeps its merge
    /// while the start line prints what it got.
    #[test]
    fn the_coalesce_switch_reads_its_words_and_its_two_numbers() {
        let off = |switch: Option<&str>| !merge_limits(switch, None, None).on();
        for word in [None, Some(""), Some("   "), Some("0"), Some("off"), Some("no"), Some("FALSE")] {
            assert!(off(word), "{word:?} is not an arm: the read path as it was");
        }
        for word in ["1", "on", "true", "yes", " ON "] {
            assert!(merge_limits(Some(word), None, None).on(), "{word:?} is the arm");
        }
        // The default caps, and the numbers read from their own vars.
        let on = merge_limits(Some("1"), None, None);
        assert_eq!((on.bytes, on.wait_us), (MERGE_BYTES, MERGE_WAIT_US), "the defaults");
        let read = merge_limits(Some("1"), Some("512"), Some("250"));
        assert_eq!((read.bytes, read.wait_us), (512 << 10, 250), "the numbers as set");
        // Clamped, and a number that is no number is the default.
        assert_eq!(merge_limits(Some("1"), Some("1"), None).bytes, MERGE_BYTES_MIN, "under the floor");
        assert_eq!(merge_limits(Some("1"), Some("99999"), None).bytes, MERGE_BYTES_MAX, "over the ceiling");
        assert_eq!(merge_limits(Some("1"), Some("lots"), None).bytes, MERGE_BYTES, "not a number");
        assert_eq!(merge_limits(Some("1"), None, Some("-5")).wait_us, MERGE_WAIT_US, "not a number");
        assert_eq!(merge_limits(Some("1"), None, Some("99")).wait_us, 99, "and a number is its number");
        // Off, the caps are nothing and no clock is read for them.
        assert_eq!(merge_limits(None, Some("512"), Some("250")), Merge::OFF, "off is off");
    }

    /// Only a source that starts exactly where the merge ends joins it: a gap
    /// would read bytes nobody asked for, an overlap would put the same bytes
    /// in the buffer twice, another file is another read, and an empty source
    /// has nothing to add.
    #[test]
    fn only_a_contiguous_source_in_the_same_file_joins_the_read() {
        let (file, max) = (8usize, 1 << 20);
        let next = |file, offset, bytes| Source { file, offset, bytes };
        assert!(joins(1024, 1024, next(file, 1024, 512), file, max), "contiguous");
        assert!(!joins(1024, 1024, next(file, 1536, 512), file, max), "a gap");
        assert!(!joins(1024, 1024, next(file, 900, 512), file, max), "an overlap");
        assert!(!joins(1024, 1024, next(9, 1024, 512), file, max), "another file");
        assert!(!joins(1024, 1024, next(file, 1024, 0), file, max), "an empty source");
        // The head's own source is the first merge: it is where `end` comes
        // from, so the rule holds for the first neighbour and every one after.
        assert!(joins(Source { file, offset: 0, bytes: 1024 }.end(), 1024, next(file, 1024, 1024), file, max));
    }

    /// A request that is not a file read never joins a merge, and neither does
    /// one the decoded-result store may serve: the span read would be traffic
    /// for bytes a hit then ignores, and the store cannot say which ones it
    /// holds without doing the read.
    #[test]
    fn only_a_request_that_must_read_its_file_is_merged() {
        let request = |options, size| Request {
            options,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: 4096,
            source: 8 as *const c_void,
            offset: 0,
            source_size: size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        let merged = |options, size| mergeable(&request(options, size));
        assert!(merged(0, 4096), "a plain file read");
        assert!(merged(ZLIB, 4096), "a zlib file read");
        assert!(!merged(BCPACK, 4096), "the store may serve it with no read at all");
        assert!(!merged(ZLIB | BCPACK, 4096), "and it may serve this one too");
        assert!(!merged(MEMORY_SOURCE, 4096), "no file to read");
        assert!(!merged(0, 0), "nothing to read");
    }

    /// The byte cap is the merge's own: a neighbour that would take it past the
    /// cap is not merged, and the one behind it is not either (the caller
    /// stops where the merge stops, so the queue is never re-ordered to find a
    /// smaller one).
    #[test]
    fn a_merge_stops_at_the_byte_cap() {
        let (file, cap) = (1usize, 4096);
        let next = |offset, bytes| Source { file, offset, bytes };
        assert!(joins(2048, 2048, next(2048, 2048), file, cap), "reaches the cap exactly");
        assert!(!joins(2048, 2048, next(2048, 2049), file, cap), "one byte over");
        assert!(!joins(4096, 4096, next(4096, 1), file, cap), "already at the cap");
        // A cap of nothing merges nothing, whatever is contiguous behind it.
        assert!(!joins(0, 0, next(0, 512), file, 0), "no cap, no merge");
    }

    /// The wait cap: a head that has already waited in its queue past the cap
    /// takes no neighbour at all, so a read that must not wait is not grown by
    /// its neighbours' bytes. Nothing in the group waits for a neighbour to
    /// arrive — it is built from what is already queued — and this is the one
    /// bound on what a merge may add to a head's own read.
    #[test]
    fn a_head_that_waited_past_the_cap_takes_no_neighbour() {
        assert!(takes_neighbours(0, MERGE_WAIT_US), "a head that just landed takes them");
        assert!(takes_neighbours(MERGE_WAIT_US, MERGE_WAIT_US), "at the cap it still does");
        assert!(!takes_neighbours(MERGE_WAIT_US + 1, MERGE_WAIT_US), "past it, it reads alone");
        assert!(takes_neighbours(0, 0), "a cap of zero bounds a head that has not waited");
        assert!(!takes_neighbours(1, 0), "and one that has");
    }

    /// A span's bytes for a request: its own range and no other. A request
    /// whose range the span does not hold reads the file itself, which is the
    /// read path it has always had — never bytes that are not its own.
    #[test]
    fn a_span_serves_the_range_it_holds_and_no_other() {
        let bytes: Vec<u8> = (0..64u8).collect();
        let span = Prefetched { base: 1024, bytes: &bytes };
        assert_eq!(span.slice(1024, 8), Some(&bytes[..8]), "at the span's start");
        assert_eq!(span.slice(1064, 24), Some(&bytes[40..64]), "at its end, whole");
        assert_eq!(span.slice(1064, 25), None, "one byte past its end");
        assert_eq!(span.slice(1023, 4), None, "one byte before its start");
        assert_eq!(span.slice(2048, 4), None, "outside it altogether");
        assert_eq!(span.slice(u64::MAX, 4), None, "no range at all, and no panic");
        assert_eq!(span.slice(1024, 0), Some(&bytes[..0]), "an empty range is empty, not missing");
    }
}

#[cfg(test)]
mod inflate_tests {
    use super::{Inflater, inflate_through, inflate_zlib, inflater};

    /// A zlib stream of `bytes`, made with zlib-rs — the fallback arm's own
    /// deflater, so the comparison is against the inflater a run falls back to.
    fn compressed(bytes: &[u8]) -> Vec<u8> {
        let mut buf = vec![0u8; zlib_rs::compress_bound(bytes.len())];
        let (stream, rc) = zlib_rs::compress_slice(&mut buf, bytes, zlib_rs::DeflateConfig::default());
        assert_eq!(rc, zlib_rs::ReturnCode::Ok, "compressing {} bytes: {rc:?}", bytes.len());
        stream.to_vec()
    }

    /// The bytes the tests inflate: a pattern with matches and literals.
    fn payload(size: usize) -> Vec<u8> {
        (0..size).map(|i| if i % 4 == 0 { b'G' } else { (i.wrapping_mul(37) >> 3) as u8 }).collect()
    }

    /// The switch's grammar: exactly `libdeflate` (any case, space ignored)
    /// opts into libdeflate; an unset or empty value and every other word —
    /// `zlib`, `zlib-rs`, `0`, a typo — take zlib-rs, the default.
    #[test]
    fn the_inflate_switch_opts_into_libdeflate_and_defaults_to_zlib_rs() {
        for word in ["libdeflate", "LIBDEFLATE", " libdeflate "] {
            assert_eq!(inflater(Some(word)), Inflater::Libdeflate, "{word:?} is the libdeflate arm");
        }
        for word in [None, Some(""), Some("   "), Some("zlib"), Some("zlib-rs"), Some("0"), Some("no"), Some("1")] {
            assert_eq!(
                inflater(word),
                Inflater::Zlib,
                "{word:?} is not the libdeflate arm: zlib-rs is the default and a typo's arm"
            );
        }
    }

    /// A decompressor that could not be made — injected as `None`, because out
    /// of memory is not a test's lever — does not fail the read: the fallback
    /// is what took the stream, and it produced the bytes that went in.
    #[test]
    fn a_decompressor_that_could_not_be_made_falls_back_to_zlib_rs() {
        let original = payload(4096);
        let stream = compressed(&original);
        let mut out = vec![0u8; original.len()];

        let took_it = std::cell::Cell::new(false);
        let result = inflate_through(None, &stream, &mut out, |source, dest| {
            took_it.set(true);
            inflate_zlib(source, dest)
        });

        assert!(took_it.get(), "with no decompressor the fallback must read the stream");
        assert_eq!(result, Ok(original.len()), "the read still succeeds");
        assert_eq!(out, original, "and to the bytes that went in");
    }

    /// A decompressor that was made reads the same stream to the same bytes as
    /// the zlib arm, and the fallback is not consulted — so `None` is a
    /// fallback and not a different answer.
    #[test]
    fn a_decompressor_that_was_made_agrees_with_the_zlib_arm() {
        let original = payload(64 << 10);
        let stream = compressed(&original);
        let mut through_libdeflate = vec![0u8; original.len()];
        let mut d = larp_deflate::Decompressor::new().expect("a decompressor");

        let fell_back = std::cell::Cell::new(false);
        let result = inflate_through(Some(&mut d), &stream, &mut through_libdeflate, |source, dest| {
            fell_back.set(true);
            inflate_zlib(source, dest)
        });

        assert_eq!(result, Ok(original.len()));
        assert!(!fell_back.get(), "a decompressor that was made must be the one that ran");
        assert_eq!(through_libdeflate, original, "libdeflate's bytes");

        let mut through_zlib = vec![0u8; original.len()];
        assert_eq!(inflate_zlib(&stream, &mut through_zlib), Ok(original.len()));
        assert_eq!(through_libdeflate, through_zlib, "the two arms must agree byte for byte");
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    /// The queue's table has spare slots past the 2020 ones, each its own
    /// logging stub, so a newer method never jumps past the table.
    #[test]
    fn the_queue_table_has_room_after_its_last_method() {
        let table = &QUEUE_VTABLE.0;
        assert!(table.len() >= 16, "{} slots", table.len());
        let spares = &table[12..];
        assert!(spares.iter().all(|f| !f.is_null()));
        for (i, f) in spares.iter().enumerate() {
            assert!(!spares[..i].contains(f), "spare slot {} repeats", 12 + i);
        }
    }

    #[test]
    fn the_staging_gate_charges_plain_files_and_the_overlapping_decode_buffers() {
        let base = Request {
            options: 0, destination: std::ptr::null_mut(), _page_offset: 0, destination_size: 64 << 20,
            source: std::ptr::null(), offset: 0, source_size: 8 << 20, intermediate_size: 24 << 20,
            tag: 0, name: std::ptr::null(),
        };
        let size = |options| staging_bytes(&Request { options, ..base });
        assert_eq!(size(0) * 4, STAGING);
        assert_eq!(size(MEMORY_SOURCE), 0);
        assert_eq!(size(ZLIB), 8 << 20);
        assert_eq!(size(ZLIB | 2), STAGING);
        assert_eq!(size(MEMORY_SOURCE | ZLIB | 2), 24 << 20);
    }

    fn queue_for_test() -> *mut Instance<Queue> {
        let desc = QueueDesc { source_type: 0, capacity: 8, priority: 0, name: std::ptr::null(), unknown: 1 };
        let mut raw = std::ptr::null_mut();
        assert_eq!(create_queue(std::ptr::null(), &desc, std::ptr::null(), &mut raw), S_OK);
        raw.cast()
    }

    /// The bytes of a test file, 64 of them, and the path they are written
    /// to.
    fn reading_file(name: &str) -> (std::path::PathBuf, Vec<u8>) {
        reading_file_of(name, 64)
    }

    /// The bytes of a test file of `size`, each byte its own offset's low
    /// byte, and the path they are written to: a source whose every byte says
    /// where it came from, so a read served from the wrong place is visible.
    fn reading_file_of(name: &str, size: usize) -> (std::path::PathBuf, Vec<u8>) {
        let path = std::env::temp_dir().join(format!("larp-dstorage-{name}-{}", std::process::id()));
        let bytes: Vec<u8> = (0..size).map(|n| n as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        (path, bytes)
    }

    /// The request that reads `source_size` bytes at `offset` from `file`.
    fn read_request(file: *const c_void, offset: u64, source_size: u32) -> Request {
        Request {
            options: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: source_size,
            source: file,
            offset,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        }
    }

    /// Workers reading one file at once each read through a handle of their
    /// own, which is kept for the next read: what the forced arm buys, and
    /// what a duplicated handle would not (its reads would still wait for
    /// each other).
    #[test]
    fn concurrent_reads_of_a_file_take_handles_of_their_own() {
        let (path, bytes) = reading_file("readers");
        let state = File::new(std::fs::File::open(&path).unwrap(), Handles::PerWorker, None);
        let (mut a, mut b) = (state.reader().unwrap(), state.reader().unwrap());
        let handles = [state.file.as_raw_handle(), a.as_raw_handle(), b.as_raw_handle()];
        assert!(handles[0] != handles[1] && handles[0] != handles[2] && handles[1] != handles[2]);
        // Each its own file object (a duplicated handle would share one, and
        // its reads would still wait for each other): positions are apart.
        use std::io::Seek;
        a.seek(std::io::SeekFrom::Start(9)).unwrap();
        assert_eq!(b.stream_position().unwrap(), 0);
        state.readers.lock().unwrap().extend([a, b]);

        let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
        let mut out = [0u8; 16];
        assert_eq!(read_from(&read_request(file.cast_const(), 40, 16), &mut out), Ok(()));
        assert_eq!(out[..], bytes[40..56]);
        let mut past = [0u8; 32];
        assert_eq!(read_from(&read_request(file.cast_const(), 40, 32), &mut past), Err(END_OF_FILE));
        // SAFETY: created above and not shared.
        assert_eq!(unsafe { &*file.cast::<Instance<File>>() }.state.readers.lock().unwrap().len(), 2);
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    /// The resolved arm is the arm the file gets: one handle where the arm
    /// says one, a handle per worker where it says that, each reading the
    /// right bytes, and a reopened handle is kept for the next read while
    /// none is opened otherwise.
    #[test]
    fn the_resolved_arm_is_the_arm_the_file_reads_through() {
        let (path, bytes) = reading_file("seeks");
        for (handles, side_by_side) in [(Handles::One, false), (Handles::PerWorker, true)] {
            let state = File::new(std::fs::File::open(&path).unwrap(), handles, None);
            assert_eq!(state.reader().is_some(), side_by_side, "{handles:?}");
            let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
            let mut out = [0u8; 16];
            assert_eq!(read_from(&read_request(file.cast_const(), 8, 16), &mut out), Ok(()), "{handles:?}");
            assert_eq!(out[..], bytes[8..24]);
            // SAFETY: created above and not shared.
            let kept = unsafe { &*file.cast::<Instance<File>>() }.state.readers.lock().unwrap().len();
            assert_eq!(kept, usize::from(side_by_side), "a reopened handle is kept, and none is opened at {handles:?}");
            release::<File>(file.cast());
        }

        // The real path through `open_file`: the file starts on the arm the
        // resolution settled, which is the arm the start line prints — so the
        // line and the read path cannot disagree.
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut raw = std::ptr::null_mut();
        assert_eq!(open_file(std::ptr::null(), wide.as_ptr(), std::ptr::null(), &mut raw), S_OK);
        // SAFETY: just created and not shared.
        let state = &unsafe { &*raw.cast::<Instance<File>>() }.state;
        assert_eq!(
            state.no_readers.load(Ordering::Relaxed),
            resolved_seek().handles == Handles::One,
            "the arm resolved_seek names ({:?})",
            resolved_seek()
        );
        assert_eq!(seek_penalty(&state.file), seek_penalty(&state.file), "the volume's answer is not a coin");
        release::<File>(raw.cast());
        std::fs::remove_file(&path).unwrap();
    }

    /// A file the host refuses to reopen stops trying and reads through its
    /// own handle, to the end and past, with its bytes right — the fallback
    /// the forced arm must keep. The refusal is made by moving the file away
    /// from its name, which a reopen by name cannot find: no dependence on
    /// the host enforcing a share mode.
    #[test]
    fn a_file_that_cannot_be_reopened_reads_through_its_own_handle() {
        let (path, bytes) = reading_file("unshared");
        let moved = path.with_extension("moved");
        let state = File::new(std::fs::File::open(&path).unwrap(), Handles::PerWorker, None);
        std::fs::rename(&path, &moved).unwrap();
        assert!(state.reader().is_none(), "a handle that cannot be reopened is none");
        assert!(state.no_readers.load(Ordering::Relaxed), "and it is not tried again");

        let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
        for _ in 0..2 {
            let mut out = [0u8; 16];
            assert_eq!(read_from(&read_request(file.cast_const(), 48, 16), &mut out), Ok(()));
            assert_eq!(out[..], bytes[48..64]);
            assert_eq!(read_from(&read_request(file.cast_const(), 56, 32), &mut out), Err(END_OF_FILE));
        }
        // SAFETY: created above and not shared.
        assert!(
            unsafe { &*file.cast::<Instance<File>>() }.state.readers.lock().unwrap().is_empty(),
            "no handle was opened after the refusal"
        );
        release::<File>(file.cast());
        std::fs::remove_file(&moved).unwrap();
    }

    #[test]
    fn cancelling_a_queue_leaves_an_overlapping_running_read_protected() {
        let (a, b) = (queue_for_test(), queue_for_test());
        let mut bytes = [0u8; 96];
        let source = [1u8; 32];
        let at = bytes.as_ptr() as usize;
        let r = Request {
            options: MEMORY_SOURCE, destination: bytes.as_mut_ptr().cast(), _page_offset: 0, destination_size: 32,
            source: source.as_ptr().cast(), offset: 0, source_size: 32, intermediate_size: 0, tag: 0, name: std::ptr::null(),
        };
        enqueue_request(a, &r);
        enqueue_request(b, &r);
        enqueue_request(b, &Request { destination: bytes[64..].as_mut_ptr().cast(), ..r });
        assert!(destination_in_flight(at + 64, 32));

        let scheduler = scheduler().unwrap();
        let job = {
            let mut lanes = scheduler.lock();
            // SAFETY: the test holds its newly created queue until `release`.
            let id = unsafe { (*a).state.id };
            lanes.submit(id);
            assert!(lanes.destinations.meets(at, 32));
            let job = started(&mut lanes).expect("the submitted read");
            assert_eq!(job.lane, id);
            job
        };
        close(b);
        assert!(!destination_in_flight(at + 64, 32));
        assert!(destination_in_flight(at + 31, 1));
        scheduler.lock().finish(&job, Err(E_INVALIDARG), Split::default());
        assert!(!destination_in_flight(at, 32));
        release(a);
        release(b);
    }

    #[test]
    fn dstorage_workers_are_capped_by_installed_memory() {
        assert_eq!(dstorage_workers_for(Some(15), 16), 4);
        assert_eq!(dstorage_workers_for(Some(16), 16), 4);
        assert_eq!(dstorage_workers_for(Some(17), 16), 6);
        assert_eq!(dstorage_workers_for(Some(23), 16), 6);
        assert_eq!(dstorage_workers_for(Some(24), 16), 6);
        assert_eq!(dstorage_workers_for(Some(25), 16), 12);
        assert_eq!(dstorage_workers_for(Some(31), 24), 12);
        assert_eq!(dstorage_workers_for(Some(32), 16), 12);
        assert_eq!(dstorage_workers_for(Some(33), 32), 16);
        assert_eq!(dstorage_workers_for(Some(63), 32), 16);
        assert_eq!(dstorage_workers_for(Some(64), 32), 16);
        assert_eq!(dstorage_workers_for(Some(65), 32), 24);
        assert_eq!(dstorage_workers_for(Some(128), 32), 24);
        assert_eq!(dstorage_workers_for(None, 12), 8);
        assert_eq!(dstorage_workers_for(Some(32), 4), 4);
        assert_eq!(dstorage_workers_for(Some(16), 0), 1);
    }

    fn test_lanes(staging: u64) -> Lanes {
        Lanes {
            lanes: HashMap::new(),
            destinations: Default::default(),
            next_id: 0,
            next_seq: 0,
            staged: 0,
            staging,
            staging_from: StagingFrom::Default,
            starved: false,
            blocked: None,
            merge: Merge::OFF,
            in_flight: 0,
            clock: [0; PRIORITY_CLASSES],
            now: 0,
            lane_now: [0; PRIORITY_CLASSES],
            store: Default::default(),
        }
    }

    /// A start's head, for the tests that care about one read: a group with
    /// nothing behind it is the read path without coalescing.
    fn started(lanes: &mut Lanes) -> Option<Job> {
        lanes.start().map(|group| group.head)
    }

    /// One started read as the group `run_job` takes: nothing merged behind
    /// it, and its own source the span.
    fn alone(job: Job) -> Group {
        let span = u64::from(job.request.source_size);
        Group { head: job, behind: Vec::new(), span }
    }

    fn test_req(source_size: u32, options: u64) -> Request {
        Request {
            options,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: source_size,
            source: std::ptr::null(),
            offset: 0,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        }
    }

    /// The job a worker would run for one read alone: the request and its
    /// destination, with nothing merged behind it.
    fn job_of(file: *const c_void, offset: u64, source_size: u32) -> Job {
        Job {
            lane: 1,
            seq: 0,
            request: QueuedRequest::new(read_request(file, offset, source_size)),
            into: Some(Destination::Title),
            staging: u64::from(source_size),
            queued: Stamp::now(),
        }
    }

    /// `landed` for a test that writes no title memory: the mip landing is
    /// `larp_gpu`'s and not this module's.
    fn landed_nothing(_: Destination, _: bool) {}

    thread_local! {
        /// What `recording_execute` was handed, by request: the fn pointer
        /// `run_job` takes cannot close over a test's own local.
        static SEEN: std::cell::RefCell<std::sync::Arc<Mutex<Vec<(u64, Option<Vec<u8>>)>>>> =
            std::cell::RefCell::new(std::sync::Arc::new(Mutex::new(Vec::new())));
    }

    /// An `execute` that records each request's offset and the source bytes it
    /// was handed, and writes nothing: the merge's own bytes, with none of the
    /// title's memory in the way.
    fn recording_execute(
        request: &Request,
        _into: Option<&Destination>,
        source: Option<Prefetched<'_>>,
    ) -> Result<Served, HRESULT> {
        let bytes = source
            .and_then(|span| span.slice(request.offset, u64::from(request.source_size)))
            .map(<[u8]>::to_vec);
        SEEN.with(|seen| seen.borrow().lock().unwrap().push((request.offset, bytes)));
        Ok(Served::Plain)
    }

    /// The read a merge replaces is the file's own bytes: the span is the
    /// group's sources end to end, and a span the file does not hold is no
    /// span — the group then reads one request at a time, as it always did.
    #[test]
    fn a_span_the_file_does_not_hold_is_no_span() {
        let (path, bytes) = reading_file("span");
        let file = Instance::create(
            Object::new("dstorage file", &FILE_VTABLE),
            File::new(std::fs::File::open(&path).unwrap(), Handles::One, None),
        );
        let mut head = job_of(file.cast_const(), 32, 16);
        assert_eq!(read_span(&head, 32), Some(bytes[32..64].to_vec()), "the span's own bytes");
        assert_eq!(read_span(&head, 40), None, "one byte past the file's end");
        assert_eq!(read_span(&head, 0), None, "an empty span reads nothing");
        head.request.release_file();
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    /// A lane's contiguous reads are one read: `start` hands the worker the
    /// group and the span, `run_job` reads that span once, each request is
    /// still executed with its own bytes, and the window's counters say what
    /// the read path paid — three requests, one read, the bytes in one span.
    ///
    /// The read runs on its own thread and this test waits for it **with a
    /// deadline**, failing with what never arrived. A merge that blocks its
    /// own worker is a deadlock, and a deadlocked test is not a red: it is the
    /// suite's whole timeout and no evidence at all. Measured here — `run_job`
    /// held the pool's lock across the second member's read, and the gate sat
    /// on this name for 30 minutes with nothing printed (an unthreaded test
    /// cannot fail that way, and the deadline is what makes the next one cost
    /// twenty seconds instead).
    #[test]
    fn a_lane_of_contiguous_reads_is_read_once() {
        let _clean = stats::Clean::take();
        stats::set_on_for_test(Some(true));
        let deadline = std::time::Duration::from_secs(20);
        let (path, bytes) = reading_file_of("merged", 3 << 20);
        let file = Instance::create(
            Object::new("dstorage file", &FILE_VTABLE),
            File::new(std::fs::File::open(&path).unwrap(), Handles::One, None),
        );
        let mut lanes = test_lanes(32 << 20);
        lanes.merge = Merge { bytes: 4 << 20, wait_us: MERGE_WAIT_US };
        lanes.lanes.insert(1, Lane::new(0, 8));
        {
            let lane = lanes.lanes.get_mut(&1).unwrap();
            for n in 0..3u64 {
                let request = read_request(file.cast_const(), n << 20, 1 << 20);
                lane.unsubmitted.push(Command::Read(QueuedRequest::new(request), Some(Destination::Title)));
            }
        }
        lanes.submit(1);
        let scheduler = Scheduler { lanes: Mutex::new(lanes), work: Condvar::new(), finished: Condvar::new() };
        let (telling, told) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let group = scheduler.lock().start().expect("the lane's first read");
            let (behind, span) = (group.behind.len(), group.span);
            let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
            SEEN.with(|record| *record.borrow_mut() = seen.clone());
            let mut lanes = run_job(&scheduler, group, recording_execute, landed_nothing);
            // The window's counters, read the way a run reads them: the first
            // print has no interval, the second is the window's line.
            let at = std::time::Instant::now();
            let _ = lanes.store.line(at, 0, 10);
            let line = lanes.store.line(at + std::time::Duration::from_secs(1), 0, 10).store;
            drop(lanes);
            let seen = seen.lock().unwrap().clone();
            telling.send((behind, span, seen, line)).expect("the test is waiting for this");
        });
        let (behind, span, seen, line) = match told.recv_timeout(deadline) {
            Ok(read) => read,
            // The reader thread is left where it is: it is blocked, not
            // running, and joining it here would wait forever on the same
            // thing this deadline exists to stop waiting for.
            Err(_) => panic!(
                "no merged read came back in {} s: a group of contiguous requests started and never \
                 finished, so the read of it is blocked — the pool's lock taken twice by one worker, \
                 or a file read that never returns — and not a slow file",
                deadline.as_secs()
            ),
        };
        reader.join().expect("the read's own thread");
        assert_eq!(behind, 2, "both neighbours the head's read can serve");
        assert_eq!(span, 3 << 20, "one span for the three");
        assert_eq!(seen.len(), 3, "every request still runs");
        for (n, (offset, source)) in seen.iter().enumerate() {
            let expected = &bytes[(n << 20)..((n + 1) << 20)];
            assert_eq!(*offset, (n as u64) << 20, "in queue order");
            assert_eq!(
                source.as_deref(),
                Some(expected),
                "request {n} is served its own bytes, out of the one read"
            );
        }
        assert!(
            line.contains("coalesced 3 requests into 1 reads (3.00 a read), 3 MB in merged reads"),
            "the line says what the merge paid: {line}"
        );
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    /// The caps hold where the group is formed: a neighbour past the byte cap
    /// is left for its own read, one behind a gap is not reached at all, and a
    /// head that waited past the wait cap takes none of them.
    #[test]
    fn the_caps_hold_where_the_group_is_formed() {
        let (path, _) = reading_file_of("caps", 1 << 20);
        let file = Instance::create(
            Object::new("dstorage file", &FILE_VTABLE),
            File::new(std::fs::File::open(&path).unwrap(), Handles::One, None),
        );
        // Three contiguous reads of 4 KiB, and one across a gap behind them.
        let offsets = [0u64, 4096, 8192, 65536];
        let group = |merge: Merge, waited: Option<std::time::Instant>| {
            let mut lanes = test_lanes(32 << 20);
            lanes.merge = merge;
            lanes.lanes.insert(1, Lane::new(0, 8));
            {
                let lane = lanes.lanes.get_mut(&1).unwrap();
                for offset in offsets {
                    let request = read_request(file.cast_const(), offset, 4096);
                    lane.unsubmitted.push(Command::Read(QueuedRequest::new(request), Some(Destination::Title)));
                }
            }
            lanes.submit(1);
            if let Some(waited) = waited {
                let lane = lanes.lanes.get_mut(&1).unwrap();
                for waiting in lane.reads.iter_mut() {
                    waiting.since = Some(waited);
                }
            }
            let scheduler = Scheduler { lanes: Mutex::new(lanes), work: Condvar::new(), finished: Condvar::new() };
            scheduler.lock().start().expect("a start")
        };

        // The cap fits two reads and no more.
        let capped = group(Merge { bytes: 8192, wait_us: MERGE_WAIT_US }, None);
        assert_eq!(capped.behind.len(), 1, "one neighbour, then the cap");
        assert_eq!(capped.span, 8192);
        // The gap is not reached, whatever the cap.
        let gapped = group(Merge { bytes: 1 << 20, wait_us: MERGE_WAIT_US }, None);
        assert_eq!(gapped.behind.len(), 2, "the contiguous two, and not the one past the gap");
        assert_eq!(gapped.span, 12288);
        // A head that has waited past the cap reads alone, with the queue
        // behind it untouched for the next start.
        let late = std::time::Instant::now() - std::time::Duration::from_micros(MERGE_WAIT_US + 1_000);
        let waited = group(Merge { bytes: 1 << 20, wait_us: MERGE_WAIT_US }, Some(late));
        assert!(waited.behind.is_empty(), "no neighbour for a head past the wait cap");
        assert_eq!(waited.span, 4096, "its own source alone");

        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn submit_keeps_command_capacity_and_global_read_order_across_batches() {
        let mut lanes = test_lanes(32 << 20);
        lanes.lanes.insert(1, Lane::new(0, 8));
        lanes.lanes.insert(2, Lane::new(0, 8));
        let mut capacity = None;
        let mut address = None;
        for (batch, id) in [1, 2, 1].into_iter().enumerate() {
            let lane = lanes.lanes.get_mut(&id).unwrap();
            for item in 0..4 {
                let mut request = test_req(16, 0);
                request.tag = (batch * 4 + item) as u64;
                lane.unsubmitted.push(Command::Read(QueuedRequest::new(request), None));
            }
            if id == 1 {
                let held = *capacity.get_or_insert(lane.unsubmitted.capacity());
                let at = *address.get_or_insert(lane.unsubmitted.as_ptr());
                assert_eq!(lane.unsubmitted.capacity(), held);
                assert_eq!(lane.unsubmitted.as_ptr(), at);
            }
            lanes.submit(id);
            let lane = &lanes.lanes[&id];
            assert!(lane.unsubmitted.is_empty());
            if id == 1 {
                assert_eq!(lane.unsubmitted.capacity(), capacity.unwrap());
                assert_eq!(lane.unsubmitted.as_ptr(), address.unwrap());
            }
        }
        assert_eq!(lanes.next_seq, 12);
        let mut reads: Vec<_> = lanes.lanes.values().flat_map(|lane| {
            lane.reads.iter().map(|w| (w.seq, w.request.tag))
        }).collect();
        reads.sort_unstable();
        assert_eq!(reads, (0..12).map(|n| (n, n)).collect::<Vec<_>>());
        lanes.submit(1);
        assert_eq!(lanes.next_seq, 12);
        assert_eq!(lanes.lanes[&1].unsubmitted.capacity(), capacity.unwrap());
    }

    fn status_array_for_test(count: u32) -> Array {
        let mut raw = std::ptr::null_mut();
        assert_eq!(create_status_array(std::ptr::null(), count, std::ptr::null(), std::ptr::null(), &mut raw), S_OK);
        raw.cast()
    }

    fn test_status(array: Array, index: u32) -> Command {
        add_ref_instance(array);
        unsafe { &*array }.state.entries[index as usize].store(E_PENDING, Ordering::Release);
        Command::Status(Status { array, index, submitted: Stamp::now() })
    }

    #[test]
    fn repeated_submit_preserves_status_boundaries_and_releases_status_ownership() {
        let array = status_array_for_test(2);
        let mut lanes = test_lanes(32 << 20);
        lanes.lanes.insert(1, Lane::new(0, 8));
        for _ in 0..3 {
            let lane = lanes.lanes.get_mut(&1).unwrap();
            lane.unsubmitted.push(Command::Read(QueuedRequest::new(test_req(16, 0)), None));
            lane.unsubmitted.push(test_status(array, 0));
            lane.unsubmitted.push(Command::Read(QueuedRequest::new(test_req(16, 0)), None));
            lane.unsubmitted.push(test_status(array, 1));
            lanes.submit(1);
            assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 3);
            let first = started(&mut lanes).unwrap();
            let second = started(&mut lanes).unwrap();
            lanes.finish(&second, Err(E_INVALIDARG), Split::default());
            assert_eq!(status_result(array, 0), E_PENDING);
            assert_eq!(status_result(array, 1), E_PENDING);
            lanes.finish(&first, Ok(Served::Plain), Split::default());
            assert_eq!(status_result(array, 0), S_OK);
            assert_eq!(status_result(array, 1), E_INVALIDARG);
            assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 1);
            assert!(lanes.lanes[&1].statuses.is_empty());
            assert!(lanes.lanes[&1].running.is_empty());
        }
        release(array);
    }

    #[test]
    fn closing_unsubmitted_status_releases_ownership_without_completing_it() {
        let queue = queue_for_test();
        let array = status_array_for_test(1);
        enqueue_status(queue, array, 0);
        assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 2);
        close(queue);
        assert_eq!(status_result(array, 0), E_PENDING);
        assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 1);
        release(queue);
        release(array);
    }

    fn panicking_execute(
        _request: &Request,
        _into: Option<&Destination>,
        _source: Option<Prefetched<'_>>,
    ) -> Result<Served, HRESULT> {
        panic!("injected execute panic");
    }

    fn succeeding_execute(
        _request: &Request,
        _into: Option<&Destination>,
        _source: Option<Prefetched<'_>>,
    ) -> Result<Served, HRESULT> {
        Ok(Served::Plain)
    }

    fn panicking_landed(_into: Destination, _ok: bool) {
        panic!("injected landed panic");
    }

    fn quiet_landed(_into: Destination, _ok: bool) {}

    /// A scheduler of one lane, its one plain read started (16 staging
    /// bytes held, the job in `running`), for `run_job`.
    fn scheduler_with_started_read(into: Option<Destination>) -> (Scheduler, Job, Array) {
        let array = status_array_for_test(1);
        let mut lanes = test_lanes(32 << 20);
        lanes.lanes.insert(1, Lane::new(0, 8));
        lanes.lanes.get_mut(&1).unwrap().unsubmitted.push(Command::Read(QueuedRequest::new(test_req(16, 0)), into));
        lanes.lanes.get_mut(&1).unwrap().unsubmitted.push(test_status(array, 0));
        lanes.submit(1);
        let scheduler = Scheduler {
            lanes: Mutex::new(lanes),
            work: Condvar::new(),
            finished: Condvar::new(),
        };
        let mut lanes = scheduler.lock();
        let job = started(&mut lanes).expect("the submitted read");
        assert_eq!(lanes.staged, 16);
        assert_eq!(lanes.lanes[&1].running.len(), 1);
        drop(lanes);
        (scheduler, job, array)
    }

    /// What `run_job` must leave behind on every path: no staging held,
    /// nothing running (the set `close_lane` waits on), the status
    /// written.
    fn assert_lane_freed(scheduler: &Scheduler, array: Array, hr: HRESULT) {
        let lanes = scheduler.lock();
        assert_eq!(lanes.staged, 0, "the job's staging is released exactly once");
        assert!(lanes.lanes[&1].running.is_empty(), "close_lane would not wait");
        assert!(lanes.lanes[&1].statuses.is_empty(), "the status entry was written");
        assert_eq!(status_result(array, 0), hr);
    }

    #[test]
    fn a_panicking_execute_fails_the_request_and_frees_its_lane() {
        let (scheduler, job, array) = scheduler_with_started_read(None);
        drop(run_job(&scheduler, alone(job), panicking_execute, quiet_landed));
        assert_lane_freed(&scheduler, array, WORKER_PANICKED);
        release(array);
    }

    #[test]
    fn a_panicking_landing_fails_the_request_and_frees_its_lane() {
        let (scheduler, job, array) = scheduler_with_started_read(Some(Destination::Title));
        drop(run_job(&scheduler, alone(job), succeeding_execute, panicking_landed));
        assert_lane_freed(&scheduler, array, WORKER_PANICKED);
        release(array);
    }

    #[test]
    fn a_job_that_runs_and_lands_reports_success() {
        let (scheduler, job, array) = scheduler_with_started_read(Some(Destination::Title));
        drop(run_job(&scheduler, alone(job), succeeding_execute, quiet_landed));
        assert_lane_freed(&scheduler, array, S_OK);
        release(array);
    }

    include!("dstorage/submit_bench.rs");

    fn push_read(lanes: &mut Lanes, id: u64, source_size: u32) {
        lanes
            .lanes
            .get_mut(&id)
            .unwrap()
            .unsubmitted
            .push(Command::Read(QueuedRequest::new(test_req(source_size, 0)), None));
        lanes.submit(id);
    }

    #[test]
    fn queue_priority_preserves_all_four_console_classes() {
        let classes = [-1, 0, 1, 2].map(|priority| Lane::new(priority, 8).class);
        assert_eq!(classes, [0, 1, 2, 3]);
        assert_eq!(Lane::new(i8::MIN, 8).class, 0);
        assert_eq!(Lane::new(i8::MAX, 8).class, 3);
    }

    #[test]
    fn each_class_costs_ten_times_the_next() {
        // The console's weights (1000, 100, 10, 1): a class is ten times as
        // expensive to serve as the next, so a weight that drifts from that
        // ratio changes who wins the round robin.
        assert_eq!(COST.len(), PRIORITY_CLASSES);
        for pair in COST.windows(2) {
            assert_eq!(pair[0], pair[1] * 10, "a class must cost ten times the next");
        }
        assert_eq!(COST[PRIORITY_CLASSES - 1], 1, "real-time is the unit");
    }

    #[test]
    fn realtime_lane_has_its_own_virtual_clock_after_high_starts() {
        let mut lanes = test_lanes(32 << 20);
        lanes.lanes.insert(1, Lane::new(1, 8));
        lanes.lanes.insert(2, Lane::new(1, 8));
        lanes.lanes.insert(3, Lane::new(2, 8));
        push_read(&mut lanes, 1, 1 << 20);
        push_read(&mut lanes, 2, 1 << 20);
        push_read(&mut lanes, 3, 1 << 20);

        // The first high-priority request ties at virtual time zero and starts
        // before real-time. Once high advances its class clock, real-time must
        // win before another high lane; the old three-class clamp merged them.
        let high = started(&mut lanes).expect("high-priority request starts");
        assert_eq!(high.lane, 1);
        lanes.finish(&high, Ok(Served::Plain), Split::default());

        let realtime = started(&mut lanes).expect("real-time request starts next");
        assert_eq!(realtime.lane, 3);
        lanes.finish(&realtime, Ok(Served::Plain), Split::default());
    }

    #[test]
    fn start_bypasses_head_of_line_blocking_across_lanes_and_allows_first_large_request() {
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 8));
        lanes.lanes.insert(2, Lane::new(0, 8));

        // First large request (> staging) is still allowed when staged == 0.
        push_read(&mut lanes, 1, 20 << 20);
        let mut large = started(&mut lanes).expect("first large request allowed");
        assert_eq!(large.lane, 1);
        assert_eq!(lanes.staged, 20 << 20);
        lanes.release_staging(&mut large);
        assert_eq!(lanes.staged, 0);
        assert_eq!(large.staging, 0);
        lanes.finish(&large, Ok(Served::Plain), Split::default());
        assert_eq!(lanes.staged, 0);

        // Hold 10 MiB in flight; high-priority lane 1 wants 12 MiB (doesn't fit),
        // normal-priority lane 2 wants 4 MiB (fits) -> lane 2 starts instead of HoL blocking.
        push_read(&mut lanes, 2, 10 << 20);
        let hold = started(&mut lanes).expect("10 MiB request fits");
        assert_eq!(lanes.staged, 10 << 20);

        push_read(&mut lanes, 1, 12 << 20);
        push_read(&mut lanes, 2, 4 << 20);

        let small = started(&mut lanes).expect("smaller lane 2 request bypasses HoL");
        assert_eq!(small.lane, 2);
        assert_eq!(lanes.staged, 14 << 20);
        assert!(!lanes.starved);

        // Now only lane 1's 12 MiB remains and doesn't fit -> starved.
        assert!(started(&mut lanes).is_none());
        assert!(lanes.starved);

        lanes.finish(&hold, Ok(Served::Plain), Split::default());
        lanes.finish(&small, Ok(Served::Plain), Split::default());
        assert_eq!(lanes.staged, 0);
        let now_fits = started(&mut lanes).expect("lane 1 fits once staging freed");
        assert_eq!(now_fits.lane, 1);
        lanes.finish(&now_fits, Ok(Served::Plain), Split::default());
    }

    #[test]
    fn start_prevents_hol_starvation_under_sustained_small_requests() {
        // 1. Sustained stream of small requests while a holding job keeps staging > 0.
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 32));
        lanes.lanes.insert(2, Lane::new(0, 64));

        push_read(&mut lanes, 2, 10 << 20);
        let hold = started(&mut lanes).expect("10 MiB hold starts");
        assert_eq!(lanes.staged, 10 << 20);

        push_read(&mut lanes, 1, 12 << 20);
        for _ in 0..8 {
            push_read(&mut lanes, 2, 2 << 20);
        }

        let mut bypasses = 0usize;
        for _ in 0..(MAX_HOL_BYPASS + 4) {
            if let Some(job) = started(&mut lanes) {
                assert_eq!(job.lane, 2, "only small fitting requests may bypass hold");
                bypasses += 1;
                lanes.finish(&job, Ok(Served::Plain), Split::default());
                push_read(&mut lanes, 2, 2 << 20);
            } else {
                assert!(lanes.starved);
                break;
            }
        }
        assert_eq!(bypasses, MAX_HOL_BYPASS);

        lanes.finish(&hold, Ok(Served::Plain), Split::default());
        assert_eq!(lanes.staged, 0);
        let large = started(&mut lanes).expect("blocked large winner starts immediately after drain");
        assert_eq!(large.lane, 1);
        assert_eq!(large.staging, 12 << 20);
        lanes.finish(&large, Ok(Served::Plain), Split::default());

        // 2. Partial drain where hold finishes while a 6 MiB bypass stays in flight:
        //    subsequent 6 MiB requests cannot keep staged >= 6 MiB forever.
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 32));
        lanes.lanes.insert(2, Lane::new(0, 64));

        push_read(&mut lanes, 2, 8 << 20);
        let hold = started(&mut lanes).expect("8 MiB hold starts");
        push_read(&mut lanes, 1, 12 << 20);
        push_read(&mut lanes, 2, 6 << 20);
        push_read(&mut lanes, 2, 6 << 20);

        let mut in_flight = started(&mut lanes).expect("first 6 MiB bypasses hold");
        assert_eq!(in_flight.lane, 2);
        lanes.finish(&hold, Ok(Served::Plain), Split::default());
        assert_eq!(lanes.staged, 6 << 20);

        let mut total_bypasses = 1usize;
        for _ in 0..MAX_HOL_BYPASS {
            push_read(&mut lanes, 2, 6 << 20);
            if let Some(next) = started(&mut lanes) {
                assert_eq!(next.lane, 2);
                total_bypasses += 1;
                lanes.finish(&in_flight, Ok(Served::Plain), Split::default());
                in_flight = next;
            } else {
                assert!(lanes.starved);
                break;
            }
        }
        assert_eq!(total_bypasses, MAX_HOL_BYPASS);
        assert!(started(&mut lanes).is_none());
        assert!(lanes.starved);

        lanes.finish(&in_flight, Ok(Served::Plain), Split::default());
        assert_eq!(lanes.staged, 0);
        let large = started(&mut lanes).expect("12 MiB winner starts once remaining bypass drains");
        assert_eq!(large.lane, 1);
        lanes.finish(&large, Ok(Served::Plain), Split::default());

        // 3. Oversized winner (> staging) still starts at staged == 0 even with small stream.
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 32));
        lanes.lanes.insert(2, Lane::new(0, 64));

        push_read(&mut lanes, 2, 10 << 20);
        let hold = started(&mut lanes).expect("10 MiB hold starts");
        push_read(&mut lanes, 1, 20 << 20);
        for _ in 0..8 {
            push_read(&mut lanes, 2, 2 << 20);
        }

        for _ in 0..MAX_HOL_BYPASS {
            let job = started(&mut lanes).expect("bypass within budget");
            assert_eq!(job.lane, 2);
            lanes.finish(&job, Ok(Served::Plain), Split::default());
            push_read(&mut lanes, 2, 2 << 20);
        }
        assert!(started(&mut lanes).is_none());
        assert!(lanes.starved);

        lanes.finish(&hold, Ok(Served::Plain), Split::default());
        assert_eq!(lanes.staged, 0);
        let oversized = started(&mut lanes).expect("oversized request starts when staged == 0");
        assert_eq!(oversized.lane, 1);
        assert_eq!(lanes.staged, 20 << 20);
        lanes.finish(&oversized, Ok(Served::Plain), Split::default());

        let resumed = started(&mut lanes).expect("small stream resumes once oversized finishes");
        assert_eq!(resumed.lane, 2);
        lanes.finish(&resumed, Ok(Served::Plain), Split::default());
    }

    fn mip_handle_with_buffer(len: u64) -> (u64, *mut u8) {
        let handle = larp_gpu::mips::hand_out(&larp_gpu::mips::Range {
            kind: larp_gpu::mips::Kind::Whole,
            texinfo: 0x1000,
            class: 0,
            desc: [0; 14],
            first: 0,
            size: len,
            cpu_read: true,
            shifted: false,
            content: None,
        });
        let ptr = larp_gpu::mips::read_into(handle, 0, len);
        larp_gpu::mips::issued(handle);
        assert!(larp_gpu::mips::reads_pending(handle));
        assert!(matches!(
            larp_gpu::mips::destination(ptr as usize, len as usize),
            Destination::Buffer(_)
        ));
        (handle, ptr)
    }

    #[test]
    fn close_lane_releases_unsubmitted_mip_destinations() {
        let q = queue_for_test();
        let (handle, ptr) = mip_handle_with_buffer(64);
        let req = Request {
            options: MEMORY_SOURCE,
            destination: ptr.cast(),
            _page_offset: 0,
            destination_size: 64,
            source: std::ptr::null(),
            offset: 0,
            source_size: 64,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);
        close(q);

        assert!(
            !larp_gpu::mips::reads_pending(handle),
            "closing a queue with an unsubmitted mip read must land it failed"
        );
        assert!(
            matches!(larp_gpu::mips::destination(ptr as usize, 64), Destination::Title),
            "transient mip buffer must be removed after unsubmitted read is dropped"
        );
        larp_gpu::mips::release(handle);
        release(q);
    }

    #[test]
    fn close_lane_releases_submitted_unstarted_mip_destinations() {
        let q = queue_for_test();
        let (handle, ptr) = mip_handle_with_buffer(64);
        let scheduler = scheduler().unwrap();

        // Reserve 1 byte of staging while submitting a read whose staging size
        // equals `lanes.staging`, so workers cannot start it before `close(q)`
        // drains `lane.reads` (without blocking other tests' 0-staging reads).
        let source_size = {
            let mut lanes = scheduler.lock();
            lanes.staged += 1;
            u32::try_from(lanes.staging.max(1)).unwrap_or(u32::MAX)
        };

        let req = Request {
            options: 0,
            destination: ptr.cast(),
            _page_offset: 0,
            destination_size: 64,
            source: std::ptr::null(),
            offset: 0,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);
        {
            let mut lanes = scheduler.lock();
            // SAFETY: test holds `q` until `release(q)`.
            let q_id = unsafe { (*q).state.id };
            lanes.submit(q_id);
            assert_eq!(lanes.lanes[&q_id].reads.len(), 1);
        }

        close(q);
        {
            let mut lanes = scheduler.lock();
            lanes.staged -= 1;
            scheduler.work.notify_all();
        }

        assert!(
            !larp_gpu::mips::reads_pending(handle),
            "closing a queue with a submitted unstarted mip read must land it failed"
        );
        assert!(
            matches!(larp_gpu::mips::destination(ptr as usize, 64), Destination::Title),
            "transient mip buffer must be removed after queued read is dropped"
        );
        larp_gpu::mips::release(handle);
        release(q);
    }

    #[test]
    fn enqueue_on_closed_queue_releases_mip_destination() {
        let q = queue_for_test();
        close(q);

        let (handle, ptr) = mip_handle_with_buffer(64);
        let req = Request {
            options: MEMORY_SOURCE,
            destination: ptr.cast(),
            _page_offset: 0,
            destination_size: 64,
            source: std::ptr::null(),
            offset: 0,
            source_size: 64,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);

        assert!(
            !larp_gpu::mips::reads_pending(handle),
            "enqueueing onto an already-closed queue must land the mip destination failed"
        );
        assert!(
            matches!(larp_gpu::mips::destination(ptr as usize, 64), Destination::Title),
            "transient mip buffer must be removed when enqueue drops a read on a closed queue"
        );
        larp_gpu::mips::release(handle);
        release(q);
    }

    fn file_for_test(path: &std::path::Path) -> *mut c_void {
        let state = File::new(std::fs::File::open(path).unwrap(), Handles::One, None);
        Instance::create(Object::new("dstorage file", &FILE_VTABLE), state)
    }

    /// A file read whose range runs past the file's end fails with
    /// `END_OF_FILE` before the request's size is allocated.
    #[test]
    fn a_past_eof_file_read_fails_without_allocating_source_size() {
        let path = std::env::temp_dir().join(format!("larp-dstorage-eof-{}.bin", std::process::id()));
        std::fs::write(&path, b"hello").unwrap();
        let file = file_for_test(&path);
        let request = Request {
            options: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: u32::MAX,
            source: file.cast_const(),
            offset: 2,
            source_size: u32::MAX,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        assert_eq!(read_file_bytes(&request, None), Err(END_OF_FILE));
        assert_eq!(read_source(&request, None).unwrap_err(), END_OF_FILE);
        // A range that fits is still read, and its bytes still come back —
        // from a merge's span where one covers it, and from the file otherwise.
        let in_range = Request { offset: 1, source_size: 4, ..request };
        assert_eq!(read_file_bytes(&in_range, None).unwrap().as_ref(), b"ello");
        let span = [b'x', b'e', b'l', b'l', b'o'];
        let merged = Prefetched { base: 0, bytes: &span };
        assert_eq!(read_file_bytes(&in_range, Some(merged)).unwrap().as_ref(), b"ello");
        // A span that holds part of the range is no span for it: the file is
        // read, and a range past its end still fails.
        let short = Prefetched { base: 0, bytes: &span[..3] };
        assert_eq!(read_file_bytes(&in_range, Some(short)).unwrap().as_ref(), b"ello");
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    /// The file's length is asked of the host at the first read and kept: the
    /// reads after it pay nothing for it (upstream 3771517c). The range check
    /// — and the `END_OF_FILE` a read past it gets — is unchanged; what
    /// changes is that the length it compares against is asked once.
    #[test]
    fn a_files_length_is_asked_at_the_first_read_and_kept() {
        let (path, bytes) = reading_file_of("length-once", 5);
        let file = file_for_test(&path);
        let asked = length_asks();
        let request = read_request(file.cast_const(), 0, 2);
        for offset in [0, 1, 2] {
            let request = Request { offset, ..request };
            let want = &bytes[offset as usize..][..2];
            assert_eq!(read_file_bytes(&request, None).unwrap().as_ref(), want);
        }
        // A read past the end still fails, and that check still uses the
        // length: it is asked, once, and the same answer says so.
        let past = Request { offset: 3, source_size: 4, ..request };
        assert_eq!(read_file_bytes(&past, None), Err(END_OF_FILE));
        assert_eq!(
            length_asks() - asked,
            1,
            "four reads of one file asked its length {} times; it is asked once, at the first read, and kept",
            length_asks() - asked
        );
        // And what it asked is what the reads used: the length the range check
        // compared against, kept for every read after the first.
        // SAFETY: the file object made above, still alive.
        assert_eq!(unsafe { &*file.cast_const().cast::<Instance<File>>() }.state.len.get(), Some(&5));
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    fn open_file_for_test(path: &std::path::Path) -> *mut Instance<File> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut raw = std::ptr::null_mut();
        assert_eq!(open_file(std::ptr::null(), wide.as_ptr(), std::ptr::null(), &mut raw), S_OK);
        raw.cast()
    }

    #[test]
    fn file_read_completes_after_title_releases_file_handle() {
        let path = std::env::temp_dir().join(format!("larp-dstorage-file-addref-{}", std::process::id()));
        let expected: Vec<u8> = (0..64u8).map(|b| b.wrapping_mul(3).wrapping_add(7)).collect();
        std::fs::write(&path, &expected).unwrap();

        let file = open_file_for_test(&path);
        // SAFETY: newly created file with refcount 1.
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);

        let q = queue_for_test();
        let array = status_array_for_test(1);
        let mut out = [0u8; 32];
        let req = Request {
            options: 0,
            destination: out.as_mut_ptr().cast(),
            _page_offset: 0,
            destination_size: out.len() as u32,
            source: file.cast(),
            offset: 16,
            source_size: out.len() as u32,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);
        // SAFETY: queue now holds a second reference on `file`.
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 2);

        // Title drops its own reference immediately after enqueueing, before Submit.
        assert_eq!(release::<File>(file), 1);

        enqueue_status(q, array, 0);
        submit(q);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !is_complete(array, 0) {
            assert!(std::time::Instant::now() < deadline, "file read did not complete in time");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        assert_eq!(status_result(array, 0), S_OK);
        assert_eq!(&out[..], &expected[16..48]);
        // `open_file` opens without `FILE_SHARE_DELETE`; immediate removal proves
        // the worker released the last `IDStorageFile` reference and closed its
        // OS handles before publishing status completion.
        std::fs::remove_file(&path).unwrap();

        release(array);
        release(q);
    }

    #[test]
    fn closing_queue_and_closed_enqueue_release_file_reference() {
        let path = std::env::temp_dir().join(format!("larp-dstorage-file-close-{}", std::process::id()));
        std::fs::write(&path, [0x5Au8; 64]).unwrap();
        let file = open_file_for_test(&path);

        let make_req = |options: u64, source_size: u32| Request {
            options,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: source_size,
            source: file.cast(),
            offset: 0,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };

        // 1. Unsubmitted file read dropped by `close(q)` releases its reference.
        let q1 = queue_for_test();
        enqueue_request(q1, &make_req(0, 16));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 2);
        close(q1);
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);
        release(q1);

        // 2. Submitted-but-unstarted file read dropped by `close(q)` releases its reference.
        let q2 = queue_for_test();
        let scheduler = scheduler().unwrap();
        let source_size = {
            let mut lanes = scheduler.lock();
            lanes.staged += 1;
            u32::try_from(lanes.staging.max(1)).unwrap_or(u32::MAX)
        };
        enqueue_request(q2, &make_req(0, source_size));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 2);
        {
            let mut lanes = scheduler.lock();
            // SAFETY: test holds `q2` until `release(q2)`.
            let q_id = unsafe { (*q2).state.id };
            lanes.submit(q_id);
            assert_eq!(lanes.lanes[&q_id].reads.len(), 1);
        }
        close(q2);
        {
            let mut lanes = scheduler.lock();
            lanes.staged -= 1;
            scheduler.work.notify_all();
        }
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);
        release(q2);

        // 3. Enqueueing onto an already-closed queue releases its reference immediately.
        let q3 = queue_for_test();
        close(q3);
        enqueue_request(q3, &make_req(0, 16));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);

        // 4. Memory-source and unsupported-option requests do not touch `file`'s refcount.
        let q4 = queue_for_test();
        enqueue_request(q4, &make_req(MEMORY_SOURCE, 16));
        enqueue_request(q4, &make_req(PAGE_DESTINATION, 16));
        enqueue_request(q4, &make_req(1 << 23, 16));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);
        close(q4);
        release(q3);
        release(q4);

        assert_eq!(release::<File>(file), 0);
        std::fs::remove_file(&path).unwrap();
    }
}

#[cfg(test)]
mod start_line_tests {
    use std::sync::{Arc, PoisonError};

    use tracing::span::{Attributes, Id, Record};

    use super::*;

    /// The lines a tick logged, as it logged them: `store_report` prints
    /// through `tracing::info!`, and `with_default` is this thread's, so a
    /// capture reads this tick's lines and no other thread's.
    #[derive(Clone)]
    struct Lines(Arc<Mutex<Vec<String>>>, tracing::Level);

    impl tracing::Subscriber for Lines {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= self.1
        }

        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }

        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            struct Text(String);
            impl tracing::field::Visit for Text {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if field.name() == "message" {
                        // `Debug` of the message's `Arguments` quotes it.
                        self.0 = format!("{value:?}").trim_matches('"').to_owned();
                    }
                }
            }
            let mut text = Text(String::new());
            event.record(&mut text);
            self.0.lock().unwrap_or_else(PoisonError::into_inner).push(text.0);
        }

        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    /// The lines `f` logs on this thread.
    fn captured(f: impl FnOnce()) -> Vec<String> {
        let lines = Lines(Arc::default(), tracing::Level::INFO);
        tracing::subscriber::with_default(lines.clone(), f);
        let lines = lines.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        lines
    }

    /// The module's globals, clean for one test and clean again after it —
    /// panics included. The switch's slate is the stats module's (the tick
    /// reads it, so a test forces it there and nowhere else), taken with this
    /// one's guard for the tick's own state: one test at a time on them.
    struct Slate {
        #[allow(dead_code)]
        switch: stats::Clean,
        #[allow(dead_code)]
        one: MutexGuard<'static, ()>,
    }

    impl Slate {
        fn take() -> Slate {
            let switch = stats::Clean::take();
            // Off: the tick prints the start line and nothing to tell it
            // from — no store line and no phases line (both the switch's).
            stats::set_on_for_test(Some(false));
            static SERIAL: Mutex<()> = Mutex::new(());
            let one = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
            Slate::reset();
            Slate { switch, one }
        }

        /// The pool's staging description as it was made, the tick's printed
        /// generation back to its first call, and the test's staging override
        /// gone: the next test starts where a run does.
        fn reset() {
            START_PRINTED.store(u64::MAX, Ordering::Relaxed);
            STAGING_GENERATION.store(0, Ordering::Relaxed);
            set_staging_for_test(None);
            if let Some(pool) = scheduler() {
                let mut lanes = pool.lock();
                lanes.staging = staging_override().unwrap_or(STAGING);
                lanes.staging_from = if staging_override().is_some() {
                    StagingFrom::Environment
                } else {
                    StagingFrom::Default
                };
            }
        }
    }

    impl Drop for Slate {
        fn drop(&mut self) {
            Slate::reset();
        }
    }

    /// The state the pool would print, read from it: the staging in force and
    /// its source, the workers and the arm they were started at.
    fn pool_description() -> (u64, StagingFrom) {
        let pool = scheduler().expect("the pool the tick reads");
        let lanes = pool.lock();
        (lanes.staging, lanes.staging_from)
    }

    /// The first tick's line is the pool's own description, printed by
    /// `store_report`: the wiring from the per-second tick to
    /// `stats::start_line_for`, and from the pool's `Lanes` into it. Delete
    /// that call and the tick logs nothing (`the_start_line_names_…` tests the
    /// formatter only, and stays green).
    #[test]
    fn the_first_tick_prints_the_pools_start_line_out_of_the_store() {
        let _slate = Slate::take();
        let (staging, from) = pool_description();
        let expected = stats::start_line(
            staging,
            from,
            stats::started_workers(),
            WORKERS_FROM_ENV.load(Ordering::Relaxed),
            applied_priority(),
            applied_seek_switch(),
            resolved_seek(),
            scheduler().expect("the pool the tick reads").lock().merge,
        );

        let lines = captured(store_report);

        assert!(
            lines.iter().any(|line| line.contains(&expected)),
            "the tick must log the pool's start line; it logged {lines:?}"
        );
        assert_eq!(
            lines.iter().filter(|line| line.starts_with("dstorage pool start")).count(),
            1,
            "one start line a tick: {lines:?}"
        );
    }

    /// `SetStagingBufferSize` sets the source the line names. Without the
    /// assignment the pool runs at the title's size while the line still says
    /// "the console's default (the title set none)" — the negative a reader
    /// uses the line to decide, asserted as a fact.
    #[test]
    fn a_titles_request_sets_the_source_the_start_line_names() {
        let _slate = Slate::take();
        // The title's arm: no environment override, so the title's request is
        // the size in force and its own the source.
        set_staging_for_test(Some(None));
        assert_eq!(set_staging_buffer_size(std::ptr::null(), 96 << 20), S_OK);
        assert_eq!(
            pool_description(),
            (96 << 20, StagingFrom::Title),
            "the pool runs at the size the title asked for, from the title's request"
        );
        let lines = captured(store_report);
        assert!(
            lines.iter().any(|line| line.contains("staging 96.0 MiB from the title's request")),
            "the start line must name the title's request: {lines:?}"
        );

        // The environment wins wherever it is set, and the change after the
        // first line is printed again, naming the source it moved to.
        set_staging_for_test(Some(Some(128 << 20)));
        assert_eq!(set_staging_buffer_size(std::ptr::null(), 32 << 20), S_OK);
        assert_eq!(
            pool_description(),
            (128 << 20, StagingFrom::Environment),
            "the switch's size wins over the title's request"
        );
        let lines = captured(store_report);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("128.0 MiB from LARP_DSTORAGE_STAGING_MB")),
            "a staging change after the start line is printed again: {lines:?}"
        );
    }
}
