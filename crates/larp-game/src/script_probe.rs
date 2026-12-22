//! The read-only script probe's pure pieces (s36 L3): the `script_call`
//! tick gate, the native handler scan (`find_handlers` ported from the
//! reference) and the native call's `Context` feeder.
//!
//! Nothing here touches title memory or the Windows API: the
//! `apps/larp` `script_probe` module reads the mapped image and the title's
//! globals and calls these.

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
