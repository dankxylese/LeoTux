//! The card's memory as one budget for the whole layer: what the system
//! allows, what the layer aims to stay under, and what each pool may be
//! asked to give up for it.
//!
//! The system accounts a budget of the card's own memory to the process and
//! does not refuse what goes past it: it moves the excess to the PC's
//! memory, the card then reads it from there, and frames take seconds until
//! the device is removed (two release runs on a card with a budget of
//! 7.1 GB, as a Series S: 11.8 and 13.6 GB in use at the removal). Nothing
//! of the title's sizes itself by the host's card (its budgets are constants
//! by console), so the bound is the layer's to keep. `crate::hostmem` is
//! the account of what each pool holds; this module is what is done with it.
//!
//! **The figures.** The system's budget and use ([`figures`]) are asked once
//! a frame and held: every reader in a frame goes by the same figures, and
//! a copy made on a title thread costs no call into the system. The launch
//! may name a lower budget (`larp run --card-budget`, [`ask`]): for a
//! card other programs share, and for a run on a large card that is to
//! behave as a small one.
//!
//! **The target** is the budget less a margin ([`Figures::target`]): the
//! system's budget moves by hundreds of MB while a title runs, and what no
//! pool names (the runtime's and the driver's own) grows with it. The layer
//! aims to keep the use at or under the target.
//!
//! **The classes.** A pool is of one class ([`Class`]), which says what is
//! done with it when the use nears the target, in this order:
//! - a cache is dropped (the kept mip textures, `crate::mips` `Store::trim`;
//!   free space of the layer's heaps);
//! - what can be placed in the PC's memory instead is placed there
//!   ([`may_place`], asked when a copy is made);
//! - the title's own demand is left to the title, which bounds it by its
//!   stream budget: that budget stepped down while the world ran had the
//!   title retry refused loads tens of thousands of times a frame and shed
//!   slowly, so nothing here moves it; the player can ask for coarser
//!   streamed textures (the texture detail, [`ask_texture_drop`]), which the
//!   title then streams by its own level choice;
//! - the rest is required and is never refused.
//!
//! What was given up is counted in every build and said with the account's
//! line ([`line`]).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::hostmem::Pool;

/// What may be done with a pool's memory when the use nears the target
/// (module comment), in the order it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    /// Held to save work, made again from what the title or the layer still
    /// has: dropped first.
    Cache = 0,
    /// On the card for speed, with a variant in the PC's memory.
    Placeable,
    /// What the title streams, bounded by its own stream budget.
    TitleDemand,
    /// What the title's frame cannot do without.
    Required,
}

/// Every class, in [`Class`]'s order, with its name in the line.
pub(crate) const CLASSES: [(Class, &str); 4] = [
    (Class::Cache, "cache"),
    (Class::Placeable, "placeable"),
    (Class::TitleDemand, "the title's streaming"),
    (Class::Required, "required"),
];

/// The class of `pool`'s memory on the card. The streamed textures are two
/// classes in one pool: the kept ones are a cache, counted apart by the
/// caller (`crate::mips::kept_bytes`).
pub(crate) fn class(pool: Pool) -> Class {
    match pool {
        Pool::Streamed | Pool::Geometry => Class::TitleDemand,
        Pool::Copies | Pool::Bind => Class::Placeable,
        Pool::Textures
        | Pool::FedHeap
        | Pool::RayTracing
        | Pool::FrameGen
        | Pool::Sharpen
        | Pool::Upload
        | Pool::ReadBack
        | Pool::Diagnostics
        | Pool::AliasPool => Class::Required,
    }
}

/// The budget the launch asked for, in bytes; 0: the system's.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The launch names a budget of the card's memory (`larp run
/// --card-budget`), in bytes: it takes the place of the system's where it
/// is lower. Call before the title runs.
pub fn ask(budget: Option<u64>) {
    ASKED.store(budget.unwrap_or(0), Relaxed);
    if let Some(b) = budget {
        tracing::info!("card memory: budget {} MB (--card-budget); the lower of it and the system's holds", b >> 20);
    }
}

