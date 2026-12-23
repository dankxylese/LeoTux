//! Scripted input, `LARP_INPUT_SCRIPT=<path>`: timed steps that press host
//! pad slot 0's buttons, sticks and triggers, hold keyboard keys and turn
//! the mouse camera, for runs nobody plays. Slot 0 is then always connected:
//! the script's state on top of the host pad there (buttons added, a stick or
//! trigger the script sets taking its value), or the script's alone with
//! none there. The steps run in the poll thread, so a reading is made per
//! change of the merged state.
//!
//! One step a line, `#` starts a comment:
//!
//! ```text
//! <when> [every <period> until <until>] <what>
//! <when>, <until>: <seconds>s since the process started | f<frame> (frames begun)
//! <period>: <seconds>s | f<frame>, positive, same unit as <when> and <until>
//! <what>: press <button> [<ms>]   down, held <ms> (150), up
//!         down <button> | up <button>
//!         stick <l|r> <x> <y>     -1 to 1, up positive; held until the
//!                                 next; 0 0 hands it back to the host
//!         trigger <l|r> <v>       0 to 1; 0 hands it back to the host
//!         key press <key> [<ms>]  down, held <ms> (150), up
//!         key down <key> | key up <key>
//!         mouse <dx> <dy>         counts per second, sign per axis,
//!                                 decimals allowed; held until the next;
//!                                 0 0 stops and hands the camera back
//! ```
//!
//! Pad buttons: A, B, X, Y, MENU, VIEW, UP, DOWN, LEFT, RIGHT,
//! LEFT_SHOULDER, RIGHT_SHOULDER, LEFT_STICK, RIGHT_STICK.
//! Keys: A-Z, 0-9, SPACE, ENTER, ESCAPE, TAB, BACKSPACE, UP, DOWN, LEFT,
//! RIGHT, F1-F12 (any case). Keywords (`every`, `until`, `press`, `down`, `up`,
//! `stick`, `trigger`, `key`, `mouse`) are lowercase only. Each step happens
//! once, at the first poll at or after its moment; steps due at the same poll
//! happen in file order. A repeating step fires at first, first + period, ...
//! while <= until, with `<until>` at or after `<when>`; a repeating `mouse`
//! step keeps its rate after its last occurrence until the next `mouse` step.
//! A key's latest step decides when it goes up, like a pad button.
//! Script-held keys appear in the title's keyboard even while its window
//! lacks focus. Mouse turn rates accrue at each poll while the direct mouse
//! camera is live (`LARP_MOUSE_CAMERA=direct`), capped at 100 ms a poll, so
//! time in menus, without focus or in a stall does not become one large turn
//! when the camera comes back. A bad line refuses the whole script.

use std::fmt;
use std::time::{Duration, Instant};

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER,
    RIGHT_STICK, Source, UP, VIEW, X, Y,
};

const BUTTONS: [(&str, u32); 14] = [
    ("A", A),
    ("B", B),
    ("X", X),
    ("Y", Y),
    ("MENU", MENU),
    ("VIEW", VIEW),
    ("UP", UP),
    ("DOWN", DOWN),
    ("LEFT", LEFT),
    ("RIGHT", RIGHT),
    ("LEFT_SHOULDER", LEFT_SHOULDER),
    ("RIGHT_SHOULDER", RIGHT_SHOULDER),
    ("LEFT_STICK", LEFT_STICK),
    ("RIGHT_STICK", RIGHT_STICK),
];

const PRESS: Duration = Duration::from_millis(150);

/// The longest slice of time a mouse turn accrues in one poll. A stall while
/// the camera is live turns at most this much, never a burst.
const MOUSE_MAX_STEP: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    Seconds(Duration),
    Frame(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Repeat {
    Seconds { every: Duration, until: Duration },
    Frames { every: u64, until: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Press(u32, Duration),
    Down(u32),
    Up(u32),
    /// Left (0) or right (1), x, y.
    Stick(usize, f32, f32),
    Trigger(usize, f32),
    KeyPress(u8, Duration),
    KeyDown(u8),
    KeyUp(u8),
    /// Counts per second, x and y (sign per axis).
    Mouse(f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    when: When,
    repeat: Option<Repeat>,
    what: What,
}

fn button_name(bit: u32) -> &'static str {
    BUTTONS.iter().find(|b| b.1 == bit).map_or("?", |b| b.0)
}

fn side_name(side: usize) -> &'static str {
    if side == 0 { "l" } else { "r" }
}

fn key_label(vk: u8) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as char).to_string(),
        0x20 => "SPACE".into(),
        0x0D => "ENTER".into(),
        0x1B => "ESCAPE".into(),
        0x09 => "TAB".into(),
        0x08 => "BACKSPACE".into(),
        0x25 => "LEFT".into(),
        0x26 => "UP".into(),
        0x27 => "RIGHT".into(),
        0x28 => "DOWN".into(),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        _ => format!("0x{vk:02X}"),
    }
}

