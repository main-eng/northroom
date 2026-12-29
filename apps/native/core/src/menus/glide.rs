//! How the handle of a slid row (`menus::Slide`) moves along its scale, and what drifts in the part
//! behind it: the petals, rain, snow, embers or specks of the theme's own scene
//! (`skin::scene::Falls`), more of them and faster the further it is slid. A shell calls `tick` once
//! a frame and draws what the rest says; nothing here knows a colour or a window.

use crate::skin::scene::Falls;
use std::f64::consts::TAU;

/// The spring that takes the handle to its step, and the stiffer one that keeps it under the
/// pointer: how hard each pulls, and how much it holds back.
const TO_STEP: (f64, f64) = (520.0, 30.0);
const TO_POINTER: (f64, f64) = (1400.0, 70.0);
/// The longest a frame counts for, in seconds, and the parts each is reckoned in.
const LONGEST: f64 = 0.033;
const PARTS: usize = 4;
/// How far past its first and last step the spring may take the handle, in steps.
const PAST: f64 = 0.06;
/// How long the name of a step takes to roll into place, and how far it comes, in points.
const ROLLS: f64 = 0.18;
const ROLLED: f64 = 14.0;
/// How long what the last step throws out lasts, and how many pieces there are.
const BURSTS: f64 = 0.66;
const SPARKS: usize = 26;
/// The most that drifts at once.
const MOST: usize = 68;
/// From how far along a light passes over the scale, and how long that is, in points.
const SHINES: f64 = 0.3;
pub const SHINE: f64 = 60.0;
/// The time shown while nothing may move: far enough in for the pieces to lie apart.
const STILL: f64 = 2.0;

/// What of a scale may move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    /// The handle, and what drifts behind it.
    All,
    /// The handle, as the person moves it, and nothing by itself.
    Handle,
    /// Nothing: the handle is at once where it is put.
    Nothing,
}

/// The handle of one row's scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Glide {
    steps: usize,
    /// The step it is at or on its way to. `None` while the row is at none (`Slide::at`).
    to: Option<usize>,
    /// Where the pointer holds it, in steps from the first.
    pointer: Option<f64>,
    /// Where it is, in steps from the first, and how fast it goes, in steps a second.
    at: f64,
    speed: f64,
    /// How far it is taken hold of, 0 to 1.
    held: f64,
    /// How much of the swell of being passed each step still has, 0 to 1.
    passed: Vec<f64>,
    /// When the step's name began to roll in, and from which side: 1 from below, -1 from above.
    rolls: Option<(f64, f64)>,
    /// When the last step was come to.
    burst: Option<f64>,
    /// How far what drifts has gone, in seconds at a pace of 1, and the time shown.
    flow: f64,
    seconds: f64,
    drifts: bool,
    /// The clock at the last `tick`.
    clock: Option<f64>,
}

/// A piece of what drifts, or of a burst.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Its middle, in points from the scale's top left.
    pub x: f64,
    pub y: f64,
    /// Which size of its kind it is, 0 to 1, and how far round it is turned, in radians.
    pub size: f64,
    pub turn: f64,
    /// 0 to 1.
    pub strength: f64,
}

impl Glide {
    /// The handle of a scale of `steps`, at rest at step `at`.
    pub fn new(steps: usize, at: Option<usize>) -> Self {
        Self {
            steps,
            to: at,
            pointer: None,
            at: at.unwrap_or(0) as f64,
            speed: 0.0,
            held: 0.0,
            passed: vec![0.0; steps],
            rolls: None,
            burst: None,
            flow: STILL,
            seconds: STILL,
            drifts: false,
            clock: None,
        }
    }

    fn last(&self) -> usize {
        self.steps.saturating_sub(1)
    }

    /// It is slid to `step`: the step swells as it is passed, its name rolls in from the side it
    /// lies on, and the last one bursts.
    pub fn goes(&mut self, step: usize) {
        if self.to == Some(step) {
            return;
        }
        match self.to {
            Some(from) => {
                let side = if step > from { 1.0 } else { -1.0 };
                self.rolls = Some((self.seconds, side));
                self.burst = (step == self.last()).then_some(self.seconds);
            }
            // It was nowhere, so it does not come from anywhere.
            None => self.at = step as f64,
        }
        if let Some(passed) = self.passed.get_mut(step) {
            *passed = 1.0;
        }
        self.to = Some(step);
    }