/// The card's memory as the layer goes by it, in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Figures {
    /// The budget: the system's, or the launch's where that is lower.
    pub(crate) budget: u64,
    /// The system's own budget.
    pub(crate) system: u64,
    /// The card's own memory in use, by the system's count.
    pub(crate) used: u64,
}

impl Figures {
    /// What the layer aims to stay under: the budget less a sixteenth of
    /// it, at least [`MARGIN_LEAST`].
    pub(crate) fn target(&self) -> u64 {
        self.budget.saturating_sub((self.budget / 16).max(MARGIN_LEAST))
    }

    /// The free space the streamed textures' heaps are held at while the
    /// use is near the target (`crate::mips` `Store::trim`): what the
    /// textures of the next frames take with no heap made. A sixteenth of
    /// the budget, between [`RESERVE_LEAST`] and [`RESERVE_MOST`].
    pub(crate) fn reserve(&self) -> u64 {
        (self.budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST)
    }
}

/// The least margin between the budget and the target.
const MARGIN_LEAST: u64 = 256 << 20;
/// The bounds of [`Figures::reserve`].
const RESERVE_LEAST: u64 = 256 << 20;
const RESERVE_MOST: u64 = 1 << 30;

/// How long figures are held when no frame begins (a load).
const HELD: Duration = Duration::from_millis(50);

/// The last look at the system: the frame and the time of it, what it
/// gave, and the bytes of the streamed textures' heaps then.
struct Look {
    frame: u64,
    at: Option<Instant>,
    figures: Option<Figures>,
    heaps: u64,
}

static LOOK: Mutex<Look> = Mutex::new(Look { frame: 0, at: None, figures: None, heaps: 0 });

/// The figures of this frame and the streamed textures' heaps' bytes at the
/// look that gave them; the system is asked at the first call of a frame
/// (and after [`HELD`] where none begins). `None`: the system reports none,
/// or no host is made yet (the frame line's telemetry asks too, and must
/// not make one).
fn look() -> (Option<Figures>, u64) {
    // Before the look is kept: a later caller with a host gets its own.
    let Some(host) = crate::host::host_if_initialized() else {
        return (None, 0);
    };
    let frame = crate::frame::current();
    let mut l = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at.is_some_and(|at| l.frame == frame && at.elapsed() < HELD) {
        return (l.figures, l.heaps);
    }
    let asked = ASKED.load(Relaxed);
    l.figures = host.video_memory().map(|[system, used, ..]| Figures {
        budget: if asked == 0 { system } else { system.min(asked) },
        system,
        used,
    });
    l.heaps = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps);
    PLACED_SINCE.store(0, Relaxed);
    (l.frame, l.at) = (frame, Some(Instant::now()));
    add(LOOKS, 1);
    if l.figures.is_some_and(|f| f.used > f.target()) {
        add(LOOKS_OVER, 1);
    }
    (l.figures, l.heaps)
}

/// The card's memory as the layer goes by it this frame; `None`: the
/// system reports no figures.
pub(crate) fn figures() -> Option<Figures> {
    look().0
}

/// The texture detail the player asked for (`larp_game` `settings.rs`
/// `Target::TextureDetail`): how many levels below the title's choice every
/// streamed texture is asked for, 0 to 2. The title's own band choice is
/// replaced whole by one that takes this many bands off its answer
/// (`apps/larp` `hooks.rs` `stream_band`); the title then drops the
/// levels through its own jobs and sets its own views. Textures loaded
/// whole with their resource have no bands and keep every level.
static TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

/// Whether the title's band choice is the layer's (`stream_band` placed).
static TEXTURE_DROP_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player's texture detail: `levels` below the title's choice.
pub fn ask_texture_drop(levels: u32) {
    let levels = levels.min(MOST_TEXTURE_DROP);
    if TEXTURE_DROP.swap(u64::from(levels), Relaxed) != u64::from(levels) {
        tracing::info!("card memory: streamed textures {levels} levels below the title's choice");
    }
}

/// The most levels [`ask_texture_drop`] takes: the bands are four, and the
/// coarsest stays.
const MOST_TEXTURE_DROP: u32 = 2;

/// The levels below the title's choice; read at every band the title
/// chooses.
pub fn texture_drop() -> u32 {
    TEXTURE_DROP.load(Relaxed) as u32
}

