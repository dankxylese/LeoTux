//! Read-only script probe (`LARP_SCRIPT_PROBE=1`): detours `script_call`,
//! ticks once per world frame on the script thread and calls three verified
//! native getters, logging what they return.
//!
//! Off by default: with the switch unset nothing is scanned and no detour is
//! placed. On, it re-scans the loaded image with the reference's
//! `find_handlers` and installs only if `PLAYER_PED_ID`, `GET_ENTITY_COORDS`
//! and `GET_VEHICLE_PED_IS_USING` resolve to the RVAs of the build's
//! `SCRIPT_HOOK_NATIVES` table; any mismatch warns and installs nothing. It
//! calls only those three getters and never writes game state (s36 L3; the
//! actuator natives and the route are L4).
//!
//! One `script_call` detour serves all three switches: this probe
//! (`LARP_SCRIPT_PROBE`), the read-only route recorder
//! (`LARP_SCRIPT_ROUTE_RECORD`, `script_route`) and the route playback
//! (`LARP_SCRIPT_ROUTE_PLAY`, `script_play`). Each resolves its own native
//! set from the same verified table; any of them alone or together place the
//! one detour.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use larp_game::hooks::{
    NATIVE_GET_ENTITY_COORDS, NATIVE_GET_VEHICLE_PED_IS_USING, NATIVE_PLAYER_PED_ID, ScriptHook,
    hooks,
};
use larp_game::script_probe::{
    Gate, Skip, call, decide, find_handlers, forward, pdata_functions, selected, unpack,
    verify_handlers,
};
use larp_game::script_route::ROUTE_NATIVES;

/// The switch that asks for the probe.
const SWITCH: &str = "LARP_SCRIPT_PROBE";
/// A tick line at most once per this many world frames.
const LOG_EVERY_FRAMES: u32 = 60;
/// A count line once the probe has ticked this many times (and at exit).
const SUMMARY_TICKS: u64 = 600;

/// Whether `LARP_SCRIPT_PROBE` is on, from a value already read: an on word
/// (`1`, `on`, `true`, `yes`); unset, empty, an off word or an unknown word
/// keeps it off (the last warns through `larp_core::switch::asked_in`).
#[cfg(test)]
pub fn probe_asked_from(value: Option<&str>) -> bool {
    larp_core::switch::asked_in(SWITCH, value.map(std::ffi::OsStr::new)) == Some(true)
}

/// Whether the probe is asked for.
fn probe_asked() -> bool {
    let value = std::env::var_os(SWITCH);
    larp_core::switch::asked_in(SWITCH, value.as_deref()) == Some(true)
}

/// The parts of the title the probe reads, fixed once the detour is placed.
struct Probe {
    base: usize,
    /// Whether `LARP_SCRIPT_PROBE` asked too: its log lines and counts only
    /// appear when it did. The detour is the same for both switches.
    asked: bool,
    frame_number: usize,
    player_ped: usize,
    tls_script_thread: usize,
    tls_script_id: usize,
    tls_vm_ready: usize,
    thread_instance: usize,
    thread_calls: usize,
    instance_id: usize,
    this_script: usize,
    /// The handlers of `PLAYER_PED_ID`, `GET_ENTITY_COORDS` and
    /// `GET_VEHICLE_PED_IS_USING`, in that order, as addresses.
    handlers: [usize; 3],
}

static PROBE: OnceLock<Probe> = OnceLock::new();
/// What `script_call` was before the detour stored the moved prologue here.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// One tick at a time: a title call from inside a native's handler must not
/// start a second tick on this thread.
static TICKING: AtomicBool = AtomicBool::new(false);
static PANICKED: AtomicBool = AtomicBool::new(false);
static CALLS: AtomicU64 = AtomicU64::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);
static SKIPPED_NULL_THREAD: AtomicU64 = AtomicU64::new(0);
static SKIPPED_NO_TLS: AtomicU64 = AtomicU64::new(0);
static SKIPPED_VM_NOT_READY: AtomicU64 = AtomicU64::new(0);
static SKIPPED_NESTED: AtomicU64 = AtomicU64::new(0);
static SKIPPED_NO_INSTANCE: AtomicU64 = AtomicU64::new(0);
static SKIPPED_NO_SCRIPT: AtomicU64 = AtomicU64::new(0);
static SKIPPED_SAME_FRAME: AtomicU64 = AtomicU64::new(0);
/// `FRAME_NUMBER` of the last frame the probe ticked (`u32::MAX`: none yet).
static LAST_TICK_FRAME: AtomicU32 = AtomicU32::new(u32::MAX);
/// Frame of the last periodic tick line (`u32::MAX`: none yet).
static LAST_LOG_FRAME: AtomicU32 = AtomicU32::new(u32::MAX);