    /// The pointer holds it `along` the scale, a share of the way from the first step to the last;
    /// `None` as it is let go.
    pub fn hold(&mut self, along: Option<f64>) {
        let last = self.last() as f64;
        self.pointer = along.map(|along| along.clamp(0.0, 1.0) * last);
    }

    /// Goes on to `now`, in seconds of any steady clock, as far as it `may` move.
    pub fn tick(&mut self, now: f64, may: Moves) {
        self.drifts = may == Moves::All;
        let since = self.clock.replace(now).map_or(0.0, |last| now - last);
        let goal = self.pointer.or(self.to.map(|to| to as f64));
        let goal = goal.unwrap_or(self.at);
        if may == Moves::Nothing {
            (self.at, self.speed) = (goal, 0.0);
            self.held = f64::from(u8::from(self.pointer.is_some()));
            self.passed.fill(0.0);
            (self.rolls, self.burst) = (None, None);
            return;
        }
        let since = since.clamp(0.0, LONGEST);
        self.spring(goal, since);
        let held = f64::from(u8::from(self.pointer.is_some()));
        self.held += (held - self.held) * (since * 16.0).min(1.0);
        for passed in &mut self.passed {
            *passed *= (-7.0 * since).exp();
        }
        self.seconds += since;
        if self.drifts {
            self.flow += since * (0.45 + 2.1 * self.share());
        }
        let over = |began: f64, lasts: f64| self.seconds - began >= lasts;
        self.rolls = self.rolls.filter(|&(began, _)| !over(began, ROLLS));
        self.burst = self.burst.filter(|&began| !over(began, BURSTS));
    }

    fn spring(&mut self, goal: f64, since: f64) {
        let (pulls, holds) = match self.pointer {
            Some(_) => TO_POINTER,
            None => TO_STEP,
        };
        let part = since / PARTS as f64;
        for _ in 0..PARTS {
            self.speed += ((goal - self.at) * pulls - self.speed * holds) * part;
            self.at += self.speed * part;
        }
        self.at = self.at.clamp(-PAST, self.last() as f64 + PAST);
        // Near enough, it is there, so a scale at rest asks for no more frames.
        if (goal - self.at).abs() < 0.001 && self.speed.abs() < 0.01 {
            (self.at, self.speed) = (goal, 0.0);
        }
    }

    /// Whether it is on its way, so the next frame is due at once.
    pub fn moves(&self) -> bool {
        let goal = self.pointer.or(self.to.map(|to| to as f64));
        let is_there = goal.is_none_or(|goal| goal == self.at) && self.speed == 0.0;
        let is_settling = self.held > 0.01 && self.held < 0.99;
        let swells = self.passed.iter().any(|&passed| passed > 0.02);
        !is_there || is_settling || swells || self.rolls.is_some() || self.burst.is_some()
    }

    /// Whether something in it moves by itself, so it is due again soon: what `falls` in its
    /// theme, else the light that passes over it.
    pub fn drifts(&self, falls: bool) -> bool {
        self.is_on() && self.drifts && (falls || self.share() > SHINES)
    }

    /// Whether it has a handle: not at a step, it has none.
    pub fn is_on(&self) -> bool {
        self.to.is_some()
    }

    /// How far along the scale it is, 0 at the first step and 1 at the last, and by the spring a
    /// little past either.
    pub fn along(&self) -> f64 {
        self.at / self.last().max(1) as f64
    }

    /// The same, held between them.
    pub fn share(&self) -> f64 {
        self.along().clamp(0.0, 1.0)
    }

    /// How near the last step it is, from 0 a step away: how much the scale glows.
    pub fn glow(&self) -> f64 {
        let left = self.last() as f64 - self.at;
        let wavers = 0.82 + 0.18 * (self.seconds * 3.0).sin();
        if self.is_on() {
            (1.0 - left).clamp(0.0, 1.0) * wavers
        } else {
            0.0
        }
    }

    /// How far it is taken hold of, 0 to 1.
    pub fn held(&self) -> f64 {
        self.held
    }

    /// How much longer it is for how fast it goes, 0 to 0.16.
    pub fn stretch(&self) -> f64 {
        (self.speed.abs() * 0.012).min(0.16)
    }

