//! How a model is framed and turned, as plain numbers, so they are tested without a GPU.
//!
//! `Framing` places a model as its still has always been placed: scaled so it fills
//! `FILL` of a 1024-unit stage seen from the still's angle (turned `TURN_DEGREES` and tipped
//! towards the camera `TILT_DEGREES`) by a camera with a 60° field of view, then cut to the
//! square around what it covers with `MARGIN` to spare. The scale and the cut stay as they are
//! while the model turns, so it keeps its size.
//!
//! `Look` is an opened model's turn, zoom and move. A drag turns it on a turntable: across
//! turns it about its own up, down tips it towards or away from the camera, never past
//! upright. The studio's lights stay where they are, as a product photographer's do, so every
//! side is lit as the still's front is. A scroll or pinch zooms about the pointer and a drag
//! with a modifier moves the picture, both in the stage's own plane, so the camera never goes
//! inside the model. Let go during a drag and it spins on, slowing; a double click brings it
//! back to the still's view. Time is passed in, in seconds.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The side of the stage a still is laid out on, in its units.
pub const STAGE: f32 = 1024.0;
/// How much of the stage the model fills at the still's angle.
const FILL: f32 = 0.7;
/// How much of the still's square the model covers, along its longer side.
const MARGIN: f32 = 0.86;
/// The still's angle: turned about the model's up, then tipped so its top shows.
const TURN_DEGREES: f32 = -35.0;
const TILT_DEGREES: f32 = 22.0;
/// The camera's field of view, top to bottom.
const FIELD_DEGREES: f32 = 60.0;
const NEAR: f32 = 0.1;
const FAR: f32 = 10_000.0;
/// A drag across the whole stage turns the model this far, in radians.
const TURN_PER_STAGE: f32 = PI;
/// How quickly a spin let go of slows: its speed falls by e in this many seconds.
const SPIN_SLOWS_SECONDS: f32 = 0.25;
/// A spin slower than this, in radians a second, has stopped.
const SPIN_STOPS: f32 = 0.05;
/// A drag held still this long before it is let go of does not spin on.
const SPIN_HELD_SECONDS: f64 = 0.08;
/// How quickly a double click brings the model back: what is left falls by e in this time.
const RETURN_SECONDS: f32 = 0.09;
/// The furthest a zoom goes out and in.
const ZOOM_LEAST: f32 = 0.5;
const ZOOM_MOST: f32 = 12.0;

/// A 4×4 matrix, column by column.
pub type Matrix = [f32; 16];

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|at| {
        let (column, row) = (at / 4, at % 4);
        (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum()
    })
}