impl fmt::Display for What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            What::Press(b, held) => write!(f, "press {} {} ms", button_name(b), held.as_millis()),
            What::Down(b) => write!(f, "down {}", button_name(b)),
            What::Up(b) => write!(f, "up {}", button_name(b)),
            What::Stick(s, x, y) => write!(f, "stick {} {x} {y}", side_name(s)),
            What::Trigger(s, v) => write!(f, "trigger {} {v}", side_name(s)),
            What::KeyPress(k, held) => {
                write!(f, "key press {} {} ms", key_label(k), held.as_millis())
            }
            What::KeyDown(k) => write!(f, "key down {}", key_label(k)),
            What::KeyUp(k) => write!(f, "key up {}", key_label(k)),
            What::Mouse(dx, dy) => write!(f, "mouse {dx} {dy}"),
        }
    }
}

fn when(word: &str) -> Result<When, String> {
    if let Some(frame) = word.strip_prefix('f') {
        frame
            .parse()
            .map(When::Frame)
            .map_err(|_| format!("bad frame `{word}`"))
    } else if let Some(seconds) = word.strip_suffix('s') {
        seconds
            .parse::<f64>()
            .ok()
            .filter(|s| *s >= 0.0)
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .map(When::Seconds)
            .ok_or_else(|| format!("bad time `{word}`"))
    } else {
        Err(format!("`{word}` is no time (`<seconds>s` or `f<frame>`)"))
    }
}

fn button(word: &str) -> Result<u32, String> {
    BUTTONS
        .iter()
        .find(|b| b.0.eq_ignore_ascii_case(word))
        .map(|b| b.1)
        .ok_or_else(|| format!("unknown button `{word}`"))
}

fn key(word: &str) -> Result<u8, String> {
    let upper = word.to_ascii_uppercase();
    if upper.len() == 1 {
        let byte = upper.as_bytes()[0];
        if byte.is_ascii_uppercase() || byte.is_ascii_digit() {
            return Ok(byte);
        }
    }
    let vk = match upper.as_str() {
        "SPACE" => 0x20,
        "ENTER" => 0x0D,
        "ESCAPE" => 0x1B,
        "TAB" => 0x09,
        "BACKSPACE" => 0x08,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        _ => {
            if let Some(number) = upper.strip_prefix('F') {
                if let Ok(n) = number.parse::<u8>() {
                    if (1..=12).contains(&n) {
                        return Ok(0x70 + n - 1);
                    }
                }
            }
            return Err(format!("unknown key `{word}`"));
        }
    };
    Ok(vk)
}

fn side(word: &str) -> Result<usize, String> {
    match word {
        "l" | "L" => Ok(0),
        "r" | "R" => Ok(1),
        _ => Err(format!("`{word}` is neither l nor r")),
    }
}

fn level(word: &str, low: f32) -> Result<f32, String> {
    word.parse::<f32>()
        .ok()
        .filter(|v| (low..=1.0).contains(v))
        .ok_or_else(|| format!("`{word}` is not a number from {low} to 1"))
}

fn mouse_rate(word: &str) -> Result<f64, String> {
    word.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("`{word}` is no mouse rate (a finite number)"))
}

fn hold(word: &str) -> Result<Duration, String> {
    let ms = word
        .parse::<u64>()
        .ok()
        .filter(|&ms| ms > 0)
        .ok_or_else(|| format!("`{word}` is no hold in milliseconds"))?;
    Ok(Duration::from_millis(ms))
}