/// The title's band choice is the layer's: [`ask_texture_drop`] reaches it.
pub fn texture_drop_placed() {
    TEXTURE_DROP_PLACED.store(true, Relaxed);
}

/// The texture detail's line for the menu: empty when it takes effect.
pub fn texture_drop_status() -> String {
    if TEXTURE_DROP_PLACED.load(Relaxed) {
        String::new()
    } else {
        larp_core::i18n::text("status.texture_drop_inactive").to_owned()
    }
}

/// Whether the streamed textures' heaps may grow by `bytes`: the use, with
/// what those heaps grew by since the frame's look, stays at or under the
/// target. With no figures, they may.
pub(crate) fn may_grow(bytes: u64) -> bool {
    let (Some(f), at_look) = look() else { return true };
    let grown = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    f.used + grown + bytes <= f.target()
}

/// Whether a copy of title memory of `bytes` may be made in the card's
/// memory instead of the PC's (`crate::shadow`): with it the use stays
/// under four fifths of the budget. Copies are made as the world loads,
/// before its textures and targets are on the card: the fifth is theirs.
/// With no figures, it may. What was allowed since the frame's look is
/// counted with the use: a load makes many copies between two looks.
pub(crate) fn may_place(bytes: u64) -> bool {
    let Some(f) = figures() else { return true };
    reserve_placement(&PLACED_SINCE, f.used, f.budget / 10 * 8, bytes)
}

fn reserve_placement(placed: &AtomicU64, used: u64, limit: u64, bytes: u64) -> bool {
    placed.fetch_update(Relaxed, Relaxed, |current| {
        let next = current.checked_add(bytes)?;
        (next <= limit.checked_sub(used)?).then_some(next)
    }).is_ok()
}

/// Whether the host copies of the title's alias pool share memory as the
/// title's resources share pages (`crate::poolheap`): on a card whose
/// budget is under [`SHARE_UNDER`]. Sharing saves memory and nothing else,
/// so a card with room keeps a host copy of its own for each resource.
/// `LARP_ALIAS_SHARE=1` or `0` (also `true`/`on`/`yes` or `false`/`off`/`no`)
/// says it for the run, whatever the card.
pub(crate) fn share_pool() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> =
        std::sync::LazyLock::new(|| parse_alias_share_override(std::env::var_os("LARP_ALIAS_SHARE").as_deref()));
    // By the first figures there are, and then for the run: the budget
    // moves while the title runs, and a pool laid out is not taken apart.
    static BY_BUDGET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // The word's, whatever the card; else the budget's, once the system
    // reports one.
    let rule = Rule::of(*ASKED);
    match rule {
        // The word decides: the figures are not asked.
        Rule::Word(share) => share,
        Rule::Budget => match BY_BUDGET.get() {
            Some(&share) => share,
            // No figures yet: no, and the next call asks again.
            None => figures().is_some_and(|f| *BY_BUDGET.get_or_init(|| rule.decide(Some(f.budget)))),
        },
    }
}

/// The alias pool's rule for the run ([`share_pool`]): the run's own word
/// for it, or the card's budget where the run gave none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// `LARP_ALIAS_SHARE` said it, whatever the card: `1`/`on`/`true`/`yes`
    /// share, `0`/`off`/`false`/`no` do not.
    Word(bool),
    /// No word: unset, blank, or none of the eight, which warns and gives
    /// none (`larp_core::switch::word_in`). The budget decides
    /// ([`share_by_budget`]).
    Budget,
}

impl Rule {
    /// The rule `word` gives; `None`: the automatic one.
    fn of(word: Option<bool>) -> Self {
        word.map_or(Rule::Budget, Rule::Word)
    }

    /// What the rule says with `budget`; `None` (the system reports no
    /// figures yet) says no — a card is not shared before one is seen.
    fn decide(self, budget: Option<u64>) -> bool {
        match self {
            Rule::Word(share) => share,
            Rule::Budget => budget.is_some_and(share_by_budget),
        }
    }
}