/// Turns about x by `x`, then the result is turned about y by `y`: three.js's `XYZ` order,
/// which applies the y turn first to a point.
fn rotation(x: f32, y: f32) -> Matrix {
    let (sx, cx) = x.sin_cos();
    let (sy, cy) = y.sin_cos();
    let about_x = [
        1.0, 0.0, 0.0, 0.0, 0.0, cx, sx, 0.0, 0.0, -sx, cx, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let about_y = [
        cy, 0.0, -sy, 0.0, 0.0, 1.0, 0.0, 0.0, sy, 0.0, cy, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    multiply(&about_x, &about_y)
}

/// Where the camera stands, on +z looking at the origin, so the stage just fills its view.
pub fn camera_distance() -> f32 {
    STAGE / 2.0 / (FIELD_DEGREES.to_radians() / 2.0).tan()
}

/// The camera's view and projection together, depth from 0 to 1.
pub fn view_projection() -> Matrix {
    let focal = 1.0 / (FIELD_DEGREES.to_radians() / 2.0).tan();
    let depth = FAR / (NEAR - FAR);
    let projection = [
        focal,
        0.0,
        0.0,
        0.0,
        0.0,
        focal,
        0.0,
        0.0,
        0.0,
        0.0,
        depth,
        -1.0,
        0.0,
        0.0,
        NEAR * depth,
        0.0,
    ];
    let mut view = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    view[14] = -camera_distance();
    multiply(&projection, &view)
}

/// How a model is placed on the stage and cut to its square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    /// The centre of its bounds, moved to the origin.
    centre: [f32; 3],
    scale: f32,
    /// The centre of the cut square in the camera's normalized picture, and half its side.
    cut_centre: [f32; 2],
    cut_half: f32,
}

impl Framing {
    /// The framing of a model whose corners are `positions`, with bounds `low` to `high`.
    pub fn of<'a>(
        low: [f32; 3],
        high: [f32; 3],
        positions: impl Iterator<Item = &'a [f32; 3]> + Clone,
    ) -> Self {
        let size: [f32; 3] = std::array::from_fn(|axis| high[axis] - low[axis]);
        let centre = std::array::from_fn(|axis| (low[axis] + high[axis]) / 2.0);
        let largest = size[0].max(size[1]).max(size[2]);
        let (width, height, deep) = (
            size[0].max(largest * 0.01),
            size[1].max(largest * 0.01),
            size[2],
        );
        let (turn, tilt) = (TURN_DEGREES.to_radians(), TILT_DEGREES.to_radians());
        let across = width * turn.cos().abs() + deep * turn.sin().abs();
        let depth = width * turn.sin().abs() + deep * turn.cos().abs();
        let up = height * tilt.cos().abs() + depth * tilt.sin().abs();
        let reach = across.max(up);
        let scale = if reach > 0.0 {
            FILL * STAGE / reach
        } else {
            1.0
        };
        let mut framing = Self {
            centre,
            scale,
            cut_centre: [0.0; 2],
            cut_half: 1.0,
        };
        framing.cut_to(positions);
        framing
    }

    /// Cuts the picture to the square around where `positions` fall at the still's angle.
    fn cut_to<'a>(&mut self, positions: impl Iterator<Item = &'a [f32; 3]>) {
        let whole = multiply(&view_projection(), &self.model(&Look::rest()));
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for position in positions {
            let clip: [f32; 4] = std::array::from_fn(|row| {
                whole[row] * position[0]
                    + whole[4 + row] * position[1]
                    + whole[8 + row] * position[2]
                    + whole[12 + row]
            });
            if clip[3] <= 0.0 {
                continue;
            }
            for axis in 0..2 {
                let at = clip[axis] / clip[3];
                low[axis] = low[axis].min(at);
                high[axis] = high[axis].max(at);
            }
        }
        if low[0] > high[0] {
            return;
        }
        let side = (high[0] - low[0]).max(high[1] - low[1]) / MARGIN;
        self.cut_centre = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
        self.cut_half = (side / 2.0).max(f32::EPSILON);
    }

    /// The framing as numbers, for a device that turns the model itself: the centre of the
    /// model's bounds, its scale, the centre of the cut square and half its side.
    pub fn numbers(&self) -> [f32; 7] {
        [
            self.centre[0],
            self.centre[1],
            self.centre[2],
            self.scale,
            self.cut_centre[0],
            self.cut_centre[1],
            self.cut_half,
        ]
    }

    /// The model's matrix for `look`: centred, scaled, then turned.
    pub fn model(&self, look: &Look) -> Matrix {
        let mut placed = [
            self.scale, 0.0, 0.0, 0.0, 0.0, self.scale, 0.0, 0.0, 0.0, 0.0, self.scale, 0.0, 0.0,
            0.0, 0.0, 1.0,
        ];
        for axis in 0..3 {
            placed[12 + axis] = -self.centre[axis] * self.scale;
        }
        multiply(&look.turn(), &placed)
    }

    /// What the picture is scaled and moved by after projection, for `look`: x and y scale,
    /// then x and y move, in the normalized picture, so `clip.xy · scale + move · clip.w`.
    pub fn cut(&self, look: &Look) -> [f32; 4] {
        let scale = look.zoom / self.cut_half;
        [
            scale,
            scale,
            look.pan[0] - self.cut_centre[0] * scale,
            look.pan[1] - self.cut_centre[1] * scale,
        ]
    }
}

