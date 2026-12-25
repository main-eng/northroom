//! What the first run adds to a scene (ADR-0034): a theme's name stands in its painting, covered
//! by what is nearer; the day comes up over the first of them; the picture goes out of focus
//! behind a question; one theme's place arrives over another's; and at the end the window's glass
//! comes up over the picture the person chose. `title.wgsl` draws it, in a pipeline of its own that
//! goes once the first run is over.
//!
//! The scene's own thread runs these moves (`Reel`), as it runs the rain, so they are smooth while
//! the shell lays a step out.

use super::{Pixels, Renderer, SURFACE};
use wgpu::util::DeviceExt;

/// How far out of focus the picture is behind a question, in halvings.
const BLUR: f32 = 4.3;
/// How far the name rises as it comes, in points.
const RISES: f32 = 46.0;
/// How soft the cut is where something nearer covers the name.
const CUT: f32 = 0.03;

/// What the scene is there for now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Act {
    /// The window's own background, with its panes. From any of the others it goes back there.
    #[default]
    Off,
    /// The app's name, as the first picture wakes: a lamp in the dark, then the day.
    Opening,
    /// The theme's name in its picture.
    Theme,
    /// The picture out of focus behind a question, and dimmed where the theme is dark.
    Question { dark: bool },
}

/// How long the opening plays, for the shell to go on after.
pub const OPENING: std::time::Duration = std::time::Duration::from_millis(3760);

/// Words as they stand in the window: their ink, a byte a pixel of the window at the size they
/// were set for, their colour in the window's colours, and the depth they stand at
/// (`skin::title::Title::depth`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letters {
    pub width: u32,
    pub height: u32,
    pub ink: Vec<u8>,
    pub tone: [f32; 3],
    pub depth: f32,
}

/// The words of a picture: the app's name for the opening, and the theme's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named {
    pub opening: Option<Letters>,
    pub name: Option<Letters>,
}

/// A number that moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    /// How much of the picture has arrived over the one before.
    World,
    Blur,
    Dim,
    /// How far the camera has gone in.
    Push,
    Name,
    Rise,
    Day,
    Lamp,
    /// How much of the window's panes and veil is in place.
    Panes,
}

const VALUES: usize = 9;
/// Where each rests while the scene is only the window's background, in `Value`'s order.
const AT_REST: [f32; VALUES] = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// How a move goes: soon there and slowing, or slow at both ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Soft,
    Even,
}