/// Whether the host copies share at `budget` bytes: strictly under
/// [`SHARE_UNDER`], so a card whose budget is exactly it keeps a host copy
/// of its own for each resource. The budget is the system's DXGI local
/// budget, or a lower `--card-budget`, which is how a large card is run as
/// a small one.
fn share_by_budget(budget: u64) -> bool {
    budget < SHARE_UNDER
}

/// Parses `LARP_ALIAS_SHARE` using the shared switch words (case-insensitive,
/// surrounding whitespace ignored). Blank or unrecognised values return `None`
/// so the automatic `< 10 GiB` budget rule applies.
fn parse_alias_share_override(value: Option<&std::ffi::OsStr>) -> Option<bool> {
    match larp_core::switch::word_in("LARP_ALIAS_SHARE", value, &["1", "true", "on", "yes", "0", "false", "off", "no"]) {
        Some("1" | "true" | "on" | "yes") => Some(true),
        Some("0" | "false" | "off" | "no") => Some(false),
        _ => None,
    }
}

/// The budget under which the alias pool's host copies share memory
/// ([`share_by_budget`]): as a Series S, with a host copy each, the layer
/// held 9.4 to 9.7 GB on the card. (The system's budget is under the card's
/// size — a card of 10 GB has about 9 — and `--card-budget` sets it lower
/// still, so a large card run as a small one shares too.)
const SHARE_UNDER: u64 = 10 << 30;

/// The bytes [`may_place`] allowed since the last look at the system.
static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

// What was given up and what went past the target, since the last line.
const LOOKS: usize = 0;
const LOOKS_OVER: usize = 1;
/// Kept textures dropped for the target, and their bytes.
pub(crate) const KEPT_DROPPED: usize = 2;
pub(crate) const KEPT_DROPPED_BYTES: usize = 3;
/// Textures placed in a heap made past the target (no room in the heaps
/// there were), and textures larger than a heap, given one of their own.
pub(crate) const PAST_TARGET: usize = 4;
pub(crate) const OWN_HEAP: usize = 5;
/// Streamed textures placed; those of them placed on 4 KiB, and the bytes
/// that took less than the default alignment would have
/// (`crate::texheap`).
pub(crate) const PLACED: usize = 6;
pub(crate) const PLACED_SMALL: usize = 7;
pub(crate) const PLACED_SMALL_SAVED: usize = 8;
const COUNTS: usize = 9;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Counts `n` of `what` (one of the constants above).
pub(crate) fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
}

/// The budget's part of the account's line (`crate::hostmem` `line`), with
/// `kept` bytes of kept textures and the account `a`; the counts are since
/// the last call.
pub(crate) fn line(a: &crate::hostmem::Account, kept: u64) -> String {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else {
        return "; the card's budget: the system reports no figures, so nothing is bounded".to_owned();
    };
    let mut by = [0u64; CLASSES.len()];
    for (pool, bytes) in a.largest(crate::hostmem::Place::Card) {
        by[class(pool) as usize] += bytes;
    }
    // The kept textures are the streamed pool's cache; the heaps' free
    // space is nobody's.
    let kept = kept.min(by[Class::TitleDemand as usize]);
    by[Class::TitleDemand as usize] -= kept;
    by[Class::Cache as usize] += kept + a.free[crate::hostmem::Place::Card as usize];
    let named: u64 = by.iter().sum();
    by[Class::Required as usize] += f.used.saturating_sub(named);
    let classes = CLASSES.iter().map(|&(class, name)| format!("{name} {}", mb(by[class as usize]))).collect::<Vec<_>>().join(", ");
    let heaps = crate::texheap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        format!(
            "; the streamed textures' heaps: {blocks} of {} MB, {} MB in heaps of one texture",
            mb(crate::texheap::BLOCK),
            mb(all.saturating_sub(pooled))
        )
    });
    format!(
        "; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB, {} MB less than at 64 KiB",
        mb(f.target()),
        mb(f.budget),
        if f.budget < f.system { " (--card-budget)" } else { "" },
        if f.used > f.target() { "over" } else { "under" },
        mb(f.used.abs_diff(f.target())),
        c[LOOKS_OVER],
        c[LOOKS],
        c[KEPT_DROPPED],
        mb(c[KEPT_DROPPED_BYTES]),
        c[PAST_TARGET],
        c[OWN_HEAP],
        c[PLACED],
        c[PLACED_SMALL],
        mb(c[PLACED_SMALL_SAVED]),
    )
}

