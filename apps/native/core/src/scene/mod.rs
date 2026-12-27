//! A skin's picture as a living scene under the whole window (ADR-0027): the painting moved by
//! its depth, the weather and light its skin names (`skin::scene`), and the window's panes as
//! frosted glass over it, all in one shader (`scene.wgsl`). The shell keeps a layer below its
//! own frame for it, says where its panes are, and draws only words and controls over the glass
//! (`view::View`).

pub mod sent;
pub mod title;
mod view;

pub use view::{Frame, View};

use crate::skin::daylight::Light;
use crate::skin::glass::Glass;
use crate::skin::scene::{Moves, MOST_LIGHTS};
use northroom_media::gpu::Gpu;
use std::sync::Arc;

/// The panes a window shows at most: its bar, its sidebar, what is open, the message box, eight
/// widgets and what is being tried on. More are not drawn as glass.
pub const MOST_PANES: usize = 16;
/// The most the picture is blurred behind the glass, as a smaller copy of it: each step is half
/// the size of the one before.
pub const MOST_LEVEL: f32 = 5.2;
/// The copy the glass is drawn from is at most this many times smaller than the window, and as
/// much larger as less blur needs: it has a pixel for about every tenth of what is blurred.
const MOST_SHRINKS: u32 = 8;
/// The layer's format on a Mac.
const SURFACE: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
/// The numbers of the shader's `Scene`.
const FLOATS: usize = GLASS_AT + 4;
/// Where those of its `holds` and of its `glass` begin, after the panes there may be.
const HOLDS_AT: usize = 40 + MOST_LIGHTS * 8 + 4 + MOST_PANES * 8;
const GLASS_AT: usize = HOLDS_AT + 4;

/// A depth needs no more pixels on its long side than this.
pub const DEPTH_DETAIL: u32 = 960;

/// Pixels in the window's colour space: blue, green, red, alpha.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Pixels {
    fn whole(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.bgra.len() == self.width as usize * self.height as usize * 4
    }

    /// Half the size each way, each pixel the mean of the four it stands for.
    pub(crate) fn halved(&self) -> Self {
        halved(self)
    }
}

/// What a skin gives the scene.
#[derive(Clone, Debug, Default)]
pub struct Art {
    pub picture: Pixels,
    /// How near each spot is, white the nearest; without one the picture is flat.
    pub depth: Option<Pixels>,
    /// The same place by night, while the day passes into it (`Air::light`).
    pub night: Option<Pixels>,
    pub air: Air,
    /// The words that stand in it in the first run (`title`).
    pub named: title::Named,
}

/// What is in the air of a scene, which changes as the day goes by over the same pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Air {
    pub moves: Moves,
    pub light: Light,
}

/// The light on a pane's rim, over a dark ground and over a light one: enough to say where the
/// glass ends, and too little to read as a line drawn round it.
const RIM_DARK: f32 = 0.12;
const RIM_LIGHT: f32 = 0.22;

/// The light a pane's rim catches and how bright it is, over glass tinted `ground`: the theme's
/// lightest colour, which is its `ink` on a dark ground and what it `raised` on a light one.
pub fn rim(ground: [f32; 3], ink: [f32; 3], raised: [f32; 3]) -> [f32; 4] {
    let bright = |colour: [f32; 3]| colour.iter().sum::<f32>();
    let ([r, g, b], strength) = if bright(ink) > bright(ground) {
        (ink, RIM_DARK)
    } else {
        (raised, RIM_LIGHT)
    };
    [r, g, b, strength]
}

/// `VIVID`, `VIVID_UNDER`, `KNEE` and `DENSE` of the shader.
const VIVID: f32 = 1.35;
const VIVID_UNDER: f32 = 0.64;
const KNEE: f32 = 0.6;
const DENSE: f32 = 0.9;