    /// How much of its swell `step` has, 0 to 1.
    pub fn swell(&self, step: usize) -> f64 {
        self.passed.get(step).copied().unwrap_or(0.0)
    }

    /// How far under its place the step's name is, in points, and how much of it shows.
    pub fn roll(&self) -> (f64, f64) {
        self.rolls.map_or((0.0, 1.0), |(began, side)| {
            let gone = ((self.seconds - began) / ROLLS).clamp(0.0, 1.0);
            let left = (1.0 - gone).powi(3);
            (side * ROLLED * left, 1.0 - left)
        })
    }

    /// Where the light that passes over a scale `wide` across begins, which is `SHINE` long, and
    /// how strong it is; `None` near the first step and where nothing drifts. It comes from before
    /// the first step, goes past the last and, after a while, comes again.
    pub fn shine(&self, wide: f64) -> Option<(f64, f64)> {
        const LAPS: f64 = 1.5;
        let gone = (self.flow * 0.23).rem_euclid(LAPS);
        let at = gone * (wide + SHINE + 20.0) - SHINE;
        (self.is_on() && self.drifts && self.share() > SHINES).then_some((at, self.share()))
    }

    /// What drifts of `kind` in a scale of this size, whether or not the handle has come so far.
    pub fn drift(&self, kind: Falls, size: (f64, f64)) -> impl Iterator<Item = Piece> + '_ {
        let share = if kind == Falls::Petals { 0.45 } else { 1.0 };
        let most = (8.0 + self.share() * (MOST - 8) as f64) * share;
        (0..most.round() as usize).map(move |index| self.piece(kind, index, size))
    }

    fn piece(&self, kind: Falls, index: usize, (wide, tall): (f64, f64)) -> Piece {
        let Seed { x, y, size, turn } = Seed::of(index);
        let (flow, now) = (self.flow, self.seconds);
        let plain = 0.55 + 0.35 * size;
        // How far it has gone, across in points and down as a share of the height, and how strong.
        let (across, down, strength) = match kind {
            Falls::Petals => {
                let sways = 0.07 * (now * 1.6 + size * 6.0).sin();
                let falls = 0.07 + 0.08 * size;
                (flow * (16.0 + 16.0 * size), flow * falls + sways, plain)
            }
            Falls::Rain => (-flow * 10.0, flow * (1.5 + 1.3 * size), plain),
            Falls::Snow => {
                let sways = 5.0 * (now + turn).sin();
                (flow * 4.0 + sways, flow * (0.16 + 0.2 * size), plain)
            }
            Falls::Embers => {
                let sways = 4.0 * (now * 2.0 + turn).cos();
                let flickers = 0.95 * (0.65 + 0.35 * (now * 7.0 + turn * 3.0).sin());
                (flow * 9.0 + sways, -flow * (0.25 + 0.4 * size), flickers)
            }
            Falls::Dust => {
                let twinkles = 0.45 + 0.55 * (now * (1.0 + size) + turn).sin().abs();
                (flow * (5.0 + 9.0 * size), 0.0, plain * twinkles)
            }
        };
        // It comes in a little above the scale and leaves a little under it.
        const ROOM: f64 = 1.2;
        Piece {
            x: (x + across / wide.max(1.0)).rem_euclid(1.0) * wide,
            y: (y * ROOM + down).rem_euclid(ROOM) * tall - 0.1 * tall,
            size,
            turn: turn + flow * 0.9,
            strength,
        }
    }

    /// What the last step throws out as the handle comes to it, from the handle's middle.
    pub fn burst(&self) -> impl Iterator<Item = Piece> + '_ {
        let gone = self.burst.map(|began| self.seconds - began);
        gone.into_iter().flat_map(|gone| {
            (0..SPARKS).map(move |index| {
                let seed = Seed::of(index);
                let fast = 40.0 + 90.0 * seed.x;
                // Thrown out, each slows down.
                let far = fast * (1.0 - (-1.8 * gone).exp()) / 1.8;
                let left = (1.0 - gone / BURSTS).clamp(0.0, 1.0);
                // One to each part of the round, so they go every way.
                let way = (index as f64 + seed.y) / SPARKS as f64 * TAU;
                Piece {
                    x: way.cos() * far - 30.0 * gone,
                    y: way.sin() * far * 0.6,
                    size: seed.size,
                    turn: seed.turn + gone * 4.0,
                    strength: left,
                }
            })
        })
    }
}