fn what(words: &[&str]) -> Result<What, String> {
    Ok(match words {
        ["press", b] => What::Press(button(b)?, PRESS),
        ["press", b, ms] => What::Press(button(b)?, hold(ms)?),
        ["down", b] => What::Down(button(b)?),
        ["up", b] => What::Up(button(b)?),
        ["stick", s, x, y] => What::Stick(side(s)?, level(x, -1.0)?, level(y, -1.0)?),
        ["trigger", s, v] => What::Trigger(side(s)?, level(v, 0.0)?),
        ["key", "press", k] => What::KeyPress(key(k)?, PRESS),
        ["key", "press", k, ms] => What::KeyPress(key(k)?, hold(ms)?),
        ["key", "down", k] => What::KeyDown(key(k)?),
        ["key", "up", k] => What::KeyUp(key(k)?),
        ["mouse", dx, dy] => What::Mouse(mouse_rate(dx)?, mouse_rate(dy)?),
        _ => return Err("not a step (press, down, up, stick, trigger, key, mouse)".into()),
    })
}

fn parse_repeat(at: When, period: When, until: When) -> Result<Repeat, String> {
    match (at, period, until) {
        (When::Seconds(at), When::Seconds(every), When::Seconds(until)) => {
            if every.is_zero() {
                return Err("repeat period must be more than 0s".into());
            }
            if until < at {
                return Err("repeat until is before its first time".into());
            }
            Ok(Repeat::Seconds { every, until })
        }
        (When::Frame(at), When::Frame(every), When::Frame(until)) => {
            if every == 0 {
                return Err("repeat period must be more than f0".into());
            }
            if until < at {
                return Err("repeat until is before its first frame".into());
            }
            Ok(Repeat::Frames { every, until })
        }
        _ => Err("repeat first time, period and until must use the same unit".into()),
    }
}

/// The steps of a script, or the first bad line (from 1) and what is wrong.
/// A UTF-8 byte order mark before the first line is skipped.
fn parse(text: &str) -> Result<Vec<Step>, (usize, String)> {
    let mut steps = Vec::new();
    for (i, line) in text.trim_start_matches('\u{FEFF}').lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default();
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some((first, rest)) = words.split_first() else {
            continue;
        };
        let step = (|| -> Result<Step, String> {
            let at = when(first)?;
            let (rest, repeat) = if rest.first() == Some(&"every") {
                if rest.len() < 5 || rest[2] != "until" {
                    return Err("repeat is `every <period> until <until> <step>`".into());
                }
                let period = when(rest[1]).map_err(|e| format!("repeat period: {e}"))?;
                let until = when(rest[3]).map_err(|e| format!("repeat until: {e}"))?;
                (&rest[4..], Some(parse_repeat(at, period, until)?))
            } else {
                (rest, None)
            };
            let what = what(rest)?;
            Ok(Step {
                when: at,
                repeat,
                what,
            })
        })();
        steps.push(step.map_err(|e| (i + 1, e))?);
    }
    Ok(steps)
}

#[cfg(test)]
mod parse_tests {
    use super::{Repeat, What, When, X, parse};
    use std::time::Duration;