/// An opened model's turn, zoom and move, and how they are moving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The turn about the model's up, and the tip towards the camera, in radians.
    pub yaw: f32,
    pub pitch: f32,
    /// How much larger the picture is than the still's.
    pub zoom: f32,
    /// How far the picture is moved, in the normalized picture (the stage is 2 across).
    pub pan: [f32; 2],
    motion: Motion,
}

/// What a look does on its own between the person's moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Motion {
    Still,
    /// Being dragged: the last move's time, and the speed of the turn, in radians a second.
    Dragged {
        at: f64,
        speed: [f32; 2],
    },
    /// Let go of while turning: spinning on at this speed, slowing.
    Spinning {
        speed: [f32; 2],
    },
    /// Going back to the still's view after a double click.
    Returning,
}

impl Look {
    /// The still's view.
    pub fn rest() -> Self {
        Self {
            yaw: TURN_DEGREES.to_radians(),
            pitch: TILT_DEGREES.to_radians(),
            zoom: 1.0,
            pan: [0.0; 2],
            motion: Motion::Still,
        }
    }

    /// The turn as a matrix.
    pub fn turn(&self) -> Matrix {
        rotation(self.pitch, self.yaw)
    }

    /// Whether it moves on its own and wants another frame.
    pub fn moving(&self) -> bool {
        matches!(self.motion, Motion::Spinning { .. } | Motion::Returning)
    }

    /// Whether it shows the still's view, so the still can stand in for it.
    pub fn at_rest(&self) -> bool {
        *self == Self::rest()
    }

    /// Turns by a drag of `across` and `down` points over a stage `side` points wide, at time
    /// `now`.
    pub fn drag_turn(&mut self, across: f32, down: f32, side: f32, now: f64) {
        let per_point = TURN_PER_STAGE / side.max(1.0);
        let turned = [across * per_point, down * per_point];
        self.turn_by(turned);
        let speed = match self.motion {
            Motion::Dragged { at, speed } if now > at => {
                let seconds = (now - at) as f32;
                let fresh = [turned[0] / seconds, turned[1] / seconds];
                // Smoothed, so one uneven event doesn't throw the spin.
                std::array::from_fn(|axis| speed[axis] * 0.3 + fresh[axis] * 0.7)
            }
            Motion::Dragged { speed, .. } => speed,
            Motion::Still | Motion::Spinning { .. } | Motion::Returning => [0.0; 2],
        };
        self.motion = Motion::Dragged { at: now, speed };
    }