/// The mapped sections the install reads: `(rva, virtual size)` of `.text`
/// and `.pdata`.
#[derive(Clone, Copy, Debug)]
struct Sections {
    text: Option<(usize, usize)>,
    pdata: Option<(usize, usize)>,
}

fn sections_of(info: &larp_pe::ImageInfo) -> Sections {
    let find = |name: &str| {
        info.sections
            .iter()
            .find(|s| s.name == name)
            .map(|s| (s.rva as usize, s.virtual_size as usize))
    };
    Sections { text: find(".text"), pdata: find(".pdata") }
}

/// Installs the probe when `LARP_SCRIPT_PROBE` asks for it, the route
/// recorder when `LARP_SCRIPT_ROUTE_RECORD` asks for it and the route
/// playback when `LARP_SCRIPT_ROUTE_PLAY` asks for it: all off by default,
/// so nothing is scanned and no detour is placed. One switch is enough for
/// either; one detour serves all when they ask. On, the image must pass the
/// `find_handlers` scan at the table's RVAs (the probe's three getters, the
/// recorder's seven, the playback's thirty-nine) or nothing is installed; an
/// unwritable CSV path, a bad playback path or an unparsable playback CSV
/// warns once with the reason and installs nothing for that feature.
/// Returns whether the `script_call` detour was placed.
pub fn install(blake3_hex: &str, base: usize, info: &larp_pe::ImageInfo) -> bool {
    let asked = probe_asked();
    let route = crate::script_route::asked();
    let play = crate::script_play::asked();
    let asked_any = asked || route.is_some() || play.is_some();
    let hook = hooks(blake3_hex).and_then(|h| h.script_hook);
    let Some(hook) = selected(asked_any, hook.as_ref()) else {
        if asked && hook.is_none() {
            tracing::warn!("script probe: none for this build");
        }
        if route.is_some() && hook.is_none() {
            tracing::warn!("script route: none for this build");
        }
        if play.is_some() && hook.is_none() {
            tracing::warn!("script play: none for this build");
        }
        return false;
    };
    // SAFETY: the image is mapped at `base` to the end of `.text`; no title
    // thread runs yet.
    unsafe { place(hook, base, sections_of(info), asked, route.as_deref(), play) }
}