/// The shader's `light_of`: how much light a colour gives, as contrast is measured.
fn light_of([r, g, b]: [f32; 3]) -> f32 {
    let linear = |part: f32| match part {
        low if low <= 0.040_45 => low / 12.92,
        high => ((high + 0.055) / 1.055).powf(2.4),
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

/// `colour` in the fuller colour glass gives it under a tint as opaque as `tint`, a lamp's middle
/// as dark glass would have it.
fn vivid(colour: [f32; 3], most: f32, tint: f32) -> [f32; 3] {
    let [r, g, b] = colour;
    let full = 1.0 - r.min(g).min(b) / r.max(g).max(b).max(0.001);
    let grey = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let glare = if most > 0.0 {
        let past = ((light_of(colour) / most.max(0.001) - 1.0) / 3.0).clamp(0.0, 1.0);
        past * past * (3.0 - 2.0 * past)
    } else {
        0.0
    };
    let gain = 1.0 + VIVID * (tint / VIVID_UNDER).min(1.0) * (1.0 - full) * (1.0 - glare);
    let fuller = colour.map(|part| between(grey, part, gain).max(0.0));
    let brightest = fuller.into_iter().fold(0.001, f32::max);
    fuller.map(|part| brightest * (part / brightest).powf(1.0 + DENSE * glare))
}

/// `colour` under a tint as opaque as its last.
fn tinted(colour: [f32; 3], tint: [f32; 4]) -> [f32; 3] {
    [0, 1, 2].map(|part| between(colour[part], tint[part], tint[3]))
}

/// `colour` as far toward black (0) or white (1) as gives it the light `wanted` under `tint`.
fn lit_to(colour: [f32; 3], wanted: f32, toward: f32, tint: [f32; 4]) -> [f32; 3] {
    let at = |share| colour.map(|part| between(part, toward, share));
    let (mut under, mut over) = (0.0, 1.0);
    for _ in 0..8 {
        let middle = (under + over) * 0.5;
        if (light_of(tinted(at(middle), tint)) > wanted) == (toward > 0.5) {
            over = middle;
        } else {
            under = middle;
        }
    }
    at(over)
}

/// `colour` of the frosted picture as the glass shows it under `tint`, held to `holds` (`Stage`),
/// for a pane that is drawn without the shader: its `as_glass`, step by step.
pub fn as_glass(colour: [f32; 3], holds: [f32; 3], tint: [f32; 4]) -> [f32; 3] {
    let [least, most, ground] = holds;
    let eased_in = |share: f32| {
        let over = (share - KNEE).max(0.0);
        share.min(KNEE) + (1.0 - KNEE) * over / (over + 1.0 - KNEE)
    };
    let vivid = vivid(colour, most, tint[3]);
    let light = light_of(vivid);
    let held = if most > 0.0 && light * KNEE < least {
        lit_to(
            vivid,
            least / eased_in(least / light.max(0.0001)),
            1.0,
            [0.0; 4],
        )
    } else if most > 0.0 && light > most * KNEE {
        lit_to(vivid, most * eased_in(light / most), 0.0, [0.0; 4])
    } else {
        vivid
    };
    let stands = light_of(tinted(held, tint));
    let held = if most > 0.0 && least > 0.0 && stands < ground {
        lit_to(held, ground, 1.0, tint)
    } else if most > 0.0 && least <= 0.0 && stands > ground {
        lit_to(held, ground, 0.0, tint)
    } else {
        held
    };
    held.map(|part| part.min(1.0))
}

/// A pane of glass, in pixels of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pane {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    /// How much of the glass shows, 0 to 1.
    pub shows: f32,
    /// How far it is turned about its middle, in radians clockwise.
    pub tilt: f32,
    /// How much an agent is at work in it, 0 to 1: the scene's rain or flakes fall in the glass.
    pub works: f32,
}

/// The glass of the panes, as `skin::glass` has it for the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressed {
    /// How much of the most the picture is blurred behind it, 0 to 1.
    pub blur: f32,
    /// How much of a shadow a pane throws, 0 to 1: panes that touch throw none.
    pub shadow: f32,
}

impl Default for Pressed {
    fn default() -> Self {
        Self::from(&Glass::PLAIN)
    }
}

