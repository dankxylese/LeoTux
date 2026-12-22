//! The read-only script probe's pure pieces (s36 L3): the `script_call`
//! tick gate, the native handler scan (`find_handlers` ported from the
//! reference) and the native call's `Context` feeder.
//!
//! Nothing here touches title memory or the Windows API: the `apps/larp`
//! `script_probe` module reads the mapped image and the title's globals and
//! calls these.

use std::ops::Range;

use crate::hooks::ScriptHook;

/// Why a `script_call` entry does not tick the probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// `script_call` was entered with `rcx == 0` (no script thread).
    NullThread,
    /// The calling thread has no title TLS block.
    NoTlsBlock,
    /// The title's TLS VM-ready byte (`TLS_VM_READY`) is zero.
    VmNotReady,
    /// A `script_call` is under way on this thread or on the TLS current
    /// thread: a nested call, not the outermost one.
    Nested,
    /// The script thread's instance pointer (`thread + thread_instance`) is
    /// null.
    NoInstance,
    /// The instance's script id (`instance + instance_id`) is zero.
    NoScript,
    /// `FRAME_NUMBER` is the frame last ticked: one tick per world frame.
    SameFrame,
}

/// The inputs of the tick gate at a `script_call` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gate {
    /// `rcx` of `script_call`: the script thread.
    pub thread: usize,
    /// Whether the calling thread has a title TLS block.
    pub tls_block: bool,
    /// `*(block + TLS_VM_READY) != 0`.
    pub vm_ready: bool,
    /// `*(thread + thread_instance)`.
    pub instance: usize,
    /// `*(thread + thread_calls)`: calls under way on this thread.
    pub thread_calls: u32,
    /// `*(block + TLS_SCRIPT_THREAD)`: the title's current script thread.
    pub tls_thread: usize,
    /// `*(tls_thread + thread_calls)`, zero when `tls_thread` is null.
    pub tls_thread_calls: u32,
    /// `*(instance + instance_id)`: the script's id.
    pub script_id: u32,
    /// `FRAME_NUMBER` (raw, the title's world frame counter).
    pub frame: u32,
    /// The frame last ticked (`u32::MAX` before the first).
    pub last_frame: u32,
}

/// The tick gate, faithful to the reference's `tick()` at the `script_call`
/// site: the reference's `!running(thread) && !running(was)` branch (the form
/// it uses where the hook sits on `script_call`; its `THREAD_CALLS == 1`
/// form is the `script_interpret` site, where `script_call` has already run
/// `incl 0x60(%rsi)` at `script_call+0xd2`). At this site the displaced
/// prologue runs before that `incl`, so the outermost call reads
/// `THREAD_CALLS == 0` and the check is "no `script_call` under way on
/// `thread` or on the TLS current thread".
pub fn decide(g: &Gate) -> Result<(), Skip> {
    if g.thread == 0 {
        return Err(Skip::NullThread);
    }
    if !g.tls_block {
        return Err(Skip::NoTlsBlock);
    }
    if !g.vm_ready {
        return Err(Skip::VmNotReady);
    }
    let running_thread = g.thread_calls != 0;
    let running_tls = g.tls_thread != 0 && g.tls_thread_calls != 0;
    if running_thread || running_tls {
        return Err(Skip::Nested);
    }
    if g.instance == 0 {
        return Err(Skip::NoInstance);
    }
    if g.script_id == 0 {
        return Err(Skip::NoScript);
    }
    if g.frame == g.last_frame {
        return Err(Skip::SameFrame);
    }
    Ok(())
}

/// What the probe installs: the build's table only when the switch is on.
/// `None` means nothing is installed at all: no image scan and no detour.
pub fn selected<'a>(asked: bool, hook: Option<&'a ScriptHook>) -> Option<&'a ScriptHook> {
    if !asked {
        return None;
    }
    hook
}

/// The title's `script_call` as its caller calls it (its Win64 ABI): `rcx`
/// is the script thread, `rdx`, `r8d` and `r9` are the next three, and two
/// arguments ride the stack — `[rsp+28h]` (a pointer: the output copy's
/// destination) and `[rsp+30h]` (a 32-bit count: the copy's capacity in
/// cells, read as `mov 0x98(%rsp), %edx`). Verified in the retail body
/// (`0x3de1f10..0x3de20ce` per `.pdata`): `[entry_rsp+0x28]` is read at
/// `0x3de1fc5` (`mov 0x90(%rsp), %rdi`) and `[entry_rsp+0x30]` at
/// `0x3de2071`; the body reads no third stack argument (after the 7 pushes
/// and `sub rsp, 30h`, entry+0x38 would be `0xa0(%rsp)`, never read).
pub type ScriptCall = unsafe extern "system" fn(usize, usize, u32, usize, usize, u32) -> usize;