/// Scans the mapped image, checks the getters against the table and places
/// the `script_call` detour. Warns and installs nothing on any mismatch, and
/// warns once if the route recorder's CSV path cannot be opened.
///
/// # Safety
/// `base` is the mapped image `sections` describes, and no title thread runs.
unsafe fn place(
    hook: &ScriptHook,
    base: usize,
    sections: Sections,
    asked: bool,
    route: Option<&std::path::Path>,
    play: Option<crate::script_play::Loaded>,
) -> bool {
    let who = if asked {
        "script probe"
    } else if route.is_some() {
        "script route"
    } else {
        "script play"
    };
    let (Some((text_rva, text_len)), Some((pdata_rva, pdata_len))) = (sections.text, sections.pdata)
    else {
        tracing::warn!("{who}: the image has no .text or .pdata section; nothing installed");
        return false;
    };
    let mut ids: Vec<u64> = vec![
        NATIVE_PLAYER_PED_ID,
        NATIVE_GET_ENTITY_COORDS,
        NATIVE_GET_VEHICLE_PED_IS_USING,
    ];
    let mut push = |table: &[u64]| {
        for &id in table {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    };
    if route.is_some() {
        push(&ROUTE_NATIVES);
    }
    if play.is_some() {
        push(&larp_game::script_play::PLAY_NATIVES);
    }
    let mut expected = Vec::with_capacity(ids.len());
    for id in ids {
        match hook.natives.iter().find(|n| n.id == id) {
            Some(n) => expected.push((id, n.rva)),
            None => {
                tracing::warn!(
                    "{who}: the build's native table has no {id:#x}; nothing installed"
                );
                return false;
            }
        }
    }
    let ids: Vec<u64> = expected.iter().map(|&(id, _)| id).collect();
    let text = text_rva..text_rva.saturating_add(text_len);
    // SAFETY: the image is mapped from `base` to the end of `.text`, and
    // `.pdata` lies inside the mapped image.
    let (image, pdata) = unsafe {
        (
            std::slice::from_raw_parts(base as *const u8, text.end),
            std::slice::from_raw_parts((base + pdata_rva) as *const u8, pdata_len),
        )
    };
    let functions = pdata_functions(pdata);
    let found = find_handlers(image, text.clone(), &functions, &ids);
    let handlers = match verify_handlers(&expected, &found) {
        Ok(handlers) => handlers,
        Err(bad) => {
            tracing::warn!(
                "{who}: handlers not as expected; nothing installed: {}",
                bad.join("; ")
            );
            return false;
        }
    };
    let resolved: Vec<(u64, usize)> = ids
        .iter()
        .zip(&handlers)
        .map(|(&id, &rva)| (id, base + rva))
        .collect();
    let address = |id: u64| -> usize {
        resolved
            .iter()
            .find(|&&(known, _)| known == id)
            .map(|&(_, at)| at)
            .unwrap_or(0)
    };
    let route_file = match route {
        Some(path) => match crate::script_route::open(path) {
            Some(file) => Some((path, file)),
            None => return false,
        },
        None => None,
    };
    let probe = Probe {
        base,
        asked,
        frame_number: hook.frame_number,
        player_ped: hook.player_ped,
        tls_script_thread: hook.tls_script_thread,
        tls_script_id: hook.tls_script_id,
        tls_vm_ready: hook.tls_vm_ready,
        thread_instance: hook.thread_instance,
        thread_calls: hook.thread_calls,
        instance_id: hook.instance_id,
        this_script: base + hook.this_script.rva,
        handlers: [
            address(NATIVE_PLAYER_PED_ID),
            address(NATIVE_GET_ENTITY_COORDS),
            address(NATIVE_GET_VEHICLE_PED_IS_USING),
        ],
    };
    let f = &hook.script_call;
    // SAFETY: the table is for this exact image (its hash), mapped at
    // `base`; the prologue is whole instructions with no RIP-relative
    // operand and no branch into them, and no title code runs yet.
    match unsafe {
        larp_loader::detour(
            base + f.rva,
            f.entry,
            f.rip_relative,
            script_call_hook as *const () as usize,
            &ORIGINAL,
        )
    } {
        Ok(()) => {
            if PROBE.set(probe).is_err() {
                tracing::warn!("script probe: already installed; the new detour is not used");
                return false;
            }
            if asked {
                tracing::info!(
                    site = format_args!("{:#x}", f.rva),
                    player_ped_id = format_args!("{:#x}", address(NATIVE_PLAYER_PED_ID)),
                    get_entity_coords = format_args!("{:#x}", address(NATIVE_GET_ENTITY_COORDS)),
                    get_vehicle_ped_is_using = format_args!("{:#x}", address(NATIVE_GET_VEHICLE_PED_IS_USING)),
                    "script probe: script_call hooked; the three getters resolved to the table's RVAs"
                );
            }
            if let Some((path, file)) = route_file {
                let mut addresses = [0usize; 7];
                for (slot, id) in addresses.iter_mut().zip(ROUTE_NATIVES) {
                    *slot = address(id);
                }
                crate::script_route::start(path, file, crate::script_route::Handlers(addresses));
            }
            if let Some(loaded) = play {
                crate::script_play::start(
                    loaded,
                    crate::script_play::Handlers::new(resolved.clone()),
                    base,
                );
            }
            true
        }
        Err(e) => {
            tracing::warn!("{who}: script_call at title+{:#x} not placed: {e}", f.rva);
            false
        }
    }
}

/// Restores the title's TLS current script thread and script id, as the
/// reference's `ScriptContext` does, when the tick returns or unwinds.
struct ScriptContext {
    current: *mut usize,
    was: usize,
    id: *mut u32,
    id_was: u32,
}

impl Drop for ScriptContext {
    fn drop(&mut self) {
        // SAFETY: pointers into this call's live title TLS block.
        unsafe {
            self.id.write_volatile(self.id_was);
            self.current.write_volatile(self.was);
        }
    }
}

/// Clears `TICKING` when the tick returns or unwinds.
struct Ticking;

impl Drop for Ticking {
    fn drop(&mut self) {
        TICKING.store(false, Ordering::Release);
    }
}

/// In place of `script_call`'s displaced prologue: counts the call, ticks
/// the probe when the gate passes, then runs the function as it was with
/// every argument the title passed: six in all — `rcx`, `rdx`, `r8d`, `r9`,
/// `[rsp+28h]` (the output copy's destination) and `[rsp+30h]` (its 32-bit
/// capacity, read as `mov 0x98(%rsp), %edx` at `title+0x3de_2071`).
unsafe extern "system" fn script_call_hook(
    thread: usize,
    a: usize,
    b: u32,
    c: usize,
    d: usize,
    e: u32,
) -> usize {
    CALLS.fetch_add(1, Ordering::Relaxed);
    if let Some(probe) = PROBE.get() {
        // A panic must not cross into the title's frames: the tick is
        // read-only and the title's call still runs.
        // SAFETY: called from the title's `script_call` on the script thread.
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            tick(probe, thread)
        }));
        if run.is_err() && !PANICKED.swap(true, Ordering::Relaxed) {
            tracing::error!("script probe: the tick panicked; later ticks still run");
        }
    }
    let original = ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return 0;
    }
    // SAFETY: the address the detour stored, of the function's moved start;
    // the title's calling convention and every argument it passed.
    unsafe { forward(original, thread, a, b, c, d, e) }
}