impl From<&Glass> for Pressed {
    fn from(glass: &Glass) -> Self {
        Self {
            blur: (glass.blur / 100.0) as f32,
            shadow: (glass.spacing / Glass::PLAIN.spacing).min(1.0) as f32,
        }
    }
}

impl Pressed {
    /// How blurred the picture is, as a smaller copy of it. Each step of the slider is seen as
    /// much as the one before.
    fn level(self) -> f32 {
        MOST_LEVEL * self.blur
    }

    /// How many times smaller than the window the copy is that the glass is drawn from: half as
    /// many for each level, or part of one, that it is short of the most.
    fn shrinks(self) -> u32 {
        let short = (MOST_LEVEL - self.level()).ceil() as u32;
        (MOST_SHRINKS >> short).max(1)
    }
}

/// What the shell says of its window each time it draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// In pixels, `scale` to a point.
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    /// Back to front.
    pub panes: Vec<Pane>,
    /// The glass's colour and how opaque it lies over the frost (`theme::Veil::alpha`).
    pub tint: [f32; 4],
    /// The light on a pane's rim, and how bright.
    pub edge: [f32; 4],
    /// How much of the tint's colour lies over the picture where there is no pane, 0 to 1.
    pub veil: f32,
    /// The least and the most light the frosted picture keeps (`Theme::glass_holds`); nothing is
    /// held while the most is 0. Then the light of the glass itself there, under its tint.
    pub holds: [f32; 3],
    /// How the glass is made.
    pub glass: Pressed,
    /// Whether it moves: the window is the one in use and the person lets themes move.
    pub moves: bool,
}

/// The pipelines, made once.
struct Renderer {
    gpu: Arc<Gpu>,
    layout: wgpu::BindGroupLayout,
    frost: wgpu::RenderPipeline,
    shade: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

/// A skin's art on the GPU.
struct Laid {
    picture: wgpu::TextureView,
    depth: wgpu::TextureView,
    night: Option<wgpu::TextureView>,
    size: (u32, u32),
    air: Air,
    words: title::Set,
}

/// What a window of one size draws into on its way: the frosted copy, and what binds it.
struct Room {
    size: (u32, u32),
    /// How many times smaller than that the frosted copy is.
    shrinks: u32,
    frosted: wgpu::TextureView,
    /// The first pass cannot read what it draws, so it binds a blank in its place.
    first: wgpu::BindGroup,
    second: wgpu::BindGroup,
}

/// When and where a frame is drawn.
#[derive(Clone, Copy, Debug, Default)]
struct Moment {
    seconds: f32,
    /// The pointer from the window's middle, -1 to 1 each way.
    pointer: [f32; 2],
}

impl Renderer {
    fn new() -> Result<Self, String> {
        let gpu = crate::gpu().map_err(|error| error.0)?;
        let device = &gpu.device;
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
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, texture),
                entry(2, texture),
                entry(
                    3,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(4, texture),
                entry(5, texture),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let layouts = [Some(&layout)];
        Ok(Self {
            frost: pipeline(device, &module, "frost", &layouts),
            shade: pipeline(device, &module, "shade", &layouts),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("scene"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            layout,
            gpu,
        })
    }

    /// Puts `art` on the GPU; `None` when it holds no picture this GPU takes.
    fn lay(&self, art: &Art) -> Option<Laid> {
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let fits = |pixels: &Pixels| pixels.whole() && pixels.width.max(pixels.height) <= most;
        let picture = Some(&art.picture).filter(|picture| fits(picture))?;
        // Without a depth all of it is far: rain falls before it and nothing sways.
        let flat = Pixels {
            width: 1,
            height: 1,
            bgra: vec![0, 0, 0, 255],
        };
        let depth = art.depth.as_ref().filter(|depth| fits(depth));
        Some(Laid {
            picture: self.upload(picture, true),
            depth: self.upload(&depth.map_or(flat, eased), false),
            night: (art.night.as_ref())
                .filter(|night| fits(night))
                .map(|night| self.upload(&shaped(night, picture), true)),
            size: (picture.width, picture.height),
            air: art.air.clone(),
            words: self.set(&art.named),
        })
    }

    /// `pixels` as a texture, with its smaller copies when `copies`.
    fn upload(&self, pixels: &Pixels, copies: bool) -> wgpu::TextureView {
        let levels = if copies {
            u32::BITS - pixels.width.max(pixels.height).leading_zeros()
        } else {
            1
        };
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene picture"),
            size: wgpu::Extent3d {
                width: pixels.width,
                height: pixels.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SURFACE,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let write = |level, pixels: &Pixels| {
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &pixels.bgra,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pixels.width * 4),
                    rows_per_image: Some(pixels.height),
                },
                wgpu::Extent3d {
                    width: pixels.width,
                    height: pixels.height,
                    depth_or_array_layers: 1,
                },
            );
        };
        write(0, pixels);
        let mut last: Option<Pixels> = None;
        for level in 1..levels {
            let smaller = halved(last.as_ref().unwrap_or(pixels));
            write(level, &smaller);
            last = Some(smaller);
        }
        texture.create_view(&Default::default())
    }