impl Way {
    fn at(self, part: f32) -> f32 {
        let cubed = |of: f32| of * of * of;
        match self {
            Self::Soft => 1.0 - cubed(1.0 - part),
            Self::Even if part < 0.5 => 4.0 * cubed(part),
            Self::Even => 1.0 - cubed(2.0 - 2.0 * part) / 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Move {
    /// Where it was as the move began, once it has.
    from: Option<f32>,
    to: f32,
    starts: f64,
    lasts: f64,
    way: Way,
}

/// The moves of the first run, by a clock of seconds the caller keeps.
#[derive(Debug)]
pub(super) struct Reel {
    act: Act,
    /// The person wants less motion: everything is at once where it was going.
    calm: bool,
    /// A picture is up. Before one there is nothing in sight to move.
    worn: bool,
    values: [f32; VALUES],
    moves: [Option<Move>; VALUES],
}

impl Default for Reel {
    fn default() -> Self {
        Self {
            act: Act::Off,
            calm: false,
            worn: false,
            values: AT_REST,
            moves: [None; VALUES],
        }
    }
}

impl Reel {
    /// Whether the scene is drawn as the first run has it.
    pub(super) fn plays(&self) -> bool {
        self.act != Act::Off || self.moving()
    }

    pub(super) fn moving(&self) -> bool {
        self.moves.iter().any(Option::is_some)
    }

    /// Whether the words in the picture are the app's own.
    fn is_opening(&self) -> bool {
        self.act == Act::Opening
    }

    /// Whether another picture is on its way in over the last one.
    pub(super) fn arriving(&self) -> bool {
        self.get(Value::World) < 1.0
    }

    fn get(&self, value: Value) -> f32 {
        self.values[value as usize]
    }

    fn set(&mut self, value: Value, to: f32) {
        self.moves[value as usize] = None;
        self.values[value as usize] = to;
    }

    /// Moves `value` to `to` in `lasts` seconds from `starts`.
    fn to(&mut self, value: Value, to: f32, (starts, lasts): (f64, f64), way: Way) {
        if self.calm || !self.worn {
            return self.set(value, to);
        }
        self.moves[value as usize] = Some(Move {
            from: None,
            to,
            starts,
            lasts,
            way,
        });
    }

    /// The scene is there for `act` from `now` on.
    pub(super) fn play(&mut self, act: Act, calm: bool, now: f64) {
        use Way::{Even, Soft};
        self.calm = calm;
        if self.act == act {
            return;
        }
        let was = std::mem::replace(&mut self.act, act);
        match act {
            Act::Opening => {
                self.values = [1.0, 0.0, 0.0, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0];
                self.moves = [None; VALUES];
                if self.worn {
                    self.open(now);
                }
            }
            Act::Theme => {
                if was == Act::Opening {
                    // The words change, so the last ones are not there for a moment.
                    self.set(Value::Name, 0.0);
                    self.to(Value::Lamp, 1.0, (now, 0.4), Soft);
                    self.to(Value::Day, 1.0, (now, 0.6), Soft);
                }
                self.to(Value::Panes, 0.0, (now, 0.3), Soft);
                self.to(Value::Blur, 0.0, (now, 0.9), Soft);
                self.to(Value::Dim, 0.0, (now, 0.9), Soft);
                self.to(Value::Push, 0.0, (now, 1.3), Soft);
                self.rise(now + 0.25, 0.9, 1.2);
            }
            Act::Question { dark } => {
                self.to(Value::Panes, 0.0, (now, 0.3), Soft);
                self.to(Value::Name, 0.0, (now, 0.38), Soft);
                self.to(Value::Lamp, 1.0, (now, 0.4), Soft);
                self.to(Value::Day, 1.0, (now, 0.6), Soft);
                self.to(Value::Blur, BLUR, (now, 1.0), Even);
                self.to(Value::Dim, if dark { 0.42 } else { 0.0 }, (now, 1.0), Even);
                self.to(Value::Push, 0.16, (now, 1.7), Even);
            }
            Act::Off => {
                self.to(Value::Name, 0.0, (now, 0.3), Soft);
                self.to(Value::Lamp, 1.0, (now, 0.4), Soft);
                self.to(Value::Day, 1.0, (now, 0.6), Soft);
                self.to(Value::Blur, 0.0, (now + 0.08, 1.3), Even);
                self.to(Value::Dim, 0.0, (now + 0.08, 1.1), Even);
                self.to(Value::Push, 0.0, (now, 1.7), Even);
                self.to(Value::Panes, 1.0, (now, 0.5), Soft);
            }
        }
    }

    /// The name comes up from a little under its place.
    fn rise(&mut self, starts: f64, shows: f64, rises: f64) {
        self.set(Value::Rise, RISES);
        self.to(Value::Rise, 0.0, (starts, rises), Way::Soft);
        self.to(Value::Name, 1.0, (starts, shows), Way::Soft);
    }

    /// The opening, from `now`: a lamp, the name, the day; and the name goes again for the
    /// theme's.
    fn open(&mut self, now: f64) {
        self.to(Value::Push, 0.0, (now + 0.3, 4.2), Way::Soft);
        self.to(Value::Lamp, 1.0, (now + 0.35, 0.9), Way::Soft);
        self.to(Value::Name, 1.0, (now + 0.9, 1.0), Way::Soft);
        self.to(Value::Day, 1.0, (now + 1.3, 2.2), Way::Even);
    }

    /// Another theme was asked for: the name goes before its picture does.
    pub(super) fn leave(&mut self, now: f64) {
        if self.act == Act::Theme && self.worn {
            self.to(Value::Name, 0.0, (now, 0.17), Way::Soft);
        }
    }

    /// Another picture is up.
    pub(super) fn wear(&mut self, now: f64) {
        let first = !std::mem::replace(&mut self.worn, true);
        if self.is_opening() && first {
            return self.open(now);
        }
        if first || self.calm || self.act == Act::Off {
            return;
        }
        self.set(Value::World, 0.0);
        self.to(Value::World, 1.0, (now, 1.1), Way::Even);
        if self.act == Act::Theme {
            self.set(Value::Name, 0.0);
            self.set(Value::Push, 0.07);
            self.to(Value::Push, 0.0, (now, 1.9), Way::Soft);
            self.rise(now + 0.26, 0.8, 1.1);
        }
    }

    /// Moves everything on to `now`.
    pub(super) fn step(&mut self, now: f64) {
        for (value, slot) in self.values.iter_mut().zip(&mut self.moves) {
            let Some(going) = slot.as_mut().filter(|going| now >= going.starts) else {
                continue;
            };
            let from = *going.from.get_or_insert(*value);
            let part = ((now - going.starts) / going.lasts).min(1.0) as f32;
            *value = from + (going.to - from) * going.way.at(part);
            if part >= 1.0 {
                *slot = None;
            }
        }
    }

    /// The shader's `Film`, with `words` in the picture.
    fn numbers(&self, words: Option<&Inked>) -> [f32; FLOATS] {
        let get = |value| self.get(value);
        let (depth, tone) = words.map_or((0.0, [0.0; 3]), |words| (words.depth, words.tone));
        let name = if words.is_some() {
            get(Value::Name)
        } else {
            0.0
        };
        [
            get(Value::World),
            get(Value::Blur),
            get(Value::Dim),
            get(Value::Push),
            name,
            depth,
            get(Value::Rise),
            CUT,
            tone[0],
            tone[1],
            tone[2],
            1.0,
            get(Value::Day),
            get(Value::Lamp),
            get(Value::Panes),
            0.0,
        ]
    }
}

const FLOATS: usize = 16;

/// Letters on the GPU.
struct Inked {
    ink: wgpu::TextureView,
    tone: [f32; 3],
    depth: f32,
}

/// A picture's words on the GPU.
#[derive(Default)]
pub(super) struct Set {
    opening: Option<Inked>,
    name: Option<Inked>,
}

/// What draws the first run's scenes, while it lasts.
pub(super) struct Stage {
    layout: wgpu::BindGroupLayout,
    pub(super) pipeline: wgpu::RenderPipeline,
    blank: wgpu::TextureView,
    /// The last frame of the picture before this one, while this one arrives.
    pub(super) was: Option<wgpu::TextureView>,
}

impl Renderer {
    /// Puts `named` on the GPU. Letters it does not take are left out.
    pub(super) fn set(&self, named: &Named) -> Set {
        let inked = |letters: &Option<Letters>| letters.as_ref().and_then(|it| self.ink(it));
        Set {
            opening: inked(&named.opening),
            name: inked(&named.name),
        }
    }

    fn ink(&self, letters: &Letters) -> Option<Inked> {
        let (width, height) = (letters.width, letters.height);
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let whole = letters.ink.len() == width as usize * height as usize;
        if !whole || width == 0 || height == 0 || width.max(height) > most {
            return None;
        }
        let texture = self.gpu.device.create_texture_with_data(
            &self.gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("scene letters"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &letters.ink,
        );
        Some(Inked {
            ink: texture.create_view(&Default::default()),
            tone: letters.tone,
            depth: letters.depth,
        })
    }

    pub(super) fn stage(&self) -> Stage {
        let device = &self.gpu.device;
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene title"),
            entries: &[entry(0, uniform), entry(1, texture), entry(2, texture)],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene title"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("scene.wgsl"), include_str!("title.wgsl")).into(),
            ),
        });
        let layouts = [Some(&self.layout), Some(&layout)];
        let pipeline = super::pipeline(device, &module, "titled", &layouts);
        let blank = Pixels {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        };
        Stage {
            layout,
            pipeline,
            blank: self.upload(&blank, false),
            was: None,
        }
    }

    /// A texture as large as the window, to draw a frame into and read it from.
    pub(super) fn canvas(&self, (width, height): (u32, u32)) -> wgpu::TextureView {
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene before"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SURFACE,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        texture.create_view(&Default::default())
    }
}

impl Stage {
    /// What `titled` reads for this frame of `reel`, with the words of `set`.
    pub(super) fn bind(&self, renderer: &Renderer, reel: &Reel, set: &Set) -> wgpu::BindGroup {
        let words = if reel.is_opening() {
            &set.opening
        } else {
            &set.name
        };
        let bytes: Vec<u8> = reel
            .numbers(words.as_ref())
            .iter()
            .flat_map(|number| number.to_le_bytes())
            .collect();
        let device = &renderer.gpu.device;
        let film = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene title"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene title"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: film.as_entire_binding(),
                },
                view(1, words.as_ref().map_or(&self.blank, |words| &words.ink)),
                view(2, self.was.as_ref().unwrap_or(&self.blank)),
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(reel: &mut Reel, now: f64) -> [f32; VALUES] {
        reel.step(now);
        reel.values
    }