    /// PowerShell 5's `-Encoding UTF8` and Notepad's "UTF-8 with BOM" start the file
    /// with a byte order mark; the first step is still read.
    #[test]
    fn a_byte_order_mark_does_not_refuse_the_script() {
        let steps = parse("\u{FEFF}1s press X\r\nf10 down X\r\n").expect("the script is read");
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].when, When::Seconds(Duration::from_secs(1)));
        assert_eq!(steps[0].what, What::Press(X, Duration::from_millis(150)));
        assert_eq!(steps[1].when, When::Frame(10));
        // A bad line is still named by its number.
        assert_eq!(parse("\u{FEFF}1s press X\nnope\n").unwrap_err().0, 2);
    }

    #[test]
    fn new_words_parse_and_bad_lines_keep_their_line() {
        let good = [
            "1s key down X",
            "1s key up x",
            "1s key press ENTER",
            "1s key press SPACE 300",
            "1s key down 7",
            "1s key down UP",
            "1s key down DOWN",
            "1s key down LEFT",
            "1s key down RIGHT",
            "1s key down ESCAPE",
            "1s key down TAB",
            "1s key down BACKSPACE",
            "1s mouse 12.5 -3.25",
            "1s mouse 0 0",
            "5s every 1s until 60s press A",
            "f60 every f30 until f600 down X",
            "5s every 0.5s until 10s key down X",
        ];
        for line in good {
            assert!(parse(line).is_ok(), "{line}: {:?}", parse(line));
        }
        assert!(parse("\u{FEFF}1s key down X\r\n").is_ok());
        let bad = [
            ("1s key down NOPE", "unknown key"),
            ("1s key press X 0", "hold in milliseconds"),
            ("1s mouse NaN 0", "rate"),
            ("1s mouse 0 inf", "rate"),
            ("1s every 0s until 10s press A", "period"),
            ("f1 every f0 until f10 press A", "period"),
            ("1s every 1s until 0.5s press A", "before"),
            ("f10 every f1 until f5 press A", "before"),
            ("1s every 1s until 10s", "repeat"),
            ("1s every 1s press A", "repeat"),
            ("1s every f30 until 10s press A", "same unit"),
        ];
        for (line, want) in bad {
            let err = parse(line).unwrap_err().1;
            assert!(err.contains(want), "{line}: {err}");
        }
        assert_eq!(parse("1s key down X\n1s key down NOPE\n").unwrap_err().0, 2);
    }

    #[test]
    fn new_words_keep_their_values_and_codes() {
        let text = "1s key down X\n2s key up x\n3s key press ENTER 200\n\
                    4s mouse 12.5 -3.25\n5s every 1s until 60s press A\n\
                    f60 every f30 until f600 key down X\n";
        let steps = parse(text).expect("the script is read");
        assert_eq!(steps[0].what, What::KeyDown(b'X'));
        assert_eq!(steps[0].repeat, None);
        assert_eq!(steps[1].what, What::KeyUp(b'X'));
        assert_eq!(steps[2].what, What::KeyPress(0x0D, Duration::from_millis(200)));
        assert_eq!(steps[3].what, What::Mouse(12.5, -3.25));
        assert_eq!(steps[4].what, What::Press(super::A, Duration::from_millis(150)));
        assert_eq!(
            steps[4].repeat,
            Some(Repeat::Seconds {
                every: Duration::from_secs(1),
                until: Duration::from_secs(60),
            })
        );
        assert_eq!(steps[5].what, What::KeyDown(b'X'));
        assert_eq!(
            steps[5].repeat,
            Some(Repeat::Frames {
                every: 30,
                until: 600,
            })
        );
        let codes = [
            ("SPACE", 0x20),
            ("ENTER", 0x0D),
            ("ESCAPE", 0x1B),
            ("TAB", 0x09),
            ("BACKSPACE", 0x08),
            ("LEFT", 0x25),
            ("UP", 0x26),
            ("RIGHT", 0x27),
            ("DOWN", 0x28),
            ("F1", 0x70),
            ("F9", 0x78),
            ("F12", 0x7B),
            ("7", 0x37),
            ("z", 0x5A),
        ];
        for (name, vk) in codes {
            let steps = parse(&format!("0s key down {name}\n")).expect("the key parses");
            assert_eq!(steps[0].what, What::KeyDown(vk), "{name}");
        }
    }
}

/// Fractional mouse counts held back between polls, in counts per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct MouseTurn {
    rate_x: f64,
    rate_y: f64,
    frac_x: f64,
    frac_y: f64,
}

impl MouseTurn {
    fn set(&mut self, dx: f64, dy: f64) {
        self.rate_x = dx;
        self.rate_y = dy;
        if dx == 0.0 && dy == 0.0 {
            self.frac_x = 0.0;
            self.frac_y = 0.0;
        }
    }

    fn active(&self) -> bool {
        self.rate_x != 0.0 || self.rate_y != 0.0
    }

    /// Counts to add this poll: only while the direct camera is live, at most
    /// [`MOUSE_MAX_STEP`] of elapsed time, with the fraction kept for next time.
    fn step(&mut self, elapsed: Duration, camera_live: bool) -> Option<(i32, i32)> {
        if !camera_live || !self.active() {
            return None;
        }
        let dt = elapsed.min(MOUSE_MAX_STEP).as_secs_f64();
        self.frac_x += self.rate_x * dt;
        self.frac_y += self.rate_y * dt;
        let ix = self.frac_x.trunc();
        let iy = self.frac_y.trunc();
        self.frac_x -= ix;
        self.frac_y -= iy;
        let dx = ix.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
        let dy = iy.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
        (dx != 0 || dy != 0).then_some((dx, dy))
    }
}

/// The host's input with the script's pad and keys on host slot 0.
struct Scripted {
    host: Box<dyn Source>,
    started: Instant,
    /// The previous poll: the mouse turn rate's elapsed clock.
    last_poll: Instant,
    /// Steps still to happen, in file order.
    pending: Vec<Step>,
    buttons: u32,
    /// A press's release: when, and the button.
    releases: Vec<(Instant, u32)>,
    /// Script-held virtual-key codes, in the order they went down.
    held_keys: Vec<u8>,
    /// A key press's release: when, and the virtual-key code.
    key_releases: Vec<(Instant, u8)>,
    sticks: [Option<(f32, f32)>; 2],
    triggers: [Option<f32>; 2],
    mouse: MouseTurn,
}

