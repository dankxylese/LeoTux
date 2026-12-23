//! The route playback's pad channel (`LARP_SCRIPT_ROUTE_PLAY`): one state
//! for host pad slot 0, set once per script tick by `apps/larp`'s
//! `script_play`, merged over the sources below it by [`Routed`].
//!
//! Precedence on slot 0 is **route over script over host**: the route pad
//! replaces the whole slot-0 state (buttons, sticks, triggers) that
//! `script::Scripted` and the host produced, for the tick it is set. The
//! input script's held keyboard keys are not touched and still reach the
//! title (so a key can be held to skip a cutscene while the route drives),
//! and its pad steps are overridden only while the route is active; when the
//! route is [`set_route_pad`]`(None)` the script and host state comes back.
//! Slots 1-3 are the host's as before.

use std::sync::Mutex;

use super::{PadState, Rumbler, Source};

/// The pad state the route playback drives on host slot 0. Every field is
/// written each tick: buttons are the title's pad bits (see [`buttons`]),
/// sticks are `-1..=1` (x right, y up) and triggers `0..=1`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoutePad {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

/// The pad button bits [`RoutePad::buttons`] carries, as `gameinput` maps
/// them to the title's buttons.
pub mod buttons {
    pub const MENU: u32 = super::super::MENU;
    pub const VIEW: u32 = super::super::VIEW;
    pub const A: u32 = super::super::A;
    pub const B: u32 = super::super::B;
    pub const X: u32 = super::super::X;
    pub const Y: u32 = super::super::Y;
    pub const UP: u32 = super::super::UP;
    pub const DOWN: u32 = super::super::DOWN;
    pub const LEFT: u32 = super::super::LEFT;
    pub const RIGHT: u32 = super::super::RIGHT;
    pub const LEFT_SHOULDER: u32 = super::super::LEFT_SHOULDER;
    pub const RIGHT_SHOULDER: u32 = super::super::RIGHT_SHOULDER;
    pub const LEFT_STICK: u32 = super::super::LEFT_STICK;
    pub const RIGHT_STICK: u32 = super::super::RIGHT_STICK;
}

static ROUTE: Mutex<Option<RoutePad>> = Mutex::new(None);

/// Sets the route's slot-0 pad state, or `None` to hand slot 0 back to the
/// script and host sources.
pub fn set_route_pad(pad: Option<RoutePad>) {
    *ROUTE.lock().unwrap_or_else(|e| e.into_inner()) = pad;
}

/// The current route pad state, if any.
#[cfg(test)]
pub fn route_pad() -> Option<RoutePad> {
    *ROUTE.lock().unwrap_or_else(|e| e.into_inner())
}

fn state(pad: RoutePad) -> PadState {
    PadState {
        buttons: pad.buttons,
        left_trigger: pad.left_trigger,
        right_trigger: pad.right_trigger,
        left_x: pad.left_x,
        left_y: pad.left_y,
        right_x: pad.right_x,
        right_y: pad.right_y,
    }
}

/// The sources below, with the route pad over host slot 0.
struct Routed {
    host: Box<dyn Source>,
}

impl Source for Routed {
    fn pad(&mut self, slot: usize) -> Option<PadState> {
        let host = self.host.pad(slot);
        if slot != 0 {
            return host;
        }
        match *ROUTE.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(pad) => Some(state(pad)),
            None => host,
        }
    }

    fn keys(&mut self) -> Vec<super::KeyState> {
        self.host.keys()
    }

    fn rumbler(&self) -> Rumbler {
        self.host.rumbler()
    }
}

/// Wraps `host` (the input script over the host) with the route pad channel.
pub(super) fn wrap(host: Box<dyn Source>) -> Box<dyn Source> {
    Box::new(Routed { host })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::gameinput::{A, KeyState, X};

    struct Fake {
        pad0: Option<PadState>,
        keys: Vec<KeyState>,
    }

    impl Source for Fake {
        fn pad(&mut self, slot: usize) -> Option<PadState> {
            if slot == 0 { self.pad0 } else { None }
        }
        fn keys(&mut self) -> Vec<KeyState> {
            self.keys.clone()
        }
        fn rumbler(&self) -> Rumbler {
            Box::new(|_, _, _| {})
        }
    }

    #[test]
    fn the_route_pad_overlays_slot_zero_and_keys_pass_through() {
        // The bits exposed to the playback are the title's pad bits.
        assert_eq!(buttons::A, 0x4);
        assert_eq!(buttons::X, 0x10);
        assert_eq!(buttons::MENU, 0x1);

        let host_pad = PadState {
            buttons: A,
            left_trigger: 0.2,
            right_trigger: 0.3,
            left_x: 0.4,
            left_y: 0.5,
            right_x: 0.6,
            right_y: 0.7,
        };
        let host_key = KeyState { scan_code: 111, code_point: 0, virtual_key: b'X', dead_key: false };
        let mut source = wrap(Box::new(Fake { pad0: Some(host_pad), keys: vec![host_key] }));

        // With no route state the host/script state and keys are unchanged.
        set_route_pad(None);
        assert_eq!(source.pad(0), Some(host_pad));
        assert_eq!(source.pad(1), None);
        assert_eq!(source.keys(), vec![host_key]);

        // A route state replaces every field of slot 0, leaves other slots
        // and keys alone.
        let route = RoutePad {
            buttons: X | buttons::Y,
            left_trigger: 0.9,
            right_trigger: 1.0,
            left_x: -0.25,
            left_y: 0.75,
            right_x: 0.0,
            right_y: -0.5,
        };
        set_route_pad(Some(route));
        assert_eq!(
            source.pad(0),
            Some(PadState {
                buttons: X | buttons::Y,
                left_trigger: 0.9,
                right_trigger: 1.0,
                left_x: -0.25,
                left_y: 0.75,
                right_x: 0.0,
                right_y: -0.5,
            })
        );
        assert_eq!(source.pad(1), None, "other slots stay the host's");
        assert_eq!(source.keys(), vec![host_key], "the input script's keys still reach the title");

        // Clearing hands slot 0 back.
        set_route_pad(None);
        assert_eq!(source.pad(0), Some(host_pad));
        assert_eq!(route_pad(), None);
    }
}