    #[test]
    fn the_opening_waits_for_its_picture_and_goes_on_to_the_theme() {
        let mut reel = Reel::default();
        reel.play(Act::Opening, false, 0.0);
        at(&mut reel, 5.0);
        // Dark, and nothing plays to an empty window.
        assert_eq!((reel.get(Value::Day), reel.get(Value::Lamp)), (0.0, 0.0));
        assert!(reel.plays() && !reel.moving());
        reel.wear(5.0);
        at(&mut reel, 6.4);
        assert!(reel.get(Value::Lamp) > 0.99 && reel.get(Value::Day) < 0.01);
        assert!(reel.get(Value::Name) > 0.8);
        at(&mut reel, 5.0 + OPENING.as_secs_f64());
        assert!(reel.get(Value::Day) > 0.99);
        // The name gives way to the theme's, which comes up from under its place.
        reel.play(Act::Theme, false, 8.8);
        assert_eq!(reel.get(Value::Name), 0.0);
        assert_eq!(reel.get(Value::Rise), RISES);
        let end = at(&mut reel, 11.0);
        assert_eq!(end, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0]);
        assert!(!reel.moving());
    }

    #[test]
    fn a_theme_arrives_over_the_last_and_a_question_softens_it() {
        let mut reel = Reel::default();
        reel.play(Act::Theme, false, 0.0);
        reel.wear(0.0);
        assert_eq!(reel.get(Value::Name), 1.0, "the first is there at once");
        assert!(!reel.arriving());
        reel.leave(1.0);
        at(&mut reel, 1.2);
        assert_eq!(reel.get(Value::Name), 0.0);
        reel.wear(1.3);
        assert!(reel.arriving());
        at(&mut reel, 1.9);
        assert!((0.3..0.9).contains(&reel.get(Value::World)));
        at(&mut reel, 4.0);
        assert!(!reel.arriving() && reel.get(Value::Name) == 1.0);
        reel.play(Act::Question { dark: true }, false, 4.0);
        at(&mut reel, 6.0);
        assert_eq!(reel.get(Value::Blur), BLUR);
        assert_eq!((reel.get(Value::Dim), reel.get(Value::Name)), (0.42, 0.0));
        // The end of it is the window's own background, drawn as every day.
        reel.play(Act::Off, false, 6.0);
        assert!(reel.plays());
        assert_eq!(at(&mut reel, 9.0), AT_REST);
        assert!(!reel.plays());
        // A theme put on later changes at once, as it does in Settings.
        reel.wear(10.0);
        assert!(!reel.plays() && !reel.arriving());
    }

