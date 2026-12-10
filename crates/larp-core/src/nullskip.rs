//! Fail-closed null skips: the title's own lifecycle race, answered.

#[cfg(test)]
mod tests {
    use super::{
        Answer, Code, Decline, Family, Fault, NullSkip, Outcome, State, Switches,
    };

    /// A title image the guards may skip in: a base and a length, as the loader
    /// registers one when it maps an image.
    const IMAGE: u64 = 0x1_4000_0000;
    const IMAGE_LEN: usize = 0x10_0000;

    // The general registers as instructions encode them.
    const RAX: usize = 0;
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
        let code = Code::new(
            rip,
            &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08],
        );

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
        let code = Code::new(
            rip,
            &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08],
        );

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
        let code = Code::new(
            rip,
            &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08],
        );

        assert_eq!(
            guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0),
            Outcome::Ignored,
            "the fault must be the null slot the call reads, not one near it"
        );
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
        let state = State::new(
            rip,
            {
                let mut r = regs();
                r[RDI] = 0x10;
                r
            },
        );
        let code = Code::new(
            rip,
            &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08],
        );
        skip(guard.decide(Fault::read(0x8, rip + 6), &state, &code, 0));

        // two chain loads at two sites
        skip(chain_at(&guard, IMAGE + 0x600, 0));
        skip(chain_at(&guard, IMAGE + 0x640, 0));

        // one small write
        let rip = IMAGE + 0x700;
        let state = State::new(
            rip,
            {
                let mut r = regs();
                r[RAX] = 0xf0;
                r
            },
        );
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
        let code = Code::new(
            rip,
            &[0x48, 0x8b, 0x07, 0x48, 0x89, 0xc1, 0xff, 0x50, 0x08],
        );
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

        guard.images().unmap(IMAGE);

        assert_eq!(
            chain_at(&guard, IMAGE + 0x840, 0),
            Outcome::Ignored,
            "no code there is the title's any more"
        );
    }
}