/// One detour entry: the gate, then the three getters and the log lines.
///
/// # Safety
/// Called on the script thread from the live title's `script_call`; the
/// mapped image and its globals are populated as the title keeps them.
unsafe fn tick(probe: &Probe, thread: usize) {
    // SAFETY: the title's globals, this thread's TLS block and the script
    // thread's fields are readable once non-null, as the reference reads
    // them; the mapped image is live.
    unsafe {
        let frame = ((probe.base + probe.frame_number) as *const u32).read_volatile();
        let player_ped = ((probe.base + probe.player_ped) as *const usize).read_volatile();
        let Some(block) = larp_loader::title_tls_block() else {
            skipped(Skip::NoTlsBlock);
            return;
        };
        let was = ((block + probe.tls_script_thread) as *const usize).read_volatile();
        let vm_ready = ((block + probe.tls_vm_ready) as *const u8).read_volatile() != 0;
        let thread_calls = if thread == 0 {
            0
        } else {
            ((thread + probe.thread_calls) as *const u32).read_volatile()
        };
        let tls_thread_calls = if was == 0 {
            0
        } else {
            ((was + probe.thread_calls) as *const u32).read_volatile()
        };
        let instance = if thread == 0 {
            0
        } else {
            ((thread + probe.thread_instance) as *const usize).read_volatile()
        };
        let instance_id = if instance == 0 {
            0
        } else {
            ((instance + probe.instance_id) as *const u32).read_volatile()
        };
        let last_frame = LAST_TICK_FRAME.load(Ordering::Relaxed);
        let gate = Gate {
            thread,
            tls_block: true,
            vm_ready,
            instance,
            thread_calls,
            tls_thread: was,
            tls_thread_calls,
            script_id: instance_id,
            frame,
            last_frame,
        };
        if let Err(skip) = decide(&gate) {
            skipped(skip);
            return;
        }
        if TICKING.swap(true, Ordering::Acquire) {
            skipped(Skip::Nested);
            return;
        }
        let _ticking = Ticking;
        // The reference's script_call-site ScriptContext: the current script
        // thread and id live in TLS, and THIS_SCRIPT and the natives read
        // them; set them for the tick, restore them on return.
        let current = (block + probe.tls_script_thread) as *mut usize;
        let id = (block + probe.tls_script_id) as *mut u32;
        let id_was = id.read_volatile();
        let _context = ScriptContext { current, was, id, id_was };
        current.write_volatile(thread);
        id.write_volatile(instance_id);
        let this_script: extern "win64" fn(*mut u32) = std::mem::transmute(probe.this_script);
        let mut script_id = 0u32;
        this_script(&mut script_id);
        if script_id == 0 {
            skipped(Skip::NoScript);
            return;
        }
        if LAST_TICK_FRAME
            .compare_exchange(last_frame, frame, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            skipped(Skip::SameFrame);
            return;
        }
        let ticks = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
        let ped = {
            // SAFETY: the verified PLAYER_PED_ID handler; no arguments, two
            // result cells (the reference's `Ped`).
            let cells = call(probe.handlers[0], &[], 2);
            [cells.0[0], cells.0[1]]
        };
        let world = if ped == [0, 0] {
            None
        } else {
            // SAFETY: the verified GET_ENTITY_COORDS(ped, true) and
            // GET_VEHICLE_PED_IS_USING(ped, 0) handlers, in the reference's
            // route order and argument layout.
            let at = call(probe.handlers[1], &[ped[0], ped[1], 1], 2);
            let coords = unpack([at.0[0], at.0[1]]);
            let vehicle = call(probe.handlers[2], &[ped[0], ped[1], 0], 2);
            Some((coords, [vehicle.0[0], vehicle.0[1]]))
        };
        if crate::script_route::recording() {
            // SAFETY: the route recorder's handlers were verified at install
            // and this is the script thread; its getters write nothing.
            crate::script_route::sample(frame, script_id, ped, world);
        }
        if crate::script_play::active() {
            // SAFETY: the playback's handlers were verified at install and
            // this is the script thread; the writes are the playback.
            crate::script_play::tick(thread, frame, ped, world);
        }
        if probe.asked {
            if ticks == 1 {
                tracing::info!(
                    frame,
                    player_ped = format_args!("{:#x}", player_ped),
                    thread_calls,
                    instance_id,
                    script_id,
                    tls_block = format_args!("{:#x}", block),
                    "script probe: first tick"
                );
                LAST_LOG_FRAME.store(frame, Ordering::Relaxed);
            } else {
                let last = LAST_LOG_FRAME.load(Ordering::Relaxed);
                if frame.wrapping_sub(last) >= LOG_EVERY_FRAMES
                    && LAST_LOG_FRAME
                        .compare_exchange(last, frame, Ordering::AcqRel, Ordering::Relaxed)
                        .is_ok()
                {
                    tick_line(frame, ped, world);
                }
            }
            if ticks == SUMMARY_TICKS {
                summary("at 600 ticks");
            }
        }
    }
}