    #[test]
    fn a_person_who_wants_less_motion_sees_every_step_at_once() {
        let mut reel = Reel::default();
        reel.play(Act::Theme, true, 0.0);
        reel.wear(0.0);
        reel.leave(1.0);
        reel.wear(1.0);
        assert!(!reel.moving() && !reel.arriving());
        reel.play(Act::Question { dark: false }, true, 1.0);
        assert!(!reel.moving());
        assert_eq!(reel.get(Value::Blur), BLUR);
        reel.play(Act::Off, true, 2.0);
        assert!(!reel.plays());
        assert_eq!(reel.values, AT_REST);
    }

    #[test]
    fn a_name_stands_behind_what_is_nearer_and_goes_with_the_first_run() {
        use super::super::view::Drawing;
        use super::super::{Art, Moment};
        let Ok(renderer) = Renderer::new() else {
            // A machine without a GPU has no scene.
            return;
        };
        let even = |tone: fn(u32) -> u8| Pixels {
            width: 64,
            height: 32,
            bgra: (0..64 * 32)
                .flat_map(|at| [tone(at % 64), tone(at % 64), tone(at % 64), 255])
                .collect(),
        };
        let words = Letters {
            width: 640,
            height: 320,
            ink: vec![255; 640 * 320],
            tone: [1.0, 0.0, 0.0],
            depth: 0.5,
        };
        // Its right half is near.
        let art = Art {
            picture: even(|_| 90),
            depth: Some(even(|x| if x < 32 { 0 } else { 255 })),
            named: Named {
                opening: None,
                name: Some(words),
            },
            ..Art::default()
        };
        let laid = renderer.lay(&art).expect("a picture");
        let window = super::super::Stage {
            width: 640,
            height: 320,
            scale: 1.0,
            ..Default::default()
        };
        let mut reel = Reel::default();
        reel.play(Act::Theme, true, 0.0);
        reel.wear(0.0);
        let mut drawing = Drawing::with(renderer);
        let mut at = |reel: &Reel, x: usize| {
            drawing.set_stage(reel);
            let frame = drawing
                .film(reel, &laid, &window, Moment::default())
                .expect("a frame");
            let at = (160 * 640 + x) * 4;
            [2, 1, 0].map(|channel| frame.bgra[at + channel])
        };
        let far = at(&reel, 80);
        assert!(far[0] > 240 && far[1] < 10, "{far:?}");
        let near = at(&reel, 560);
        assert!(near.iter().all(|tone| tone.abs_diff(90) < 3), "{near:?}");
        // Behind a question it is gone, and the picture dimmed.
        reel.play(Act::Question { dark: true }, true, 1.0);
        let dim = at(&reel, 80);
        assert!(dim.iter().all(|tone| tone.abs_diff(52) < 3), "{dim:?}");
        reel.play(Act::Off, true, 2.0);
        let rest = at(&reel, 80);
        assert!(rest.iter().all(|tone| tone.abs_diff(90) < 3), "{rest:?}");
    }
}