/// Where a piece begins, and which of its kind it is: each number 0 to 1 but the turn, as if by
/// chance and yet the same each time. In any even spread the pieces come to stand in rows as they
/// drift, each at a pace of its own.
struct Seed {
    x: f64,
    y: f64,
    size: f64,
    turn: f64,
}

impl Seed {
    fn of(index: usize) -> Self {
        let chance = |which: u64| {
            // SplitMix64.
            let mut mixed = (index as u64 * 4 + which + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            f64::from((mixed >> 32) as u32) / f64::from(u32::MAX)
        };
        Self {
            x: chance(0),
            y: chance(1),
            size: chance(2),
            turn: chance(3) * TAU,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Falls; 5] = [
        Falls::Petals,
        Falls::Rain,
        Falls::Snow,
        Falls::Embers,
        Falls::Dust,
    ];

    /// `glide` after `seconds` at 60 frames a second, from the clock at `from`.
    fn after(glide: &mut Glide, from: f64, seconds: f64) -> f64 {
        let frames = (seconds * 60.0).ceil() as usize;
        for frame in 0..=frames {
            glide.tick(from + frame as f64 / 60.0, Moves::All);
        }
        from + frames as f64 / 60.0
    }

    #[test]
    fn it_springs_to_the_step_it_is_slid_to_and_comes_to_rest_there() {
        let mut glide = Glide::new(5, Some(1));
        glide.tick(10.0, Moves::All);
        assert!(!glide.moves(), "at rest it asks for no frame");
        glide.goes(3);
        let now = after(&mut glide, 10.0, 0.05);
        assert!(glide.along() > 0.25 && glide.along() < 0.75 && glide.moves());
        assert!(glide.stretch() > 0.0);
        after(&mut glide, now, 2.0);
        assert_eq!((glide.along(), glide.stretch()), (0.75, 0.0));
        assert!(!glide.moves());
    }

    #[test]
    fn held_it_stays_under_the_pointer_between_the_steps_and_never_leaves_the_scale() {
        let mut glide = Glide::new(5, Some(1));
        glide.goes(2);
        glide.hold(Some(0.6));
        let now = after(&mut glide, 0.0, 1.0);
        assert!((glide.along() - 0.6).abs() < 1e-3 && glide.held() > 0.99);
        glide.hold(Some(7.0));
        glide.goes(4);
        let now = after(&mut glide, now, 1.0);
        assert_eq!(glide.along(), 1.0);
        // Let go, it goes to its step.
        glide.hold(Some(0.9));
        let now = after(&mut glide, now, 0.5);
        glide.hold(None);
        after(&mut glide, now, 2.0);
        assert_eq!(glide.along(), 1.0);
        assert!(glide.held() < 0.01 && !glide.moves());
    }

    #[test]
    fn a_window_drawn_late_or_a_clock_that_jumps_throws_it_nowhere() {
        let mut glide = Glide::new(5, Some(0));
        glide.goes(4);
        for now in [0.0, 90.0, 20.0, 5000.0] {
            glide.tick(now, Moves::All);
            assert!((-0.02..=1.02).contains(&glide.along()), "{}", glide.along());
        }
    }

    #[test]
    fn the_name_rolls_in_from_the_side_the_step_lies_on() {
        let mut glide = Glide::new(5, Some(2));
        assert_eq!(glide.roll(), (0.0, 1.0));
        glide.goes(3);
        assert_eq!(glide.roll(), (14.0, 0.0));
        let now = after(&mut glide, 0.0, 0.5);
        assert_eq!(glide.roll(), (0.0, 1.0));
        glide.goes(1);
        assert_eq!(glide.roll(), (-14.0, 0.0));
        // The step it is at already is no news.
        after(&mut glide, now, 0.5);
        glide.goes(1);
        assert_eq!(glide.roll(), (0.0, 1.0));
    }

    #[test]
    fn only_the_last_step_glows_and_bursts_and_only_as_it_is_come_to() {
        let mut glide = Glide::new(5, Some(4));
        assert_eq!(glide.burst().count(), 0, "it was there as the menu opened");
        assert!(glide.glow() > 0.6);
        glide.goes(3);
        assert_eq!(glide.burst().count(), 0);
        let now = after(&mut glide, 0.0, 2.0);
        assert_eq!(glide.glow(), 0.0);
        glide.goes(4);
        assert_eq!(glide.burst().count(), SPARKS);
        after(&mut glide, now, 1.0);
        assert_eq!(glide.burst().count(), 0);
    }

    #[test]
    fn at_no_step_it_has_no_handle_and_slid_from_there_it_is_at_once_where_it_is_put() {
        let mut glide = Glide::new(4, None);
        glide.tick(0.0, Moves::All);
        assert!(!glide.is_on() && !glide.moves() && glide.glow() == 0.0);
        assert!(!glide.drifts(true) && glide.shine(222.0).is_none());
        glide.goes(3);
        assert!(glide.is_on() && glide.burst().count() == 0);
        assert_eq!((glide.along(), glide.roll()), (1.0, (0.0, 1.0)));
    }

    #[test]
    fn with_nothing_allowed_to_move_it_is_there_at_once_and_what_drifts_stands() {
        let mut glide = Glide::new(5, Some(0));
        glide.tick(0.0, Moves::Nothing);
        glide.goes(4);
        glide.tick(0.01, Moves::Nothing);
        assert_eq!((glide.along(), glide.roll()), (1.0, (0.0, 1.0)));
        assert!(!glide.moves() && glide.burst().count() == 0);
        let pieces = |glide: &Glide| -> Vec<Piece> {
            let size = (222.0, 28.0);
            glide.drift(Falls::Petals, size).collect()
        };
        let before = pieces(&glide);
        glide.tick(9.0, Moves::Nothing);
        assert_eq!(pieces(&glide), before);
        assert!(!glide.drifts(true) && glide.shine(222.0).is_none());
    }

    #[test]
    fn it_is_drawn_again_by_itself_only_while_something_in_it_drifts() {
        let mut glide = Glide::new(5, Some(1));
        glide.tick(0.0, Moves::All);
        assert!(glide.drifts(true));
        assert!(!glide.drifts(false), "no light passes this near the first");
        glide.goes(3);
        glide.tick(0.01, Moves::All);
        let now = after(&mut glide, 0.01, 2.0);
        assert!(glide.drifts(false));
        // In a window that is not in front, or a theme the person holds still, only the hand moves
        // it.
        glide.goes(1);
        glide.tick(now + 0.02, Moves::Handle);
        assert!(glide.moves() && !glide.drifts(true) && glide.shine(222.0).is_none());
    }

    #[test]
    fn more_drifts_the_further_it_is_and_all_of_it_near_the_scale() {
        for kind in KINDS {
            let count = |at: usize| Glide::new(5, Some(at)).drift(kind, (222.0, 28.0)).count();
            assert!(
                count(0) > 0 && count(0) < count(2) && count(2) < count(4),
                "{kind:?}"
            );
            let mut glide = Glide::new(5, Some(4));
            after(&mut glide, 0.0, 7.0);
            for piece in glide.drift(kind, (222.0, 28.0)) {
                assert!((0.0..=222.0).contains(&piece.x), "{kind:?} {piece:?}");
                assert!((-2.9..=30.9).contains(&piece.y), "{kind:?} {piece:?}");
                assert!((0.0..=1.0).contains(&piece.strength), "{kind:?} {piece:?}");
            }
        }
    }

    #[test]
    fn what_the_last_step_throws_out_goes_every_way() {
        let mut glide = Glide::new(5, Some(3));
        glide.goes(4);
        after(&mut glide, 0.0, 0.3);
        let mut ways = [0; 8];
        for piece in glide.burst() {
            // As it was thrown, before it was drawn together and back.
            let (x, y) = (piece.x + 30.0 * 0.3, piece.y / 0.6);
            let eighth = (y.atan2(x).rem_euclid(TAU) / TAU * 8.0) as usize;
            ways[eighth.min(7)] += 1;
        }
        assert!(ways.iter().all(|&count| count >= 2), "{ways:?}");
    }

    #[test]
    fn a_scale_of_one_step_or_none_divides_by_nothing() {
        for steps in [0, 1] {
            let mut glide = Glide::new(steps, (steps > 0).then_some(0));
            glide.hold(Some(0.5));
            after(&mut glide, 0.0, 0.2);
            assert!(glide.along().is_finite() && glide.glow().is_finite());
        }
    }
}
