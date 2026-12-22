//! Read-only script probe (`LARP_SCRIPT_PROBE=1`): detours `script_call`,
//! ticks once per world frame on the script thread and calls three verified
//! native getters, logging what they return.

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
}