impl Scripted {
    /// Brings the script up to now: releases first, so a press made in this
    /// poll is seen down by at least one reading.
    fn advance(&mut self) {
        let now = Instant::now();
        let frame = larp_gpu::frame::current();
        let camera_live = crate::mousehook::camera_live();
        if let Some((dx, dy)) = self.advance_at(now, frame, camera_live) {
            tracing::debug!("input script: frame {frame}: mouse {dx} {dy} to the camera");
            crate::mousehook::add_scripted_motion(dx, dy);
        }
    }

    /// [`Scripted::advance`] with its clock, frame and camera state given, so
    /// a test can drive it without waiting. Returns the mouse counts to add.
    fn advance_at(
        &mut self,
        now: Instant,
        frame: u64,
        camera_live: bool,
    ) -> Option<(i32, i32)> {
        let buttons = &mut self.buttons;
        self.releases.retain(|&(at, bit)| {
            let due = at <= now;
            if due {
                *buttons &= !bit;
            }
            !due
        });
        let held_keys = &mut self.held_keys;
        self.key_releases.retain(|&(at, vk)| {
            let due = at <= now;
            if due {
                held_keys.retain(|&k| k != vk);
            }
            !due
        });

        let elapsed = now.saturating_duration_since(self.started);
        let since_poll = now.saturating_duration_since(self.last_poll);
        self.last_poll = now;
        let motion = self.mouse.step(since_poll, camera_live);

        if !self.pending.is_empty() {
            let pending = std::mem::take(&mut self.pending);
            let mut kept = Vec::with_capacity(pending.len());
            for mut step in pending {
                let due = match step.when {
                    When::Seconds(at) => elapsed >= at,
                    When::Frame(at) => frame >= at,
                };
                match step.repeat {
                    None => {
                        if due {
                            self.fire(step.what, now, elapsed, frame);
                        } else {
                            kept.push(step);
                        }
                    }
                    Some(repeat) => {
                        let next = if !due {
                            None
                        } else {
                            let next = match (step.when, repeat) {
                                (When::Seconds(at), Repeat::Seconds { every, until }) => {
                                    let at_n = at.as_nanos();
                                    let every_n = every.as_nanos();
                                    let until_n = until.as_nanos();
                                    let cap = elapsed.as_nanos().min(until_n);
                                    let k = (cap - at_n) / every_n;
                                    let fired = at_n + every_n * k;
                                    let next = fired.saturating_add(every_n);
                                    if next <= until_n {
                                        Some(When::Seconds(duration_from_nanos(next)))
                                    } else {
                                        None
                                    }
                                }
                                (When::Frame(at), Repeat::Frames { every, until }) => {
                                    let cap = frame.min(until);
                                    let k = (cap - at) / every;
                                    let fired = at + every * k;
                                    let next = fired.saturating_add(every);
                                    (next <= until).then_some(When::Frame(next))
                                }
                                _ => None,
                            };
                            self.fire(step.what, now, elapsed, frame);
                            next
                        };
                        if let Some(next) = next {
                            step.when = next;
                            kept.push(step);
                        } else if !due {
                            kept.push(step);
                        }
                    }
                }
            }
            self.pending = kept;
        }
        motion
    }

    fn fire(&mut self, what: What, now: Instant, elapsed: Duration, frame: u64) {
        tracing::debug!(
            "input script: frame {frame}, {:.1} s: {}",
            elapsed.as_secs_f64(),
            what
        );
        match what {
            // A button's latest step decides when it goes up: a release an
            // earlier press left pending is dropped.
            What::Press(bit, held) => {
                self.buttons |= bit;
                self.releases.retain(|&(_, b)| b != bit);
                self.releases.push((now + held, bit));
            }
            What::Down(bit) => {
                self.buttons |= bit;
                self.releases.retain(|&(_, b)| b != bit);
            }
            What::Up(bit) => {
                self.buttons &= !bit;
                self.releases.retain(|&(_, b)| b != bit);
            }
            What::Stick(s, x, y) => self.sticks[s] = (x != 0.0 || y != 0.0).then_some((x, y)),
            What::Trigger(s, v) => self.triggers[s] = (v != 0.0).then_some(v),
            What::KeyPress(vk, held) => {
                if !self.held_keys.contains(&vk) {
                    self.held_keys.push(vk);
                }
                self.key_releases.retain(|&(_, k)| k != vk);
                self.key_releases.push((now + held, vk));
            }
            What::KeyDown(vk) => {
                if !self.held_keys.contains(&vk) {
                    self.held_keys.push(vk);
                }
                self.key_releases.retain(|&(_, k)| k != vk);
            }
            What::KeyUp(vk) => {
                self.held_keys.retain(|&k| k != vk);
                self.key_releases.retain(|&(_, k)| k != vk);
            }
            What::Mouse(dx, dy) => self.mouse.set(dx, dy),
        }
    }