#[cfg(test)]
mod placement_budget_tests {
    use super::*;

    #[test]
    fn only_one_racing_request_can_take_the_last_bytes() {
        let placed = AtomicU64::new(0);
        let barrier = std::sync::Barrier::new(8);
        let winners = std::thread::scope(|s| {
            let workers: Vec<_> = (0..8).map(|_| s.spawn(|| {
                barrier.wait();
                reserve_placement(&placed, 16, 24, 8)
            })).collect();
            workers.into_iter().map(|w| usize::from(w.join().unwrap())).sum::<usize>()
        });
        assert_eq!(winners, 1);
        assert_eq!(placed.load(Relaxed), 8);
        assert!(!reserve_placement(&placed, 25, 24, 0));
        assert!(!reserve_placement(&placed, 0, u64::MAX, u64::MAX));
        assert_eq!(placed.load(Relaxed), 8);
    }

    /// A fan of threads at the last bytes: the room there was is granted whole
    /// and not once more. A counter read then added (the code before
    /// [`reserve_placement`]) lets every thread pass and over-reserves; a
    /// reservation that admits one thread only under-reserves. The sum names
    /// both defects, and the bytes are counted, not held, so the fan costs
    /// nothing on a 31 GB host.
    #[test]
    fn threads_racing_for_the_last_bytes_take_exactly_what_fits() {
        let placed = AtomicU64::new(0);
        let (used, limit, bytes) = (64u64 << 20, 128u64 << 20, 8u64 << 20);
        let barrier = std::sync::Barrier::new(16);
        let taken: u64 = std::thread::scope(|s| {
            let workers: Vec<_> = (0..16).map(|_| s.spawn(|| {
                barrier.wait();
                let won = reserve_placement(&placed, used, limit, bytes);
                // Read after its own try: what was reserved, by any thread,
                // never passes the room there was.
                let after = placed.load(Relaxed);
                assert!(
                    used + after <= limit,
                    "{after} B reserved of the {} B there was",
                    limit - used
                );
                u64::from(won) * bytes
            })).collect();
            workers.into_iter().map(|w| w.join().unwrap()).sum()
        });
        assert_eq!(taken, limit - used);
        assert_eq!(placed.load(Relaxed), limit - used);
    }