/// Calls the moved `script_call` prologue at `original` with every argument
/// the title passed, unchanged: `rcx`, `rdx`, `r8d`, `r9`, `[rsp+28h]` and
/// `[rsp+30h]`.
///
/// # Safety
/// `original` is the address `larp_loader::detour` stored for `script_call`,
/// and the arguments are the six the title's caller passed.
pub unsafe fn forward(
    original: usize,
    thread: usize,
    a: usize,
    b: u32,
    c: usize,
    d: usize,
    e: u32,
) -> usize {
    // SAFETY: the caller's contract; the title's own signature.
    let original: ScriptCall = unsafe { std::mem::transmute(original) };
    // SAFETY: forwarded from the caller.
    unsafe { original(thread, a, b, c, d, e) }
}

/// A native handler's argument block, the reference's exact layout:
/// `{ args, ret, argc, retc }` (24 bytes, 8-byte aligned).
#[repr(C)]
#[derive(Debug)]
pub struct Context {
    pub args: *mut u64,
    pub ret: *mut u64,
    pub argc: i32,
    pub retc: u32,
}

/// The reference's 16-cell argument/result storage, 16-byte aligned: some
/// handlers write vector or structure results past the four ABI cells.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct Cells(pub [u64; 16]);

impl Cells {
    /// All sixteen cells zero.
    pub fn zeros() -> Self {
        Self([0; 16])
    }

    /// `route::cells`: the values in the first cells, the rest zero.
    pub fn of(values: &[u64]) -> Self {
        let mut cells = Self::zeros();
        assert!(values.len() <= cells.0.len(), "more than 16 argument cells");
        cells.0[..values.len()].copy_from_slice(values);
        cells
    }
}