    /// The host pad with the script's state on top.
    fn over(&self, pad: PadState) -> PadState {
        let [(left_x, left_y), (right_x, right_y)] = [
            self.sticks[0].unwrap_or((pad.left_x, pad.left_y)),
            self.sticks[1].unwrap_or((pad.right_x, pad.right_y)),
        ];
        PadState {
            buttons: pad.buttons | self.buttons,
            left_trigger: self.triggers[0].unwrap_or(pad.left_trigger),
            right_trigger: self.triggers[1].unwrap_or(pad.right_trigger),
            left_x,
            left_y,
            right_x,
            right_y,
        }
    }
}

fn duration_from_nanos(n: u128) -> Duration {
    let secs = (n / 1_000_000_000).min(u128::from(u64::MAX)) as u64;
    let nanos = (n % 1_000_000_000) as u32;
    Duration::new(secs, nanos)
}

impl Source for Scripted {
    fn pad(&mut self, slot: usize) -> Option<PadState> {
        let host = self.host.pad(slot);
        if slot != 0 {
            return host;
        }
        self.advance();
        Some(self.over(host.unwrap_or_default()))
    }
    fn keys(&mut self) -> Vec<super::KeyState> {
        let mut keys = self.host.keys();
        if self.held_keys.is_empty() {
            return keys;
        }
        // The script wins on a key both hold, and its keys stay while the
        // host's window lacks focus (the host returns none then).
        keys.retain(|k| !self.held_keys.contains(&k.virtual_key));
        keys.extend(super::key_states(self.held_keys.iter().copied()));
        keys
    }
    fn rumbler(&self) -> super::Rumbler {
        self.host.rumbler()
    }
}

/// When the process was created; the script's seconds count from it.
fn process_start() -> Instant {
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process and four valid out pointers.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    let now = Instant::now();
    // FILETIME: 100 ns units since 1601, 11,644,473,600 s before 1970.
    let created = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    let created = Duration::from_nanos(created.saturating_mul(100));
    let since_1601 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        + Duration::from_secs(11_644_473_600);
    let start = since_1601
        .checked_sub(created)
        .filter(|_| ok != 0 && created != Duration::ZERO)
        .and_then(|age| now.checked_sub(age));
    match start {
        Some(start) => start,
        None => {
            tracing::warn!("input script: no process start time; seconds count from now");
            now
        }
    }
}