    /// Reservations repeated until refused stop at the room there was, with
    /// less than one request left: the account is exact, not merely bounded.
    #[test]
    fn repeated_reservations_stop_at_the_room_there_was() {
        let placed = AtomicU64::new(0);
        let (used, limit, bytes) = (0u64, 100u64 << 20, 8u64 << 20);
        let barrier = std::sync::Barrier::new(4);
        let taken: u64 = std::thread::scope(|s| {
            let workers: Vec<_> = (0..4).map(|_| s.spawn(|| {
                barrier.wait();
                let mut mine = 0u64;
                while reserve_placement(&placed, used, limit, bytes) {
                    mine += bytes;
                }
                mine
            })).collect();
            workers.into_iter().map(|w| w.join().unwrap()).sum()
        });
        // Twelve requests of 8 MiB fit in 100 MiB; the last 4 MiB is no
        // whole one.
        assert_eq!(taken, 96u64 << 20);
        assert_eq!(placed.load(Relaxed), taken);
        assert!(limit - taken < bytes);
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn alias_share_override_accepts_switch_words_and_whitespace() {
        for on in ["1", "true", "TRUE", "on", " yes ", " 1 "] {
            assert_eq!(parse_alias_share_override(Some(OsStr::new(on))), Some(true), "{on:?}");
        }
        for off in ["0", "false", "FALSE", "off", " no ", " 0 "] {
            assert_eq!(parse_alias_share_override(Some(OsStr::new(off))), Some(false), "{off:?}");
        }
        for auto in [None, Some(""), Some("   "), Some("auto"), Some("maybe")] {
            assert_eq!(parse_alias_share_override(auto.map(OsStr::new)), None, "{auto:?}");
        }
    }

    /// Sharing starts strictly under the ten GiB the docs name, and the
    /// figure is that absolute one. Kills `<` → `<=` in [`share_by_budget`]
    /// (the exactly-the-threshold case), `<` → `>`/`>=` (the zero and
    /// `u64::MAX` cases), and a [`SHARE_UNDER`] drifted off the documented
    /// ten GiB (the absolute assertion, which no in-term boundary covers).
    #[test]
    fn sharing_by_budget_ends_at_ten_gib_and_is_strictly_under_it() {
        const TEN_GIB: u64 = 10 << 30;
        assert_eq!(SHARE_UNDER, TEN_GIB, "the ten GiB `environment-variables.md` names");
        assert!(!share_by_budget(TEN_GIB), "exactly the threshold keeps a copy of its own");
        assert!(share_by_budget(TEN_GIB - 1));
        assert!(!share_by_budget(TEN_GIB + 1));
        assert!(share_by_budget(0), "a budget of nothing shares every copy it can");
        assert!(!share_by_budget(u64::MAX));
    }

    /// The run's word is the share, whatever the card: `1` on a 16 EiB
    /// budget shares, `0` on an empty one does not. Kills [`Rule::of`]
    /// sending `Some(_)` to `Budget` (both directions), and a
    /// [`Rule::decide`] that reads the budget before the word.
    #[test]
    fn the_runs_word_decides_the_share_whatever_the_card() {
        assert!(Rule::of(Some(true)).decide(Some(u64::MAX)), "`1` on a huge budget");
        assert!(Rule::of(Some(true)).decide(None), "`1` before the figures");
        assert!(!Rule::of(Some(false)).decide(Some(0)), "`0` on a tiny budget");
        assert!(!Rule::of(Some(false)).decide(None), "`0` before the figures");
    }

    /// No word: the budget's rule, and no figures yet is "no", not "yes".
    /// Kills an automatic rule that reads the missing budget as a share
    /// (`is_some_and` -> `map_or(true, ..)`) and one that inverts the
    /// budget's answer.
    #[test]
    fn the_automatic_rule_follows_the_budget_and_says_no_without_figures() {
        assert!(!Rule::of(None).decide(None), "no word, no figures: no share");
        assert!(Rule::of(None).decide(Some(0)));
        assert!(!Rule::of(None).decide(Some(u64::MAX)));
    }

    /// `auto` is none of the eight words, so it gives no word (and warns,
    /// `word_in`) and the rule stays automatic — the docs' "unset or blank
    /// is the automatic rule", as code. Kills a reader that takes an
    /// unknown or blank value as `Some(_)`.
    #[test]
    fn auto_is_no_word_and_leaves_the_rule_automatic() {
        for auto in [None, Some(""), Some("   "), Some("auto"), Some("maybe")] {
            assert_eq!(Rule::of(parse_alias_share_override(auto.map(OsStr::new))), Rule::Budget, "{auto:?}");
        }
        assert!(Rule::of(parse_alias_share_override(Some(OsStr::new("auto")))).decide(Some(0)), "an 8 GiB card shares");
    }

    /// What [`share_decision`] answers for a card's budget.
    fn shares(asked: Option<bool>, budget: Option<u64>, wine: bool) -> Option<bool> {
        share_decision(asked, budget, wine).map(|d| d.share)
    }

    /// The threshold is the card's budget against the host's line: 16 GiB
    /// under Wine, 10 GiB natively, and strictly under it shares. The two
    /// absolute asserts are the figures `environment-variables.md` names, so
    /// a threshold drifted off one fails here whatever the comparisons do.
    #[test]
    fn alias_pool_shares_below_16_gib_under_wine_and_below_10_gib_natively() {
        let gib = |n: u64| n << 30;
        assert_eq!(share_under(true), 16 << 30, "the sixteen GiB the docs name for Wine/Proton");
        assert_eq!(share_under(false), 10 << 30, "the ten GiB they name for native Windows");
        // Wine: a 12 GiB card (a budget near 10.3 GB, then a full 12) shares.
        assert_eq!(shares(None, Some(gib(10) + (300 << 20)), true), Some(true));
        assert_eq!(shares(None, Some(gib(12)), true), Some(true));
        assert_eq!(shares(None, Some(gib(16) - 1), true), Some(true));
        // Wine: this box's card, 15.15 GB, and a 16 GB card's budget, which
        // is under its size (about 15.5 GiB): both share.
        assert_eq!(shares(None, Some(15_150_000_000), true), Some(true), "a 15.15 GB budget");
        assert_eq!(shares(None, Some(gib(15) + (512 << 20)), true), Some(true), "a 16 GB card's budget");
        // Wine: a budget of 16 GiB, exactly the line, and larger (a 24 GB
        // card) keep a host copy of their own for each resource.
        assert_eq!(shares(None, Some(gib(16)), true), Some(false), "exactly the Wine threshold");
        assert_eq!(shares(None, Some(gib(24)), true), Some(false));
        // Native: unchanged. 12 GiB does not share; the 10 GiB line is as it
        // was, and strict.
        assert_eq!(shares(None, Some(gib(12)), false), Some(false));
        assert_eq!(shares(None, Some(gib(10)), false), Some(false), "exactly the native threshold");
        assert_eq!(shares(None, Some(gib(10) - 1), false), Some(true));
        assert_eq!(shares(None, Some(gib(8)), false), Some(true));
        // No figures and nothing above them to go by: undecided, so the
        // caller says no and asks again (a card is not shared before one is
        // seen).
        assert_eq!(shares(None, None, true), None);
        assert_eq!(shares(None, None, false), None);
    }

    /// The run's word is the share, whatever the card and whichever host:
    /// `1` on a 16 EiB budget shares, `0` on an empty one does not. Kills an
    /// override read after the budget (either direction) and an override
    /// whose answer is inverted.
    #[test]
    fn alias_pool_override_wins_both_ways() {
        let gib = |n: u64| n << 30;
        for wine in [false, true] {
            for budget in [None, Some(0), Some(gib(8)), Some(gib(12)), Some(gib(24)), Some(u64::MAX)] {
                assert_eq!(shares(Some(true), budget, wine), Some(true), "{wine} {budget:?}");
                assert_eq!(shares(Some(false), budget, wine), Some(false), "{wine} {budget:?}");
            }
        }
    }

    /// The one line the run reads names the arm that decided it: the word,
    /// or the budget against the threshold in force on this host. Kills a
    /// source that always says one arm, and a budget decision that reports
    /// the other host's threshold.
    #[test]
    fn alias_pool_decision_names_what_decided_it() {
        let gib = |n: u64| n << 30;
        let source = |asked, budget, wine| share_decision(asked, budget, wine).map(|d| d.source);
        assert_eq!(source(Some(true), Some(gib(8)), true), Some(ShareSource::Override));
        assert_eq!(source(Some(false), None, false), Some(ShareSource::Override), "the word, before the figures");
        assert_eq!(
            source(None, Some(gib(12)), true),
            Some(ShareSource::Budget { budget: gib(12), threshold: gib(16) })
        );
        assert_eq!(
            source(None, Some(gib(12)), false),
            Some(ShareSource::Budget { budget: gib(12), threshold: gib(10) })
        );
        assert_eq!(source(None, None, true), None);
    }

    /// No word — unset, blank, or none of the eight — leaves the budget to
    /// decide in both directions, and no figures yet is undecided rather
    /// than a share. Kills a reader that takes a blank or unrecognised value
    /// as the run's word.
    #[test]
    fn alias_share_no_word_leaves_the_budget_to_decide() {
        let gib = |n: u64| n << 30;
        for auto in [None, Some(""), Some("   "), Some("auto"), Some("maybe")] {
            let asked = parse_alias_share_override(auto.map(OsStr::new));
            assert_eq!(asked, None, "{auto:?}");
            assert_eq!(shares(asked, Some(gib(8)), false), Some(true), "a small card shares, {auto:?}");
            assert_eq!(shares(asked, Some(gib(24)), true), Some(false), "a large one does not, {auto:?}");
            assert_eq!(shares(asked, None, true), None, "{auto:?}");
        }
    }
}