    fn turn_by(&mut self, turned: [f32; 2]) {
        self.yaw = (self.yaw + turned[0]) % TAU;
        self.pitch = (self.pitch + turned[1]).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    /// The drag ends at time `now`: a turn still moving spins on.
    pub fn let_go(&mut self, now: f64) {
        self.motion = match self.motion {
            Motion::Dragged { at, speed }
                if now - at < SPIN_HELD_SECONDS && speed[0].hypot(speed[1]) > SPIN_STOPS =>
            {
                Motion::Spinning { speed }
            }
            Motion::Dragged { .. } | Motion::Still | Motion::Spinning { .. } => Motion::Still,
            Motion::Returning => Motion::Returning,
        };
    }

    /// Moves the picture by a drag of `across` and `down` points over a stage `side` points wide.
    pub fn drag_move(&mut self, across: f32, down: f32, side: f32) {
        let per_point = 2.0 / side.max(1.0);
        self.pan[0] += across * per_point;
        self.pan[1] -= down * per_point;
        self.motion = Motion::Still;
    }

    /// Zooms by `factor` about `at`, a point of the normalized picture (-1 to 1, up positive),
    /// which stays where it is.
    pub fn zoom_by(&mut self, factor: f32, at: [f32; 2]) {
        let zoom = (self.zoom * factor).clamp(ZOOM_LEAST, ZOOM_MOST);
        let applied = zoom / self.zoom;
        for (pan, at) in self.pan.iter_mut().zip(at) {
            *pan = at + (*pan - at) * applied;
        }
        self.zoom = zoom;
        if !matches!(self.motion, Motion::Dragged { .. }) {
            self.motion = Motion::Still;
        }
    }

    /// Starts back to the still's view.
    pub fn go_back(&mut self) {
        self.motion = Motion::Returning;
    }

    /// Moves on by `seconds` on its own: a spin slows, a return closes in.
    pub fn step(&mut self, seconds: f32) {
        match self.motion {
            Motion::Spinning { speed } => {
                self.turn_by([speed[0] * seconds, speed[1] * seconds]);
                let kept = (-seconds / SPIN_SLOWS_SECONDS).exp();
                let speed = [speed[0] * kept, speed[1] * kept];
                self.motion = if speed[0].hypot(speed[1]) < SPIN_STOPS {
                    Motion::Still
                } else {
                    Motion::Spinning { speed }
                };
            }
            Motion::Returning => self.close_in(seconds),
            Motion::Still | Motion::Dragged { .. } => {}
        }
    }

    fn close_in(&mut self, seconds: f32) {
        let rest = Self::rest();
        let kept = (-seconds / RETURN_SECONDS).exp();
        // The yaw goes the short way round.
        let yaw_left = (self.yaw - rest.yaw + PI).rem_euclid(TAU) - PI;
        let towards = |now: f32, goal: f32| goal + (now - goal) * kept;
        self.yaw = rest.yaw + yaw_left * kept;
        self.pitch = towards(self.pitch, rest.pitch);
        self.zoom = towards(self.zoom, rest.zoom);
        self.pan = [towards(self.pan[0], 0.0), towards(self.pan[1], 0.0)];
        let near = (self.yaw - rest.yaw).abs() < 1e-3
            && (self.pitch - rest.pitch).abs() < 1e-3
            && (self.zoom - 1.0).abs() < 1e-3
            && self.pan[0].hypot(self.pan[1]) < 1e-3;
        if near {
            *self = rest;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit cube's corners.
    fn cube() -> Vec<[f32; 3]> {
        (0..8)
            .map(|at| {
                [
                    (at & 1) as f32,
                    ((at >> 1) & 1) as f32,
                    ((at >> 2) & 1) as f32,
                ]
            })
            .collect()
    }

    fn framed(corners: &[[f32; 3]]) -> Framing {
        Framing::of([0.0; 3], [1.0; 3], corners.iter())
    }

    /// Where `point` falls in the cut picture for `look`.
    fn shown(framing: &Framing, look: &Look, point: [f32; 3]) -> [f32; 2] {
        let whole = multiply(&view_projection(), &framing.model(look));
        let clip: [f32; 4] = std::array::from_fn(|row| {
            whole[row] * point[0]
                + whole[4 + row] * point[1]
                + whole[8 + row] * point[2]
                + whole[12 + row]
        });
        let cut = framing.cut(look);
        [
            (clip[0] * cut[0] + cut[2] * clip[3]) / clip[3],
            (clip[1] * cut[1] + cut[3] * clip[3]) / clip[3],
        ]
    }

    #[test]
    fn at_rest_the_model_fills_its_square_with_the_stills_margin() {
        let corners = cube();
        let framing = framed(&corners);
        let rest = Look::rest();
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for corner in &corners {
            let at = shown(&framing, &rest, *corner);
            for axis in 0..2 {
                low[axis] = low[axis].min(at[axis]);
                high[axis] = high[axis].max(at[axis]);
            }
        }
        let widest = (high[0] - low[0]).max(high[1] - low[1]);
        assert!((widest - 2.0 * MARGIN).abs() < 1e-4, "{widest}");
        assert!(((low[0] + high[0]) / 2.0).abs() < 1e-4, "centred across");
        assert!(
            ((low[1] + high[1]) / 2.0).abs() < 1e-4,
            "centred up and down"
        );
    }

    #[test]
    fn the_still_shows_the_front_the_right_side_and_the_top() {
        let turn = Look::rest().turn();
        // How much a face with `normal` faces the camera, which looks down -z.
        let facing = |normal: [f32; 3]| (0..3).map(|k| turn[k * 4 + 2] * normal[k]).sum::<f32>();
        for normal in [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            assert!(facing(normal) > 0.0, "{normal:?} shows");
        }
        for normal in [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] {
            assert!(facing(normal) < 0.0, "{normal:?} is hidden");
        }
    }

    #[test]
    fn a_drag_turns_about_up_and_tips_no_further_than_upright() {
        let mut look = Look::rest();
        look.drag_turn(400.0, 0.0, 400.0, 0.0);
        assert!((look.yaw - (TURN_DEGREES.to_radians() + PI)).abs() < 1e-5);
        look.drag_turn(0.0, 10_000.0, 400.0, 0.1);
        assert_eq!(look.pitch, FRAC_PI_2);
        look.drag_turn(0.0, -20_000.0, 400.0, 0.2);
        assert_eq!(look.pitch, -FRAC_PI_2);
    }

    #[test]
    fn a_turn_let_go_while_moving_spins_on_and_slows_to_a_stop() {
        let mut look = Look::rest();
        look.drag_turn(20.0, 0.0, 400.0, 1.0);
        look.drag_turn(20.0, 0.0, 400.0, 1.016);
        look.let_go(1.02);
        assert!(look.moving());
        let before = look.yaw;
        look.step(0.016);
        assert!(look.yaw > before, "spins the way it was dragged");
        for _ in 0..400 {
            look.step(0.016);
        }
        assert!(!look.moving(), "stopped");

        // Held still before letting go: no spin.
        let mut held = Look::rest();
        held.drag_turn(20.0, 0.0, 400.0, 1.0);
        held.drag_turn(20.0, 0.0, 400.0, 1.016);
        held.let_go(1.2);
        assert!(!held.moving());
    }

    #[test]
    fn a_zoom_keeps_the_point_under_the_pointer_where_it_is() {
        let framing = framed(&cube());
        let mut look = Look::rest();
        let corner = [1.0, 1.0, 1.0];
        let before = shown(&framing, &look, corner);
        look.zoom_by(3.0, before);
        let after = shown(&framing, &look, corner);
        assert!((before[0] - after[0]).abs() < 1e-4 && (before[1] - after[1]).abs() < 1e-4);
        look.zoom_by(1000.0, [0.0; 2]);
        assert_eq!(look.zoom, ZOOM_MOST);
        look.zoom_by(0.0001, [0.0; 2]);
        assert_eq!(look.zoom, ZOOM_LEAST);
    }

    #[test]
    fn a_move_follows_the_pointer_and_a_double_click_comes_back_the_short_way() {
        let framing = framed(&cube());
        let mut look = Look::rest();
        let before = shown(&framing, &look, [0.5; 3]);
        look.drag_move(100.0, 50.0, 400.0);
        let after = shown(&framing, &look, [0.5; 3]);
        assert!(
            (after[0] - before[0] - 0.5).abs() < 1e-4,
            "right by a quarter of the stage"
        );
        assert!(
            (after[1] - before[1] + 0.25).abs() < 1e-4,
            "down, which is minus"
        );

        look.drag_turn(390.0, 30.0, 400.0, 0.0);
        look.let_go(1.0);
        look.zoom_by(2.0, [0.3, 0.3]);
        look.go_back();
        let mut steps = 0;
        while look.moving() && steps < 200 {
            look.step(0.016);
            steps += 1;
        }
        assert!(look.at_rest(), "back after {steps} frames");
        assert!(steps < 60, "within a second");
    }
}