/// One periodic tick line: frame, raw ped handle, coords to two decimals,
/// raw vehicle handle (or `none` when the ped is null).
fn tick_line(frame: u32, ped: [u64; 2], world: Option<([f32; 3], [u64; 2])>) {
    match world {
        Some(([x, y, z], vehicle)) => tracing::info!(
            frame,
            ped = format_args!("{:#x}:{:#x}", ped[0], ped[1]),
            coords = format_args!("({x:.2}, {y:.2}, {z:.2})"),
            vehicle = format_args!("{:#x}:{:#x}", vehicle[0], vehicle[1]),
            "script probe: tick"
        ),
        None => tracing::info!(
            frame,
            ped = format_args!("{:#x}:{:#x}", ped[0], ped[1]),
            coords = format_args!("none"),
            vehicle = format_args!("none"),
            "script probe: tick"
        ),
    }
}

fn skipped(skip: Skip) {
    let counter = match skip {
        Skip::NullThread => &SKIPPED_NULL_THREAD,
        Skip::NoTlsBlock => &SKIPPED_NO_TLS,
        Skip::VmNotReady => &SKIPPED_VM_NOT_READY,
        Skip::Nested => &SKIPPED_NESTED,
        Skip::NoInstance => &SKIPPED_NO_INSTANCE,
        Skip::NoScript => &SKIPPED_NO_SCRIPT,
        Skip::SameFrame => &SKIPPED_SAME_FRAME,
    };
    counter.fetch_add(1, Ordering::Relaxed);
}

/// Writes the counters at INFO: once at 600 ticks, and at exit.
fn summary(when: &str) {
    tracing::info!(
        calls = CALLS.load(Ordering::Relaxed),
        ticks = TICKS.load(Ordering::Relaxed),
        nested_skipped = SKIPPED_NESTED.load(Ordering::Relaxed),
        same_frame_skipped = SKIPPED_SAME_FRAME.load(Ordering::Relaxed),
        null_thread_skipped = SKIPPED_NULL_THREAD.load(Ordering::Relaxed),
        no_tls_skipped = SKIPPED_NO_TLS.load(Ordering::Relaxed),
        vm_not_ready_skipped = SKIPPED_VM_NOT_READY.load(Ordering::Relaxed),
        no_instance_skipped = SKIPPED_NO_INSTANCE.load(Ordering::Relaxed),
        no_script_skipped = SKIPPED_NO_SCRIPT.load(Ordering::Relaxed),
        "script probe: counts {when}"
    );
}

/// Logs the probe's counters when the title exits, if the probe was
/// installed and asked for.
pub fn report() {
    if ORIGINAL.load(Ordering::Relaxed) == 0 {
        return;
    }
    if PROBE.get().is_some_and(|probe| probe.asked) {
        summary("at exit");
    }
}

#[cfg(test)]
mod tests {
    use super::probe_asked_from;

    #[test]
    fn the_script_probe_switch_is_off_by_default() {
        assert!(!probe_asked_from(None));
        assert!(!probe_asked_from(Some("")));
        assert!(!probe_asked_from(Some("0")));
        assert!(!probe_asked_from(Some("off")));
        assert!(probe_asked_from(Some("1")));
        assert!(probe_asked_from(Some(" on ")));
        assert!(!probe_asked_from(Some("maybe")), "an unknown word keeps the default off");
    }

    #[test]
    fn the_hook_has_the_title_script_call_signature() {
        // Compiles only when `script_call_hook` takes all six of the title
        // `script_call`'s parameters: rcx, rdx, r8d, r9, [rsp+28h], [rsp+30h].
        let _: larp_game::script_probe::ScriptCall = super::script_call_hook;
    }
}