    fn uniforms(&self) -> wgpu::Buffer {
        self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene"),
            size: (FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn room(&self, laid: &Laid, uniforms: &wgpu::Buffer, size: (u32, u32), shrinks: u32) -> Room {
        let small = |width: u32, height: u32| {
            self.gpu
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("scene frost"),
                    size: wgpu::Extent3d {
                        width: width.max(1),
                        height: height.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: SURFACE,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let frosted = small(size.0.div_ceil(shrinks), size.1.div_ceil(shrinks));
        let blank = small(1, 1);
        let bind = |frosted: &wgpu::TextureView| {
            let views = [&laid.picture, &laid.depth];
            self.gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("scene"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: uniforms.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(views[0]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(views[1]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(frosted),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(
                                laid.night.as_ref().unwrap_or(&laid.picture),
                            ),
                        },
                    ],
                })
        };
        Room {
            size,
            shrinks,
            first: bind(&blank),
            second: bind(&frosted),
            frosted,
        }
    }

    /// The commands that draw a frame into `target`: as the first run has it with `titled`
    /// (`title::Stage`).
    fn draw(
        &self,
        room: &Room,
        titled: Option<(&wgpu::RenderPipeline, &wgpu::BindGroup)>,
        target: &wgpu::TextureView,
    ) -> wgpu::CommandBuffer {
        let mut commands = self.gpu.device.create_command_encoder(&Default::default());
        let last = titled.map_or(&self.shade, |(pipeline, _)| pipeline);
        for (pipeline, bind, target) in [
            (&self.frost, &room.first, &room.frosted),
            (last, &room.second, target),
        ] {
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            if let Some((_, film)) = titled.filter(|_| std::ptr::eq(pipeline, last)) {
                pass.set_bind_group(1, film, &[]);
            }
            pass.draw(0..3, 0..1);
        }
        commands.finish()
    }
}

/// Draws one triangle over the whole target with `fragment` of `module`.
fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    fragment: &str,
    layouts: &[Option<&wgpu::BindGroupLayout>],
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scene"),
        bind_group_layouts: layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("scene"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("cover"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            targets: &[Some(SURFACE.into())],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// The middle of `night` in the shape of `day`, so the two stand on each other unstretched.
fn shaped<'a>(night: &'a Pixels, day: &Pixels) -> std::borrow::Cow<'a, Pixels> {
    let (width, height) = (u64::from(night.width), u64::from(night.height));
    let (wide, high) = (u64::from(day.width), u64::from(day.height));
    let kept = (
        width.min((height * wide / high).max(1)),
        height.min((width * high / wide).max(1)),
    );
    // A row or two is no shape of its own.
    if width - kept.0 <= width / 200 && height - kept.1 <= height / 200 {
        return std::borrow::Cow::Borrowed(night);
    }
    let (left, top) = ((width - kept.0) / 2, (height - kept.1) / 2);
    let mut bgra = Vec::with_capacity((kept.0 * kept.1 * 4) as usize);
    for y in top..top + kept.1 {
        let from = ((y * width + left) * 4) as usize;
        bgra.extend_from_slice(&night.bgra[from..from + kept.0 as usize * 4]);
    }
    std::borrow::Cow::Owned(Pixels {
        width: kept.0 as u32,
        height: kept.1 as u32,
        bgra,
    })
}

/// `pixels` at half its size each way, each pixel the mean of the four it stands for.
fn halved(pixels: &Pixels) -> Pixels {
    let (width, height) = ((pixels.width / 2).max(1), (pixels.height / 2).max(1));
    let from = |x: u32, y: u32, channel: usize| {
        let at = (y.min(pixels.height - 1) * pixels.width + x.min(pixels.width - 1)) as usize;
        u32::from(pixels.bgra[at * 4 + channel])
    };
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            for channel in 0..4 {
                let sum = from(x * 2, y * 2, channel)
                    + from(x * 2 + 1, y * 2, channel)
                    + from(x * 2, y * 2 + 1, channel)
                    + from(x * 2 + 1, y * 2 + 1, channel);
                bgra.push(((sum + 2) / 4) as u8);
            }
        }
    }
    Pixels {
        width,
        height,
        bgra,
    }
}

/// The shader's `Scene` of `laid`, number by number.
fn numbers(laid: &Laid, stage: &Stage, moment: Moment) -> [f32; FLOATS] {
    numbered(laid.size, &laid.air, laid.night.is_some(), stage, moment)
}

/// `numbers` of a picture `size` pixels large, with a `both`: the night's beside the day's.
fn numbered(
    size: (u32, u32),
    air: &Air,
    both: bool,
    stage: &Stage,
    moment: Moment,
) -> [f32; FLOATS] {
    let Air { moves, light: day } = air;
    let mut numbers = [0.0; FLOATS];
    let mut at = 0;
    let mut put = |values: &[f32]| {
        numbers[at..at + values.len()].copy_from_slice(values);
        at += values.len();
    };
    put(&[
        stage.width as f32,
        stage.height as f32,
        size.0 as f32,
        size.1 as f32,
    ]);
    put(&moment.pointer);
    put(&[moment.seconds, stage.scale]);
    put(&moves.rain);
    put(&moves.mist);
    put(&moves.mist_colour);
    put(&[day.warm]);
    put(&moves.drift);
    put(&moves.drift_colour);
    put(&[1.0]);
    let night = if both { day.night } else { 0.0 };
    put(&[moves.sway[0], moves.sway[1], moves.parallax, night]);
    put(&[stage.tint[0], stage.tint[1], stage.tint[2], stage.veil]);
    put(&stage.edge);
    let light = |index: usize| moves.lights.get(index).copied().unwrap_or_default();
    for index in 0..MOST_LIGHTS {
        put(&light(index).0);
    }
    for index in 0..MOST_LIGHTS {
        put(&light(index).1);
    }
    let panes = stage.panes.len().min(MOST_PANES);
    let lights = moves.lights.len().min(MOST_LIGHTS);
    put(&[panes as f32, lights as f32, stage.tint[3], moves.at_work]);
    for pane in &stage.panes[..panes] {
        put(&[pane.x, pane.y, pane.width, pane.height]);
        let most = pane.width.min(pane.height) / 2.0;
        put(&[pane.radius.min(most), pane.works, pane.shows, pane.tilt]);
    }
    numbers[HOLDS_AT..HOLDS_AT + 3].copy_from_slice(&stage.holds);
    let glass = &stage.glass;
    let made = [glass.level(), glass.shrinks() as f32, glass.shadow];
    numbers[GLASS_AT..GLASS_AT + 3].copy_from_slice(&made);
    numbers
}

/// `depth` for the shader: how near each spot is in green, and in red the same with what is near
/// grown by a hundredth of the width and its edges sloped as wide. A spot is moved by the red, so
/// a whole outline moves as one and what is behind it stretches, where the bare depth would
/// tear it.
fn eased(depth: &Pixels) -> Pixels {
    let (width, height) = (depth.width as usize, depth.height as usize);
    let reach = (width / 100).max(1);
    let sharp: Vec<u8> = depth.bgra.as_chunks::<4>().0.iter().map(|p| p[2]).collect();
    let most = |near: &[u8]| near.iter().copied().max().unwrap_or(0);
    let mean = |near: &[u8]| {
        let sum: usize = near.iter().map(|&near| usize::from(near)).sum();
        (sum / near.len().max(1)) as u8
    };
    let grown = both_ways(&sharp, (width, height), reach, most);
    let sloped = both_ways(&grown, (width, height), reach / 2, mean);
    let sloped = both_ways(&sloped, (width, height), reach / 2, mean);
    Pixels {
        width: depth.width,
        height: depth.height,
        bgra: sloped
            .iter()
            .zip(&sharp)
            .flat_map(|(&eased, &sharp)| [0, sharp, eased, 255])
            .collect(),
    }
}

/// `of` over the `reach` either side of each spot of `tones`, across and then down.
fn both_ways(
    tones: &[u8],
    (width, height): (usize, usize),
    reach: usize,
    of: impl Fn(&[u8]) -> u8,
) -> Vec<u8> {
    // Each pass gives its rows as columns, so two give the picture back upright.
    let pass = |tones: &[u8], width: usize, height: usize| {
        let mut turned = vec![0; tones.len()];
        for (y, row) in tones.chunks_exact(width).enumerate() {
            for x in 0..width {
                let near = &row[x.saturating_sub(reach)..(x + reach + 1).min(width)];
                turned[x * height + y] = of(near);
            }
        }
        turned
    };
    pass(&pass(tones, width, height), height, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_copies_go_down_to_one_pixel() {
        let picture = Pixels {
            width: 3,
            height: 1,
            bgra: vec![0, 10, 20, 255, 100, 30, 40, 255, 9, 9, 9, 255],
        };
        let half = halved(&picture);
        assert_eq!((half.width, half.height), (1, 1));
        assert_eq!(half.bgra, [50, 20, 30, 255]);
        assert_eq!(halved(&half), half);
    }

    #[test]
    fn what_is_near_moves_with_a_margin_and_slopes_away() {
        // One near column in a far picture 300 wide.
        let bgra = (0..300 * 9)
            .flat_map(|at| {
                let tone = if at % 300 == 150 { 200 } else { 0 };
                [tone, tone, tone, 255]
            })
            .collect();
        let eased = eased(&Pixels {
            width: 300,
            height: 9,
            bgra,
        });
        let at = |x: usize| &eased.bgra[(300 * 4 + x) * 4..][..4];
        assert_eq!(at(150), [0, 200, 200, 255]);
        // Beside it the eased depth is still near, and the sharp one is not.
        assert_eq!(at(151), [0, 0, 200, 255]);
        let slope: Vec<u8> = (150..160).map(|x| at(x)[2]).collect();
        assert!(slope.is_sorted_by(|near, far| near >= far));
        assert_eq!(slope[9], 0);
    }

    #[test]
    fn the_day_passes_into_the_night_through_a_warm_light() {
        use crate::skin::picture::WARM;
        let Ok(renderer) = Renderer::new() else {
            // A machine without a GPU has no scene.
            return;
        };
        let plain = |width: u32, height: u32, tone: u8| Pixels {
            width,
            height,
            bgra: vec![tone; (width * height * 4) as usize],
        };
        let mut laid = renderer
            .lay(&Art {
                picture: plain(64, 32, 200),
                night: Some(plain(40, 40, 40)),
                ..Default::default()
            })
            .expect("a picture");
        let stage = Stage {
            width: 64,
            height: 32,
            scale: 1.0,
            ..Default::default()
        };
        let mut drawing = view::Drawing::with(renderer);
        let mut at = |night: f32| {
            laid.air.light = Light::by(night);
            let frame = drawing
                .frame(&laid, &stage, Moment::default())
                .expect("a frame");
            let middle = (16 * 64 + 32) * 4;
            [2, 1, 0].map(|channel| f32::from(frame.bgra[middle + channel]))
        };
        let near = |seen: [f32; 3], wanted: [f32; 3]| {
            let close = seen.iter().zip(wanted).all(|(a, b)| (a - b).abs() <= 2.0);
            assert!(close, "{seen:?} for {wanted:?}");
        };
        near(at(0.0), [200.0; 3]);
        near(at(1.0), [40.0; 3]);
        // As text is measured over it (`skin::picture::Reading::passing`).
        near(at(0.5), WARM.map(|warm| 120.0 * warm));
    }

    #[test]
    fn a_night_of_another_shape_is_cut_to_the_day_s() {
        let picture = |width: u32, height: u32| Pixels {
            width,
            height,
            bgra: (0..width * height)
                .flat_map(|at| [(at % width) as u8, (at / width) as u8, 0, 255])
                .collect(),
        };
        let day = picture(20, 10);
        let tall = picture(20, 20);
        let cut = shaped(&tall, &day);
        assert_eq!((cut.width, cut.height), (20, 10));
        assert_eq!(cut.bgra[..2], [0, 5]);
        let long = picture(40, 10);
        let cut = shaped(&long, &day);
        assert_eq!((cut.width, cut.height), (20, 10));
        assert_eq!(cut.bgra[..2], [10, 0]);
        assert_eq!(*shaped(&day, &picture(200, 100)), day);
    }

    #[test]
    fn glass_hides_the_sharp_picture_and_the_rest_shows_it() {
        let Ok(renderer) = Renderer::new() else {
            // A machine without a GPU has no scene.
            return;
        };
        // Left half white, right half black.
        let mut bgra = Vec::new();
        for _ in 0..32 {
            for x in 0..64 {
                let tone = if x < 32 { 255 } else { 0 };
                bgra.extend([tone, tone, tone, 255]);
            }
        }
        let laid = renderer
            .lay(&Art {
                picture: Pixels {
                    width: 64,
                    height: 32,
                    bgra,
                },
                ..Default::default()
            })
            .expect("a picture");
        let stage = Stage {
            width: 640,
            height: 320,
            scale: 1.0,
            panes: vec![Pane {
                x: 40.0,
                y: 40.0,
                width: 160.0,
                height: 200.0,
                radius: 12.0,
                shows: 1.0,
                tilt: 0.0,
                works: 0.0,
            }],
            tint: [0.0, 0.5, 0.0, 1.0],
            edge: [1.0, 1.0, 1.0, 0.2],
            veil: 0.0,
            holds: [0.0; 3],
            glass: Pressed::default(),
            moves: false,
        };
        let frame = view::Drawing::with(renderer)
            .frame(&laid, &stage, Moment::default())
            .expect("a frame");
        let pixel = |x: usize, y: usize| {
            let at = (y * 640 + x) * 4;
            [frame.bgra[at], frame.bgra[at + 1], frame.bgra[at + 2]]
        };
        // An opaque tint is the pane's colour, whatever is behind it.
        let glass = pixel(120, 140);
        assert!(
            glass[0] < 4 && (125..=131).contains(&glass[1]) && glass[2] < 4,
            "{glass:?}"
        );
        assert!(pixel(260, 300)[1] > 245);
        assert!(pixel(600, 160)[1] < 10);
    }

    /// How opaque the tint is over `through_glass`, for half of what `VIVID` gives.
    const THIN: f32 = VIVID_UNDER / 2.0;

    /// The middle of a window that is one pane of glass over a picture of one `colour`, as it is
    /// under the glass's black tint.
    fn through_glass(colour: [u8; 3], moves: Moves, holds: [f32; 3]) -> Option<[f32; 3]> {
        // A machine without a GPU has no scene.
        let renderer = Renderer::new().ok()?;
        let [r, g, b] = colour;
        let laid = renderer.lay(&Art {
            picture: Pixels {
                width: 64,
                height: 32,
                bgra: [b, g, r, 255].repeat(64 * 32),
            },
            air: Air {
                moves,
                ..Default::default()
            },
            ..Default::default()
        })?;
        let stage = Stage {
            width: 640,
            height: 320,
            scale: 1.0,
            panes: vec![Pane {
                width: 640.0,
                height: 320.0,
                shows: 1.0,
                ..Default::default()
            }],
            tint: [0.0, 0.0, 0.0, THIN],
            holds,
            ..Default::default()
        };
        let frame = view::Drawing::with(renderer)
            .frame(&laid, &stage, Moment::default())
            .expect("a frame");
        let middle = (160 * 640 + 320) * 4;
        Some([2, 1, 0].map(|part| f32::from(frame.bgra[middle + part]) / 255.0 / (1.0 - THIN)))
    }

    #[test]
    fn glass_drawn_without_the_shader_is_the_shader_s() {
        for colour in [
            [40, 70, 120],
            [250, 220, 140],
            [128, 128, 128],
            [20, 30, 24],
        ] {
            // The last two hold the glass itself further than its picture.
            for holds in [
                [0.0; 3],
                [0.0, 0.06, 1.0],
                [0.4, 1.0, 0.0],
                [0.0, 0.06, 0.01],
                [0.2, 1.0, 0.3],
            ] {
                let Some(seen) = through_glass(colour, Moves::default(), holds) else {
                    return;
                };
                let told = as_glass(
                    colour.map(|part| f32::from(part) / 255.0),
                    holds,
                    [0.0, 0.0, 0.0, THIN],
                );
                let close = seen.iter().zip(told).all(|(a, b)| (a - b).abs() < 0.012);
                assert!(close, "{colour:?} {holds:?}: {seen:?} for {told:?}");
            }
        }
    }

    #[test]
    fn a_lamp_s_glow_never_takes_the_glass_past_the_light_its_text_was_checked_over() {
        let lamp = Moves {
            lights: vec![([0.5, 0.5, 0.9, 1.0], [1.0, 0.7, 0.3, 0.0])],
            ..Default::default()
        };
        let light = |seen: [f32; 3]| {
            crate::theme::relative_luminance(seen.map(|part| (part * 255.0).round() as u8))
        };
        let glow = |holds| through_glass([90, 80, 70], lamp.clone(), holds).map(light);
        let (Some(free), Some(held)) = (glow([0.0; 3]), glow([0.0, 0.1, 1.0])) else {
            return;
        };
        assert!(free > 0.15, "the lamp lights it: {free}");
        assert!((0.06..=0.1).contains(&held), "{held}");
    }

    #[test]
    fn the_largest_flakes_are_not_cut_at_the_edge_of_their_cell() {
        let Ok(renderer) = Renderer::new() else {
            // A machine without a GPU has no scene.
            return;
        };
        let black = Pixels {
            width: 64,
            height: 32,
            bgra: [0, 0, 0, 255].repeat(64 * 32),
        };
        let art = Art {
            picture: black.clone(),
            depth: Some(black),
            air: Air {
                moves: Moves {
                    drift: [1.0, 1.0, 8.0, 0.0],
                    drift_colour: [1.0; 3],
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        let laid = renderer.lay(&art).expect("a picture");
        let stage = Stage {
            width: 1840,
            height: 920,
            scale: 1.0,
            ..Default::default()
        };
        let moment = Moment {
            seconds: 3.56,
            ..Default::default()
        };
        let mut drawing = view::Drawing::with(renderer);
        let frame = drawing.frame(&laid, &stage, moment).expect("a frame");
        let tone = |y: usize| i32::from(frame.bgra[(y * 1840 + 1771) * 4]);
        // The next cell of the far layer, 46 points each, begins at row 276.
        let (above, below) = (tone(275), tone(276));
        assert!((above - below).abs() <= 30, "{above} then {below}");
    }
}