/// The host's input, with the script `LARP_INPUT_SCRIPT` names played on
/// slot 0; the host's alone when it is unset, unreadable or has a bad line.
pub(super) fn wrap(host: Box<dyn Source>) -> Box<dyn Source> {
    let Some(path) = std::env::var_os("LARP_INPUT_SCRIPT").filter(|p| !p.is_empty()) else {
        return host;
    };
    let path = std::path::PathBuf::from(path);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) => {
            tracing::warn!(path = %path.display(), %e, "input script: not read, none is played");
            return host;
        }
    };
    match parse(&text) {
        Ok(steps) => {
            let started = process_start();
            tracing::info!(
                path = %path.display(),
                steps = steps.len(),
                process_age_s = format_args!("{:.1}", started.elapsed().as_secs_f64()),
                "input script: played on pad slot 0, which is connected from now on"
            );
            Box::new(Scripted {
                host,
                started,
                last_poll: started,
                pending: steps,
                buttons: 0,
                releases: Vec::new(),
                held_keys: Vec::new(),
                key_releases: Vec::new(),
                sticks: [None; 2],
                triggers: [None; 2],
                mouse: MouseTurn::default(),
            })
        }
        Err((line, e)) => {
            tracing::warn!(path = %path.display(), line, "input script: refused, none is played: {e}");
            host
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoPad;

    impl Source for NoPad {
        fn pad(&mut self, _: usize) -> Option<PadState> {
            None
        }
        fn keys(&mut self) -> Vec<super::super::KeyState> {
            Vec::new()
        }
        fn rumbler(&self) -> super::super::Rumbler {
            Box::new(|_, _, _| {})
        }
    }

    struct HostKeys(Vec<super::super::KeyState>);

    impl Source for HostKeys {
        fn pad(&mut self, _: usize) -> Option<PadState> {
            None
        }
        fn keys(&mut self) -> Vec<super::super::KeyState> {
            self.0.clone()
        }
        fn rumbler(&self) -> super::super::Rumbler {
            Box::new(|_, _, _| {})
        }
    }

    fn scripted_at(text: &str, started: Instant) -> Scripted {
        Scripted {
            host: Box::new(NoPad),
            started,
            last_poll: started,
            pending: parse(text).unwrap(),
            buttons: 0,
            releases: Vec::new(),
            held_keys: Vec::new(),
            key_releases: Vec::new(),
            sticks: [None; 2],
            triggers: [None; 2],
            mouse: MouseTurn::default(),
        }
    }

    fn scripted(text: &str) -> Scripted {
        scripted_at(text, Instant::now())
    }

    #[test]
    fn a_held_button_outlasts_an_earlier_press_of_it() {
        // `down` holds the button until an `up`: the release a `press` of the
        // same button left pending must not let it go.
        let mut s = scripted("0s press A 1\n0s down A\n");
        s.advance();
        std::thread::sleep(Duration::from_millis(20));
        s.advance();
        assert_eq!(s.buttons & A, A);

        // A second press holds the button for its own time from when it is made.
        let mut s = scripted("0s press B 1\n0s press B 10000\n");
        s.advance();
        std::thread::sleep(Duration::from_millis(20));
        s.advance();
        assert_eq!(s.buttons & B, B);
    }

    #[test]
    fn a_repeating_step_fires_at_first_period_and_stops_after_until() {
        let t0 = Instant::now();
        let mut s = scripted_at("1s every 1s until 3s press A 100", t0);
        assert_eq!(s.advance_at(t0 + Duration::from_millis(900), 0, true), None);
        assert_eq!(s.buttons & A, 0);
        s.advance_at(t0 + Duration::from_secs(1), 0, true);
        assert_eq!(s.buttons & A, A);
        s.advance_at(t0 + Duration::from_millis(1200), 0, true);
        assert_eq!(s.buttons & A, 0);
        s.advance_at(t0 + Duration::from_secs(2), 0, true);
        assert_eq!(s.buttons & A, A);
        s.advance_at(t0 + Duration::from_millis(2200), 0, true);
        assert_eq!(s.buttons & A, 0);
        s.advance_at(t0 + Duration::from_secs(3), 0, true);
        assert_eq!(s.buttons & A, A);
        s.advance_at(t0 + Duration::from_millis(3200), 0, true);
        assert_eq!(s.buttons & A, 0);
        s.advance_at(t0 + Duration::from_secs(4), 0, true);
        assert_eq!(s.buttons & A, 0);
    }

    #[test]
    fn a_repeating_key_step_fires_in_frames() {
        let t0 = Instant::now();
        let mut s = scripted_at("f10 every f10 until f20 key down X", t0);
        s.advance_at(t0, 9, true);
        assert!(s.held_keys.is_empty());
        s.advance_at(t0, 10, true);
        assert_eq!(s.held_keys, [b'X']);
        assert!(!s.pending.is_empty());
        s.advance_at(t0, 20, true);
        assert_eq!(s.held_keys, [b'X']);
        assert!(s.pending.is_empty(), "the step stops after its until frame");
    }

    #[test]
    fn key_steps_hold_release_and_merge_with_script_winning() {
        let t0 = Instant::now();
        let mut s = scripted_at("0s key down X\n0s key press A 10000", t0);
        let host_x = super::super::KeyState {
            scan_code: 111,
            code_point: 7,
            virtual_key: b'X',
            dead_key: true,
        };
        let host_b = super::super::KeyState {
            scan_code: 222,
            code_point: 0,
            virtual_key: b'B',
            dead_key: false,
        };
        s.host = Box::new(HostKeys(vec![host_x, host_b]));
        s.advance_at(t0, 0, true);
        let keys = s.keys();
        assert_eq!(keys.len(), 3);
        assert!(keys.iter().any(|k| k.virtual_key == b'B' && k.scan_code == 222));
        assert!(keys.iter().any(|k| k.virtual_key == b'A'));
        let xs: Vec<_> = keys.iter().filter(|k| k.virtual_key == b'X').collect();
        assert_eq!(xs.len(), 1, "one X, not the host's and the script's");
        let script_x = super::super::key_states([b'X'].into_iter()).remove(0);
        assert_eq!(*xs[0], script_x, "the script's key wins on a conflict");

        // key up lets it go; a press releases on its own.
        let mut s = scripted_at("0s key down X\n1s key up X", t0);
        s.advance_at(t0, 0, true);
        assert_eq!(s.keys().len(), 1);
        s.advance_at(t0 + Duration::from_secs(1), 0, true);
        assert!(s.keys().is_empty());

        let mut s = scripted_at("0s key press A 100", t0);
        s.advance_at(t0, 0, true);
        assert_eq!(s.keys().len(), 1);
        s.advance_at(t0 + Duration::from_millis(150), 0, true);
        assert!(s.keys().is_empty());
    }

    #[test]
    fn mouse_turn_rate_accrues_fractionally_and_only_while_camera_is_live() {
        let mut m = MouseTurn::default();
        m.set(4.0, -4.0);
        // 100 ms at 4 counts/s is 0.4 counts each: two polls stay under one
        // count, the third carries 1.2 -> 1 and keeps 0.2 for the next poll.
        assert_eq!(m.step(Duration::from_millis(100), true), None);
        assert_eq!(m.step(Duration::from_millis(100), true), None);
        assert_eq!(m.step(Duration::from_millis(100), true), Some((1, -1)));
        // Menus, wheels: not live, nothing accrues.
        assert_eq!(m.step(Duration::from_millis(100), false), None);
        assert_eq!(m.step(Duration::from_millis(100), true), None);
        assert_eq!(m.step(Duration::from_millis(100), true), Some((1, -1)));
        // The per-poll cap: 125 ms at 8 counts/s is capped to 100 ms (0.8
        // counts), not the uncapped 1 count.
        let mut capped = MouseTurn::default();
        capped.set(8.0, -4.0);
        assert_eq!(capped.step(Duration::from_millis(125), true), None);
        assert_eq!(capped.step(Duration::from_millis(125), true), Some((1, 0)));
        // A long gap while live is capped at 100 ms a poll: 30 s at 100
        // counts/s turns 10 counts, not 3000.
        let mut stalled = MouseTurn::default();
        stalled.set(100.0, -50.0);
        assert_eq!(stalled.step(Duration::from_secs(30), true), Some((10, -5)));
        // 0 0 stops and hands the camera back.
        m.set(0.0, 0.0);
        assert!(!m.active());
        assert_eq!(m.step(Duration::from_secs(1), true), None);
    }

    #[test]
    fn mouse_steps_set_the_rate_and_hand_back_on_zero() {
        let t0 = Instant::now();
        let mut s = scripted_at("0s mouse 8 -4\n1s mouse 0 0", t0);
        // The first poll sets the rate; it turns from the next poll on.
        assert_eq!(s.advance_at(t0, 0, true), None);
        // 125 ms since the last poll is capped to 100 ms: 8/s turns 0.8, still
        // under one count (uncapped would be 1).
        assert_eq!(
            s.advance_at(t0 + Duration::from_millis(125), 0, true),
            None
        );
        // Another capped poll carries 1.6 counts -> 1, keeping 0.6 on x.
        assert_eq!(
            s.advance_at(t0 + Duration::from_millis(250), 0, true),
            Some((1, 0))
        );
        // Not live: elapsed time is still consumed, no counts accrue.
        assert_eq!(
            s.advance_at(t0 + Duration::from_millis(375), 0, false),
            None
        );
        // At 1 s the poll turns the capped interval before the 0 0 step fires:
        // 0.6 + 0.8 = 1.4 -> 1 on x, -0.8 + -0.4 = -1.2 -> -1 on y.
        assert_eq!(
            s.advance_at(t0 + Duration::from_secs(1), 0, true),
            Some((1, -1))
        );
        assert!(!s.mouse.active());
        assert_eq!(
            s.advance_at(t0 + Duration::from_millis(1125), 0, true),
            None
        );
    }
}