/// Calls `handler` as the reference's `Natives::call` does: `handler(context)`
/// with `args` in 16-cell storage, `argc = args.len()`, and `retc` result
/// cells (`ret` is null when `retc == 0`). Returns the 16 result cells.
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers` (shape
/// `fn(*mut Context)` in the title's Win64 ABI), called on the script thread
/// with the arguments its body reads.
pub unsafe fn call(handler: usize, args: &[u64], retc: usize) -> Cells {
    let mut cells = Cells::of(args);
    let mut ret = Cells::zeros();
    assert!(retc <= ret.0.len(), "more than 16 result cells");
    let mut context = Context {
        args: cells.0.as_mut_ptr(),
        ret: if retc == 0 {
            std::ptr::null_mut()
        } else {
            ret.0.as_mut_ptr()
        },
        argc: args.len() as i32,
        retc: retc as u32,
    };
    // SAFETY: the caller's contract; the same transmute as the reference's
    // `Natives::call`.
    let f: extern "win64" fn(*mut Context) = unsafe { std::mem::transmute(handler) };
    f(&mut context);
    ret
}

/// The reference's `f`: an `f32` bit pattern in a cell.
pub const fn f(value: f32) -> u64 {
    value.to_bits() as u64
}

/// The reference's `route::unpack`: a two-cell vector result (`x`, `y` in
/// the first cell's low and high halves, `z` in the second).
pub fn unpack([xy, z]: [u64; 2]) -> [f32; 3] {
    [
        f32::from_bits(xy as u32),
        f32::from_bits((xy >> 32) as u32),
        f32::from_bits(z as u32),
    ]
}

/// The offsets `i` in `code` where `48 B9 <8-byte id>` (`mov rcx, id`) starts,
/// in order (the reference's `mov_rcx_id_sites`).
fn mov_rcx_id_sites(code: &[u8]) -> impl Iterator<Item = usize> + '_ {
    // A candidate at `i` needs 8 more bytes: the search ends 8 bytes before
    // the end of `code`.
    let searched = &code[..code.len().saturating_sub(8)];
    memchr::memmem::find_iter(searched, &[0x48, 0xB9])
}

/// `.pdata` runtime function entries as `(begin, end)` RVAs, sorted by
/// begin: the first two dwords of each 12-byte entry, zero and
/// non-increasing entries left out (the reference's `functions`).
pub fn pdata_functions(pdata: &[u8]) -> Vec<(u32, u32)> {
    let mut all: Vec<(u32, u32)> = pdata
        .chunks_exact(12)
        .map(|entry| {
            (
                u32::from_le_bytes(entry[0..4].try_into().unwrap_or_default()),
                u32::from_le_bytes(entry[4..8].try_into().unwrap_or_default()),
            )
        })
        .filter(|&(begin, end)| begin != 0 && end > begin)
        .collect();
    all.sort_unstable();
    all
}

/// An id counts when `48 B9 <id>` (`mov rcx, id`) is in `.text` exactly once,
/// in a function that starts with the handlers' shape: the reference's
/// `find_handlers`, ported as is (its error texts too).
pub fn find_handlers(
    image: &[u8],
    text: Range<usize>,
    functions: &[(u32, u32)],
    ids: &[u64],
) -> Vec<Result<usize, String>> {
    let mut hits: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
    if let Some(code) = image.get(text.clone()) {
        for i in mov_rcx_id_sites(code) {
            let value = u64::from_le_bytes(code[i + 2..i + 10].try_into().unwrap_or_default());
            if let Some(n) = ids.iter().position(|&id| id == value) {
                hits[n].push(text.start + i);
            }
        }
    }
    hits.into_iter()
        .zip(ids)
        .map(|(sites, id)| {
            let [site] = sites[..] else {
                return Err(format!(
                    "id {id:#018x}: `mov rcx, id` found {} times, not once",
                    sites.len()
                ));
            };
            let at = functions.partition_point(|&(begin, _)| begin as usize <= site);
            let Some(&(begin, end)) = at.checked_sub(1).and_then(|k| functions.get(k)) else {
                return Err(format!("id {id:#018x} at +{site:#x}: in no function of .pdata"));
            };
            if site >= end as usize {
                return Err(format!("id {id:#018x} at +{site:#x}: in no function of .pdata"));
            }
            let start = begin as usize;
            if handler_shape(image, start, site) {
                Ok(start)
            } else {
                Err(format!(
                    "id {id:#018x} at +{site:#x}: its function +{start:#x} does not start as a native's handler"
                ))
            }
        })
        .collect()
}

/// `mov r, rcx` (`48 89 C8+r`) is absent in STOP_PLAYER_TELEPORT; the `js`
/// goes to the `mov rax, [r]` (`48 8B`) 3 bytes before `site`.
fn handler_shape(image: &[u8], start: usize, site: usize) -> bool {
    let Some(head) = start.checked_add(40).and_then(|end| image.get(start..end)) else {
        return false;
    };
    (0..24).any(|k| {
        if head[k..k + 4] != [0x83, 0x79, 0x10, 0x00] {
            return false;
        }
        let j = if head[k + 4] == 0x48 && head[k + 5] == 0x89 && head[k + 6] & 0xF8 == 0xC8 {
            k + 7
        } else {
            k + 4
        };
        let target = match head[j] {
            0x78 => (start + j + 2).wrapping_add_signed(isize::from(head[j + 1] as i8)),
            0x0F if head[j + 1] == 0x88 => {
                let rel = i32::from_le_bytes(head[j + 2..j + 6].try_into().unwrap_or_default());
                (start + j + 6).wrapping_add_signed(rel as isize)
            }
            _ => return false,
        };
        target.checked_add(3) == Some(site) && image.get(target..target + 2) == Some(&[0x48, 0x8B][..])
    })
}

/// Checks `find_handlers`' results against the expected `(id, rva)` pairs of
/// `SCRIPT_HOOK_NATIVES`: every one must be `Ok(rva)` at its expected RVA.
/// Returns the RVAs in order, or every difference as a message.
pub fn verify_handlers(
    expected: &[(u64, usize)],
    found: &[Result<usize, String>],
) -> Result<Vec<usize>, Vec<String>> {
    if expected.len() != found.len() {
        return Err(vec![format!(
            "{} expected handlers, {} search results",
            expected.len(),
            found.len()
        )]);
    }
    let mut rvas = Vec::with_capacity(expected.len());
    let mut bad = Vec::new();
    for (&(id, rva), found) in expected.iter().zip(found) {
        match found {
            Ok(at) if *at == rva => rvas.push(*at),
            Ok(at) => bad.push(format!("id {id:#018x}: found at +{at:#x}, expected +{rva:#x}")),
            Err(why) => bad.push(format!("id {id:#018x}: {why}")),
        }
    }
    if bad.is_empty() {
        Ok(rvas)
    } else {
        Err(bad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{
        NATIVE_GET_ENTITY_COORDS, NATIVE_GET_VEHICLE_PED_IS_USING, NATIVE_PLAYER_PED_ID, ScriptHook,
        hooks,
    };

    fn build() -> &'static str {
        crate::KNOWN_BUILDS[0].blake3
    }

    fn hook() -> ScriptHook {
        hooks(build()).and_then(|h| h.script_hook).expect("the build's script hook entry")
    }

    fn inputs() -> Gate {
        Gate {
            thread: 0x1000,
            tls_block: true,
            vm_ready: true,
            instance: 0x2000,
            thread_calls: 0,
            tls_thread: 0,
            tls_thread_calls: 0,
            script_id: 0x77,
            frame: 100,
            last_frame: u32::MAX,
        }
    }

    #[test]
    fn a_first_outermost_call_on_a_new_frame_ticks() {
        assert_eq!(decide(&inputs()), Ok(()));
    }

    #[test]
    fn the_same_frame_twice_ticks_once() {
        let mut g = inputs();
        g.last_frame = g.frame;
        assert_eq!(decide(&g), Err(Skip::SameFrame));
    }

    #[test]
    fn a_nested_call_does_not_tick() {
        let mut g = inputs();
        g.thread_calls = 1;
        assert_eq!(decide(&g), Err(Skip::Nested));
        let mut g = inputs();
        g.tls_thread = 0x3000;
        g.tls_thread_calls = 1;
        assert_eq!(decide(&g), Err(Skip::Nested));
        let mut g = inputs();
        g.tls_thread = 0x1000;
        g.tls_thread_calls = 1;
        assert_eq!(decide(&g), Err(Skip::Nested));
    }

    #[test]
    fn a_null_thread_never_ticks() {
        let mut g = inputs();
        g.thread = 0;
        assert_eq!(decide(&g), Err(Skip::NullThread));
    }

    #[test]
    fn a_missing_tls_block_or_vm_never_ticks() {
        let mut g = inputs();
        g.tls_block = false;
        assert_eq!(decide(&g), Err(Skip::NoTlsBlock));
        let mut g = inputs();
        g.vm_ready = false;
        assert_eq!(decide(&g), Err(Skip::VmNotReady));
    }

    #[test]
    fn a_thread_without_an_instance_or_script_never_ticks() {
        let mut g = inputs();
        g.instance = 0;
        assert_eq!(decide(&g), Err(Skip::NoInstance));
        let mut g = inputs();
        g.script_id = 0;
        assert_eq!(decide(&g), Err(Skip::NoScript));
    }

    #[test]
    fn the_switch_off_selects_nothing_so_nothing_is_installed() {
        let h = hook();
        assert!(selected(false, Some(&h)).is_none(), "off: no scan, no detour, table or not");
        assert!(selected(true, Some(&h)).is_some());
        assert!(selected(true, None).is_none());
        assert!(selected(false, None).is_none());
    }

    #[test]
    fn the_three_probe_natives_are_in_the_table() {
        let s = hook();
        for id in [NATIVE_PLAYER_PED_ID, NATIVE_GET_ENTITY_COORDS, NATIVE_GET_VEHICLE_PED_IS_USING] {
            assert!(s.natives.iter().any(|n| n.id == id), "native {id:#x} in SCRIPT_HOOK_NATIVES");
        }
    }

    #[test]
    fn the_native_context_is_the_reference_layout() {
        assert_eq!(std::mem::size_of::<Context>(), 24);
        assert_eq!(std::mem::align_of::<Context>(), 8);
        assert_eq!(std::mem::offset_of!(Context, args), 0);
        assert_eq!(std::mem::offset_of!(Context, ret), 8);
        assert_eq!(std::mem::offset_of!(Context, argc), 16);
        assert_eq!(std::mem::offset_of!(Context, retc), 20);
        assert_eq!(std::mem::align_of::<Cells>(), 16);
        assert_eq!(std::mem::size_of::<Cells>(), 128);
    }

    #[test]
    fn the_cells_of_short_arguments_are_zeroed() {
        let c = Cells::of(&[1, 2, 3]);
        assert_eq!(&c.0[..5], &[1, 2, 3, 0, 0]);
        assert!(c.0[5..].iter().all(|&v| v == 0));
        assert!(Cells::zeros().0.iter().all(|&v| v == 0));
    }

    extern "win64" fn fake_getter(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 3);
            assert_eq!(c.retc, 2);
            let args = std::slice::from_raw_parts(c.args, 3);
            assert_eq!(args, [0x11, 0x22, 1]);
            let ret = std::slice::from_raw_parts_mut(c.ret, 2);
            ret[0] = 0x33;
            ret[1] = 0x44;
        }
    }

    #[test]
    fn the_call_wrapper_feeds_arguments_and_reads_results() {
        // SAFETY: the fake handler has the native's shape and reads only the context.
        let ret = unsafe { call(fake_getter as *const () as usize, &[0x11, 0x22, 1], 2) };
        assert_eq!(&ret.0[..3], &[0x33, 0x44, 0]);
    }

    extern "win64" fn fake_no_result(context: *mut Context) {
        // SAFETY: the caller passes a live Context.
        unsafe {
            let c = &*context;
            assert_eq!(c.retc, 0);
            assert!(c.ret.is_null(), "no result cells: ret is null");
            assert_eq!(c.argc, 0);
        }
    }

    #[test]
    fn a_call_with_no_results_passes_a_null_result_pointer() {
        // SAFETY: the fake handler has the native's shape.
        let ret = unsafe { call(fake_no_result as *const () as usize, &[], 0) };
        assert!(ret.0.iter().all(|&v| v == 0));
    }

    #[test]
    fn the_coordinate_result_unpacks_like_the_reference() {
        let packed = f(1.5) | f(-2.25) << 32;
        assert_eq!(unpack([packed, f(33.0)]), [1.5, -2.25, 33.0]);
    }

    static SEEN_FIFTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static SEEN_SIXTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    extern "system" fn probe_six(a: usize, b: usize, c: u32, d: usize, e: usize, f: u32) -> usize {
        SEEN_FIFTH.store(e, std::sync::atomic::Ordering::Relaxed);
        SEEN_SIXTH.store(f, std::sync::atomic::Ordering::Relaxed);
        a ^ b ^ c as usize ^ d ^ e ^ f as usize
    }

    #[test]
    fn forward_passes_all_six_script_call_arguments() {
        let original = probe_six as *const () as usize;
        // SAFETY: the fake callee has `ScriptCall`'s shape and only records its arguments.
        let ret = unsafe { forward(original, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66) };
        assert_eq!(
            SEEN_FIFTH.load(std::sync::atomic::Ordering::Relaxed),
            0x55,
            "5th argument ([rsp+28h] under Win64)"
        );
        assert_eq!(
            SEEN_SIXTH.load(std::sync::atomic::Ordering::Relaxed),
            0x66,
            "6th argument ([rsp+30h] under Win64, read as 32-bit edx)"
        );
        assert_eq!(ret, 0x11 ^ 0x22 ^ 0x33 ^ 0x44 ^ 0x55 ^ 0x66);
    }

    static SEEN_WIN64_FIFTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static SEEN_WIN64_SIXTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    #[test]
    fn a_win64_six_argument_callee_reads_the_last_two_from_the_stack() {
        unsafe extern "win64" fn probe(
            a: usize,
            b: usize,
            c: u32,
            d: usize,
            e: usize,
            f: u32,
        ) -> usize {
            SEEN_WIN64_FIFTH.store(e, std::sync::atomic::Ordering::Relaxed);
            SEEN_WIN64_SIXTH.store(f, std::sync::atomic::Ordering::Relaxed);
            a ^ b ^ c as usize ^ d ^ e ^ f as usize
        }
        let original: unsafe extern "win64" fn(usize, usize, u32, usize, usize, u32) -> usize = probe;
        // SAFETY: the probe is a six-argument Win64 function, the title's shape.
        let ret = unsafe { original(0x11, 0x22, 0x33, 0x44, 0x5555, 0x6666) };
        assert_eq!(SEEN_WIN64_FIFTH.load(std::sync::atomic::Ordering::Relaxed), 0x5555);
        assert_eq!(SEEN_WIN64_SIXTH.load(std::sync::atomic::Ordering::Relaxed), 0x6666);
        assert_eq!(ret, 0x11 ^ 0x22 ^ 0x33 ^ 0x44 ^ 0x5555 ^ 0x6666);
    }

    const ID: u64 = 0x0123_4567_89AB_CDEF;
    const START: usize = 0x1000;
    const SITE: usize = 0x1012;

    /// A shaped handler at `START`: `cmp dword [rcx+10h], 0; mov rcx, ...; js +6`
    /// to `mov rax, [rcx]` three bytes before `mov rcx, ID` at `SITE`.
    fn image_with_handler() -> Vec<u8> {
        let mut image = vec![0xCCu8; 0x1200];
        image[START..START + 4].copy_from_slice(&[0x83, 0x79, 0x10, 0x00]);
        image[START + 4..START + 7].copy_from_slice(&[0x48, 0x89, 0xC8]);
        image[START + 7..START + 9].copy_from_slice(&[0x78, 0x06]);
        image[0x100F..0x1012].copy_from_slice(&[0x48, 0x8B, 0x01]);
        image[SITE..SITE + 2].copy_from_slice(&[0x48, 0xB9]);
        image[SITE + 2..SITE + 10].copy_from_slice(&ID.to_le_bytes());
        image
    }

    fn functions() -> Vec<(u32, u32)> {
        vec![(START as u32, 0x1100)]
    }

    #[test]
    fn find_handlers_accepts_a_unique_shaped_handler_at_its_site() {
        let image = image_with_handler();
        let found = find_handlers(&image, START..0x1100, &functions(), &[ID, ID ^ 1]);
        assert_eq!(found[0], Ok(START));
        assert!(found[1].as_ref().is_err_and(|why| why.contains("found 0 times")), "{:?}", found[1]);
    }

    #[test]
    fn find_handlers_refuses_a_missing_shape_and_a_repeated_id() {
        let mut image = image_with_handler();
        image[START] = 0x90;
        let found = find_handlers(&image, START..0x1100, &functions(), &[ID]);
        assert!(
            found[0].as_ref().is_err_and(|why| why.contains("does not start as a native's handler")),
            "{:?}",
            found[0]
        );

        let mut image = image_with_handler();
        let mut second = [0u8; 10];
        second[..2].copy_from_slice(&[0x48, 0xB9]);
        second[2..].copy_from_slice(&ID.to_le_bytes());
        let at = 0x1100 - 10;
        image[at..at + 10].copy_from_slice(&second);
        let found = find_handlers(&image, START..0x1100, &functions(), &[ID]);
        assert!(found[0].as_ref().is_err_and(|why| why.contains("found 2 times")), "{:?}", found[0]);
    }

    #[test]
    fn find_handlers_refuses_a_site_outside_pdata() {
        let image = image_with_handler();
        let found = find_handlers(&image, START..0x1100, &[(0x2000, 0x2100)], &[ID]);
        assert!(
            found[0].as_ref().is_err_and(|why| why.contains("in no function of .pdata")),
            "{:?}",
            found[0]
        );
        let found = find_handlers(&image, START..0x1100, &[(0x1000, 0x1004)], &[ID]);
        assert!(
            found[0].as_ref().is_err_and(|why| why.contains("in no function of .pdata")),
            "{:?}",
            found[0]
        );
    }

    #[test]
    fn pdata_functions_keeps_sorted_well_formed_entries() {
        let mut pdata = Vec::new();
        for (b, e) in [(0x3000u32, 0x3100u32), (0, 0x10), (0x2000, 0x2000), (0x1000, 0x1800)] {
            pdata.extend_from_slice(&b.to_le_bytes());
            pdata.extend_from_slice(&e.to_le_bytes());
            pdata.extend_from_slice(&0u32.to_le_bytes());
        }
        pdata.extend_from_slice(&[0xAA; 5]);
        assert_eq!(pdata_functions(&pdata), vec![(0x1000, 0x1800), (0x3000, 0x3100)]);
    }

    #[test]
    fn verify_handlers_accepts_the_expected_rvas_and_reports_the_rest() {
        let expected = [(ID, START), (ID + 1, 0x2000)];
        assert_eq!(verify_handlers(&expected, &[Ok(START), Ok(0x2000)]), Ok(vec![START, 0x2000]));
        let bad = verify_handlers(&expected, &[Ok(START + 0x10), Ok(0x2000)]).unwrap_err();
        assert_eq!(bad.len(), 1);
        assert!(bad[0].contains("found at +0x1010") && bad[0].contains("expected +0x1000"), "{bad:?}");
        let bad = verify_handlers(&expected, &[Ok(START), Err("in no function".into())]).unwrap_err();
        assert!(bad[0].contains("in no function"), "{bad:?}");
        assert!(verify_handlers(&expected, &[Ok(START)]).is_err(), "length mismatch");
    }
}
