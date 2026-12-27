//! Draws a model on the GPU device the core shares (ADR-0001), for a still (`still`) and for an
//! opened model the person turns (`view`). A model is uploaded once (`Renderer::upload`) and
//! drawn at any look (`Renderer::draw`), on the studio's grey or on nothing.
//!
//! Surfaces are lit by `shade.wgsl`. Everything is drawn from both sides, as the stills were;
//! see-through materials are drawn after the rest, farthest part first, each part's back faces
//! before its front. A frame is drawn with four samples a pixel, resolved into the target.

use super::gltf::{Alpha, Map, Material, Part, Picture, Scene, Wrap};
use super::look::{self, Framing, Look};
use super::studio;
use northroom_media::gpu::Gpu;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use wgpu::util::DeviceExt;

/// The format a still, and a view off a Mac, is drawn in: sRGB-encoded numbers, blended as
/// they are, as WebGL blended three.js's.
pub const PICTURE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The format of a Mac's layer, for a view.
pub const SURFACE: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Samples a pixel.
const SAMPLES: u32 = 4;
/// The three lights of the still page: the direction towards each, and its linear colour.
const LIGHTS: [([f32; 3], [f32; 3]); 3] = [
    ([-0.5, 0.8, 1.0], [3.0, 3.1, 3.4]),
    ([0.7, 0.1, 0.6], [1.5, 1.4, 1.3]),
    ([0.0, 0.6, -1.0], [2.0, 2.0, 2.0]),
];
/// The studio's reflections are drawn at this strength.
const REFLECTIONS: f32 = 0.2;
/// The light from all round: what every surface gets, and what it gains facing up.
const AMBIENT_BASE: f32 = 0.14;
const AMBIENT_UP: f32 = 0.10;
/// The numbers of a frame's uniforms (`Frame` in the shader) and a material's (`Material`).
const FRAME_FLOATS: usize = 84;
const MATERIAL_FLOATS: usize = 68;
/// The numbers of a corner, as the vertex buffer holds it.
pub(super) const CORNER_FLOATS: usize = 18;

/// The studio's reflections and DFG table, worked out once for every renderer.
pub(super) fn lighting() -> &'static (Vec<studio::Round>, Vec<[f32; 2]>) {
    static LIGHTING: OnceLock<(Vec<studio::Round>, Vec<[f32; 2]>)> = OnceLock::new();
    LIGHTING.get_or_init(|| (studio::prefiltered(), studio::dfg()))
}

/// The renderer, made once for the app on the core's GPU device.
pub fn shared() -> Result<&'static Renderer, String> {
    static RENDERER: OnceLock<Renderer> = OnceLock::new();
    if let Some(made) = RENDERER.get() {
        return Ok(made);
    }
    let gpu = crate::gpu().map_err(|error| error.0)?;
    Ok(RENDERER.get_or_init(|| Renderer::new(gpu)))
}

/// Pipelines and the studio.
pub struct Renderer {
    gpu: Arc<Gpu>,
    frame_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    /// For a picture, then for a Mac's layer.
    pipelines: [Pipelines; 2],
    studio: wgpu::TextureView,
    studio_sampler: wgpu::Sampler,
    dfg: wgpu::TextureView,
    dfg_sampler: wgpu::Sampler,
    /// One white pixel, in sRGB and linear, for a map a material does not have.
    blank: [wgpu::TextureView; 2],
    blank_sampler: wgpu::Sampler,
}

/// A model on the GPU, with its framing.
pub struct Model {
    pub framing: Framing,
    frame: wgpu::Buffer,
    frame_bind: wgpu::BindGroup,
    parts: Vec<Drawn>,
}

struct Drawn {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    bind: wgpu::BindGroup,
    blended: bool,
    /// The middle of its corners, for drawing see-through parts back to front.
    middle: [f32; 3],
}

/// The pipelines that draw into one format.
struct Pipelines {
    /// Opaque and cut-out surfaces, both sides.
    solid: wgpu::RenderPipeline,
    /// See-through surfaces: back faces, then front faces.
    behind: wgpu::RenderPipeline,
    before: wgpu::RenderPipeline,
}

/// What a frame is drawn into before it is resolved: its samples and depths.
pub struct Canvas {
    pub size: (u32, u32),
    format: wgpu::TextureFormat,
    colour: wgpu::TextureView,
    depth: wgpu::TextureView,
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn floats_as_bytes(floats: &[f32]) -> Vec<u8> {
    floats
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// How a pipeline treats faces and what is behind them.
#[derive(Clone, Copy)]
enum Faces {
    /// Both sides, writing depth, replacing what is behind.
    Solid,
    /// One side, blended over what is behind, leaving depth as it is.
    Blended(wgpu::Face),
}

impl Renderer {
    pub fn new(gpu: Arc<Gpu>) -> Self {
        let device = &gpu.device;
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("model frame"),
            entries: &[
                uniform_entry(0),
                texture_entry(1),
                sampler_entry(2),
                texture_entry(3),
                sampler_entry(4),
            ],
        });
        let mut material_entries = vec![uniform_entry(0)];
        for map in 0..5 {
            material_entries.push(texture_entry(1 + map * 2));
            material_entries.push(sampler_entry(2 + map * 2));
        }
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("model material"),
            entries: &material_entries,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("model"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shade.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("model"),
            bind_group_layouts: &[Some(&frame_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let pipelines = [PICTURE, SURFACE].map(|format| {
            let pipeline = |faces: Faces| pipeline(device, &layout, &module, format, faces);
            Pipelines {
                solid: pipeline(Faces::Solid),
                behind: pipeline(Faces::Blended(wgpu::Face::Front)),
                before: pipeline(Faces::Blended(wgpu::Face::Back)),
            }
        });
        let (rounds, table) = lighting();
        let studio = upload_studio(&gpu, rounds);
        let dfg = upload_dfg(&gpu, table);
        let clamped = |mipmap_filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("model studio"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter,
                ..Default::default()
            })
        };
        let blank = [true, false].map(|srgb| {
            let white = Picture {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            };
            upload_picture(&gpu, &white, srgb)
        });
        Self {
            pipelines,
            frame_layout,
            material_layout,
            studio,
            studio_sampler: clamped(wgpu::MipmapFilterMode::Linear),
            dfg,
            dfg_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("model dfg"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            blank,
            blank_sampler: device.create_sampler(&Default::default()),
            gpu,
        }
    }

    /// The textures that hold what a canvas of `size` pixels draws before it is resolved.
    pub fn canvas(&self, size: (u32, u32), format: wgpu::TextureFormat) -> Canvas {
        let texture = |format, label| {
            self.gpu
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0.max(1),
                        height: size.1.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        Canvas {
            size,
            format,
            colour: texture(format, "model samples"),
            depth: texture(DEPTH, "model depth"),
        }
    }

    /// Puts `scene` on the GPU.
    pub fn upload(&self, scene: &Scene) -> Model {
        let (low, high) = scene.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
        let positions = scene
            .parts
            .iter()
            .flat_map(|part| part.corners.iter().map(|corner| &corner.position));
        let framing = Framing::of(low, high, positions);
        let device = &self.gpu.device;
        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("model frame"),
            size: (FRAME_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("model frame"),
            layout: &self.frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.studio),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.studio_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.dfg),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.dfg_sampler),
                },
            ],
        });
        let mut textures = Textures::default();
        let parts = scene
            .parts
            .iter()
            .filter(|part| !part.indices.is_empty())
            .map(|part| self.drawn(scene, part, &mut textures))
            .collect();
        Model {
            framing,
            frame,
            frame_bind,
            parts,
        }
    }

    fn drawn(&self, scene: &Scene, part: &Part, textures: &mut Textures) -> Drawn {
        let device = &self.gpu.device;
        let material = &scene.materials[part.material];
        let (floats, middle) = corner_floats(part);
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("model corners"),
            contents: &floats_as_bytes(&floats),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_bytes: Vec<u8> = part
            .indices
            .iter()
            .flat_map(|index| index.to_le_bytes())
            .collect();
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("model triangles"),
            contents: &index_bytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        Drawn {
            vertices,
            indices,
            count: part.indices.len() as u32,
            bind: self.material_bind(scene, material, part.tangents, textures),
            blended: material.alpha == Alpha::Blend,
            middle,
        }
    }

    fn material_bind(
        &self,
        scene: &Scene,
        material: &Material,
        tangents: bool,
        textures: &mut Textures,
    ) -> wgpu::BindGroup {
        let maps = [
            (material.base_map, true),
            (material.metal_rough_map, false),
            (material.normal_map, false),
            (material.occlusion_map, false),
            (material.emissive_map, true),
        ];
        let found: Vec<Option<(Map, Arc<Uploaded>)>> = maps
            .iter()
            .map(|(map, srgb)| {
                let map = (*map)?;
                let uploaded = textures.get(&self.gpu, scene, map.texture, *srgb)?;
                Some((map, uploaded))
            })
            .collect();
        let mapped: Vec<Option<Map>> = found
            .iter()
            .map(|found| found.as_ref().map(|(map, _)| *map))
            .collect();
        let uniform = material_floats(material, tangents, &mapped);
        let buffer = self
            .gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("model material"),
                contents: &floats_as_bytes(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }];
        for (slot, ((_, srgb), uploaded)) in maps.iter().zip(&found).enumerate() {
            let (view, sampler) = match uploaded {
                Some((_, uploaded)) => (&uploaded.view, &uploaded.sampler),
                None => (&self.blank[usize::from(!srgb)], &self.blank_sampler),
            };
            entries.push(wgpu::BindGroupEntry {
                binding: 1 + slot as u32 * 2,
                resource: wgpu::BindingResource::TextureView(view),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + slot as u32 * 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            });
        }
        self.gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("model material"),
                layout: &self.material_layout,
                entries: &entries,
            })
    }

    /// Records `model` at `look` into `target`, a view of `canvas.size`, cleared to `ground`
    /// (sRGB-encoded, alpha 0 for nothing).
    pub fn draw(
        &self,
        model: &Model,
        look: &Look,
        canvas: &Canvas,
        target: &wgpu::TextureView,
        ground: wgpu::Color,
    ) -> wgpu::CommandBuffer {
        let turned = model.framing.model(look);
        self.gpu.queue.write_buffer(
            &model.frame,
            0,
            &floats_as_bytes(&frame_floats(&model.framing, look)),
        );
        let mut commands = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("model"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &canvas.colour,
                    depth_slice: None,
                    resolve_target: Some(target),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(ground),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &canvas.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            let pipelines = &self.pipelines[usize::from(canvas.format == SURFACE)];
            pass.set_bind_group(0, &model.frame_bind, &[]);
            pass.set_pipeline(&pipelines.solid);
            for part in model.parts.iter().filter(|part| !part.blended) {
                draw_part(&mut pass, part);
            }
            let mut blended: Vec<&Drawn> = model.parts.iter().filter(|part| part.blended).collect();
            let depth = |part: &&Drawn| {
                let [x, y, z] = part.middle;
                turned[2] * x + turned[6] * y + turned[10] * z + turned[14]
            };
            blended.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
            for part in blended {
                pass.set_pipeline(&pipelines.behind);
                draw_part(&mut pass, part);
                pass.set_pipeline(&pipelines.before);
                draw_part(&mut pass, part);
            }
        }
        commands.finish()
    }

    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.gpu
    }
}

fn draw_part(pass: &mut wgpu::RenderPass<'_>, part: &Drawn) {
    pass.set_bind_group(1, &part.bind, &[]);
    pass.set_vertex_buffer(0, part.vertices.slice(..));
    pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
    pass.draw_indexed(0..part.count, 0, 0..1);
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    faces: Faces,
) -> wgpu::RenderPipeline {
    let attribute = |location, offset, format| wgpu::VertexAttribute {
        format,
        offset,
        shader_location: location,
    };
    let attributes = [
        attribute(0, 0, wgpu::VertexFormat::Float32x3),
        attribute(1, 12, wgpu::VertexFormat::Float32x3),
        attribute(2, 24, wgpu::VertexFormat::Float32x4),
        attribute(3, 40, wgpu::VertexFormat::Float32x2),
        attribute(4, 48, wgpu::VertexFormat::Float32x2),
        attribute(5, 56, wgpu::VertexFormat::Float32x4),
    ];
    let (cull_mode, blend, depth_write) = match faces {
        Faces::Solid => (None, None, true),
        Faces::Blended(culled) => (
            Some(culled),
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
            }),
            false,
        ),
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("model"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: (CORNER_FLOATS * 4) as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fragment"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(depth_write),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: SAMPLES,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// A part's corners as the vertex buffer holds them, and the middle of its corners, by which
/// see-through parts are drawn farthest first.
pub(super) fn corner_floats(part: &Part) -> (Vec<f32>, [f32; 3]) {
    let mut floats = Vec::with_capacity(part.corners.len() * CORNER_FLOATS);
    let mut sum = [0.0f64; 3];
    for corner in &part.corners {
        floats.extend_from_slice(&corner.position);
        floats.extend_from_slice(&corner.normal);
        floats.extend_from_slice(&corner.tangent);
        floats.extend_from_slice(&corner.uv[0]);
        floats.extend_from_slice(&corner.uv[1]);
        floats.extend_from_slice(&corner.colour);
        for (axis, total) in sum.iter_mut().enumerate() {
            *total += f64::from(corner.position[axis]);
        }
    }
    let count = part.corners.len().max(1) as f64;
    (floats, sum.map(|total| (total / count) as f32))
}

/// A frame's uniforms, as `Frame` in the shader lays them out.
pub(super) fn frame_floats(framing: &Framing, look: &Look) -> Vec<f32> {
    let mut floats = Vec::with_capacity(FRAME_FLOATS);
    floats.extend_from_slice(&framing.model(look));
    floats.extend_from_slice(&look.turn());
    floats.extend_from_slice(&look::view_projection());
    floats.extend_from_slice(&framing.cut(look));
    floats.extend_from_slice(&[
        0.0,
        0.0,
        look::camera_distance(),
        (studio::LEVELS - 1) as f32,
    ]);
    for (towards, _) in LIGHTS {
        let length = towards.iter().map(|axis| axis * axis).sum::<f32>().sqrt();
        floats.extend_from_slice(&[
            towards[0] / length,
            towards[1] / length,
            towards[2] / length,
            0.0,
        ]);
    }
    for (_, colour) in LIGHTS {
        floats.extend_from_slice(&[colour[0], colour[1], colour[2], 0.0]);
    }
    floats.extend_from_slice(&[REFLECTIONS, AMBIENT_BASE, AMBIENT_UP, 0.0]);
    floats
}

/// A material's uniforms, as `Material` in the shader lays them out, with the maps it has of
/// `maps`, in `Material::maps`'s order.
pub(super) fn material_floats(
    material: &Material,
    tangents: bool,
    maps: &[Option<Map>],
) -> Vec<f32> {
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    let cutoff = match material.alpha {
        Alpha::Mask(cutoff) => cutoff,
        Alpha::Opaque | Alpha::Blend => -1.0,
    };
    let mut floats = Vec::with_capacity(MATERIAL_FLOATS);
    floats.extend_from_slice(&material.base);
    floats.extend_from_slice(&[
        material.emissive[0],
        material.emissive[1],
        material.emissive[2],
        0.0,
    ]);
    floats.extend_from_slice(&[
        material.metallic,
        material.roughness,
        material.normal_scale,
        material.occlusion_strength,
    ]);
    floats.extend_from_slice(&[
        cutoff,
        flag(material.alpha == Alpha::Blend),
        flag(material.unlit),
        flag(tangents),
    ]);
    let [r, g, b] = material.specular_colour;
    floats.extend_from_slice(&[r, g, b, material.specular]);
    floats.extend_from_slice(&[
        material.clearcoat,
        material.clearcoat_roughness,
        material.ior,
        0.0,
    ]);
    let [r, g, b] = material.sheen_colour;
    floats.extend_from_slice(&[r, g, b, material.sheen_roughness]);
    for map in maps {
        match map {
            Some(map) => {
                let m = map.transform;
                floats.extend_from_slice(&[m[0], m[1], m[2], map.uv_set as f32]);
                floats.extend_from_slice(&[m[3], m[4], m[5], 1.0]);
            }
            None => floats.extend_from_slice(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        }
    }
    floats
}

/// A texture on the GPU with its sampler.
struct Uploaded {
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
}

/// A model's textures as they are uploaded, each once for each colour encoding it is read in.
#[derive(Default)]
struct Textures {
    uploaded: HashMap<(usize, bool), Option<Arc<Uploaded>>>,
}

impl Textures {
    fn get(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        texture: usize,
        srgb: bool,
    ) -> Option<Arc<Uploaded>> {
        self.uploaded
            .entry((texture, srgb))
            .or_insert_with(|| {
                let texture = scene.textures.get(texture)?;
                let picture = scene.pictures.get(texture.picture)?.as_ref()?;
                let view = upload_picture(gpu, picture, srgb);
                let sampler = sampler(gpu, &texture.sampler);
                Some(Arc::new(Uploaded { view, sampler }))
            })
            .clone()
    }
}

fn address(wrap: Wrap) -> wgpu::AddressMode {
    match wrap {
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
        Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
    }
}

fn sampler(gpu: &Gpu, sampler: &super::gltf::Sampler) -> wgpu::Sampler {
    let filter = |smooth: bool| {
        if smooth {
            wgpu::FilterMode::Linear
        } else {
            wgpu::FilterMode::Nearest
        }
    };
    gpu.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("model texture"),
        address_mode_u: address(sampler.wrap[0]),
        address_mode_v: address(sampler.wrap[1]),
        mag_filter: filter(sampler.smooth_up),
        min_filter: filter(sampler.smooth_down),
        mipmap_filter: if sampler.smooth_between {
            wgpu::MipmapFilterMode::Linear
        } else {
            wgpu::MipmapFilterMode::Nearest
        },
        lod_max_clamp: if sampler.mipmaps { 32.0 } else { 0.0 },
        ..Default::default()
    })
}

/// An sRGB-encoded byte in linear light.
fn to_linear(byte: u8) -> f32 {
    let value = f32::from(byte) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light as an sRGB-encoded byte.
fn to_srgb(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let encoded = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

/// `level` at half its size each way (at least one pixel), each pixel the mean of up to four;
/// colours are averaged in linear light when `srgb`.
fn halved(level: &Picture, srgb: bool, linear: &[f32; 256]) -> Picture {
    let (width, height) = ((level.width / 2).max(1), (level.height / 2).max(1));
    let rgba = (0..width * height)
        .flat_map(|at| {
            let four = block(level, at % width * 2, at / width * 2);
            std::array::from_fn::<u8, 4, _>(|channel| {
                averaged(&four, channel, srgb && channel < 3, linear)
            })
        })
        .collect();
    Picture {
        width,
        height,
        rgba,
    }
}

/// The two-by-two pixels of `level` from `x`, `y`, the edge repeated where it ends.
fn block(level: &Picture, x: u32, y: u32) -> [&[u8]; 4] {
    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| {
        let (sx, sy) = (
            (x + dx).min(level.width - 1),
            (y + dy).min(level.height - 1),
        );
        let at = ((sy * level.width + sx) * 4) as usize;
        &level.rgba[at..at + 4]
    })
}

/// The mean of `channel` over `four` pixels; in linear light when it is an sRGB `colour`.
fn averaged(four: &[&[u8]; 4], channel: usize, colour: bool, linear: &[f32; 256]) -> u8 {
    let value = |pixel: &&[u8]| {
        let byte = pixel[channel];
        if colour {
            linear[usize::from(byte)]
        } else {
            f32::from(byte) / 255.0
        }
    };
    let mean = four.iter().map(value).sum::<f32>() / 4.0;
    if colour {
        to_srgb(mean)
    } else {
        (mean * 255.0).round() as u8
    }
}

/// `picture` with its smaller copies down to one pixel, the first no larger than `largest`.
pub(super) fn mip_levels(picture: &Picture, srgb: bool, largest: u32) -> Vec<Picture> {
    let linear: [f32; 256] = std::array::from_fn(|byte| to_linear(byte as u8));
    let mut level = picture.clone();
    while level.width.max(level.height) > largest {
        level = halved(&level, srgb, &linear);
    }
    let mut levels = vec![level];
    while let Some(last) = levels
        .last()
        .filter(|last| last.width > 1 || last.height > 1)
    {
        let next = halved(last, srgb, &linear);
        levels.push(next);
    }
    levels
}

fn upload_picture(gpu: &Gpu, picture: &Picture, srgb: bool) -> wgpu::TextureView {
    let largest = gpu.device.limits().max_texture_dimension_2d;
    let levels = mip_levels(picture, srgb, largest);
    let format = if srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("model picture"),
        size: wgpu::Extent3d {
            width: levels[0].width,
            height: levels[0].height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (mip, level) in levels.iter().enumerate() {
        write_level(
            gpu,
            &texture,
            mip as u32,
            (level.width, level.height),
            &level.rgba,
            4,
        );
    }
    texture.create_view(&Default::default())
}

fn write_level(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    mip: u32,
    size: (u32, u32),
    bytes: &[u8],
    pixel_bytes: u32,
) {
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: mip,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * pixel_bytes),
            rows_per_image: Some(size.1),
        },
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
    );
}

/// The studio's reflections as one texture, each roughness a smaller copy, in half floats.
fn upload_studio(gpu: &Gpu, rounds: &[studio::Round]) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("model studio"),
        size: wgpu::Extent3d {
            width: studio::WIDTH as u32,
            height: studio::HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: rounds.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (mip, round) in rounds.iter().enumerate() {
        let bytes: Vec<u8> = round
            .rgb
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 1.0])
            .flat_map(|value| studio::half(value).to_le_bytes())
            .collect();
        let size = (round.width as u32, round.height as u32);
        write_level(gpu, &texture, mip as u32, size, &bytes, 8);
    }
    texture.create_view(&Default::default())
}

/// The DFG table as a texture of two half floats a cell.
fn upload_dfg(gpu: &Gpu, table: &[[f32; 2]]) -> wgpu::TextureView {
    let side = studio::DFG_SIDE as u32;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("model dfg"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bytes: Vec<u8> = table
        .iter()
        .flatten()
        .flat_map(|value| studio::half(*value).to_le_bytes())
        .collect();
    write_level(gpu, &texture, 0, (side, side), &bytes, 4);
    texture.create_view(&Default::default())
}

/// What `commands` draw into `texture`, `size` pixels large: its pixels, row by row.
pub fn read_back(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    size: (u32, u32),
    commands: wgpu::CommandBuffer,
) -> Result<Vec<u8>, String> {
    copied(gpu, texture, &copy_buffer(gpu, size), size, commands)
}

/// A texture to draw into and the buffer it is read back through, both kept for the next frame.
pub struct ReadBack {
    texture: wgpu::Texture,
    target: wgpu::TextureView,
    buffer: wgpu::Buffer,
    size: (u32, u32),
}

impl ReadBack {
    pub fn new(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> Self {
        let texture = target(gpu, size, format);
        Self {
            target: texture.create_view(&Default::default()),
            texture,
            buffer: copy_buffer(gpu, size),
            size,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// What to draw into.
    pub fn target(&self) -> &wgpu::TextureView {
        &self.target
    }

    /// What `commands` drew into the target, row by row.
    pub fn read(&self, gpu: &Gpu, commands: wgpu::CommandBuffer) -> Result<Vec<u8>, String> {
        copied(gpu, &self.texture, &self.buffer, self.size, commands)
    }
}

/// The bytes of a row in a buffer a texture `width` pixels wide is copied to.
fn row_bytes(width: u32) -> u32 {
    (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

fn copy_buffer(gpu: &Gpu, size: (u32, u32)) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("read back"),
        size: u64::from(row_bytes(size.0)) * u64::from(size.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    })
}

fn copied(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    buffer: &wgpu::Buffer,
    size: (u32, u32),
    commands: wgpu::CommandBuffer,
) -> Result<Vec<u8>, String> {
    let row_bytes = row_bytes(size.0);
    let mut copy = gpu.device.create_command_encoder(&Default::default());
    copy.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
    );
    let submission = {
        let _drawing = crate::drawing();
        gpu.queue.submit([commands, copy.finish()])
    };
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.wait_for(Some(submission)).map_err(|error| error.0)?;
    let mut pixels = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    {
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|error| format!("read the picture back: {error}"))?;
        for row in mapped.chunks(row_bytes as usize) {
            pixels.extend_from_slice(&row[..(size.0 * 4) as usize]);
        }
    }
    buffer.unmap();
    Ok(pixels)
}

/// A texture of `size` to draw into and read back.
pub fn target(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("model target"),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_copies_go_down_to_one_pixel_and_average_colour_in_linear_light() {
        let picture = Picture {
            width: 4,
            height: 2,
            rgba: [[0, 0, 0, 255], [255, 255, 255, 255]].repeat(4).concat(),
        };
        let levels = mip_levels(&picture, true, 8192);
        let sizes: Vec<(u32, u32)> = levels
            .iter()
            .map(|level| (level.width, level.height))
            .collect();
        assert_eq!(sizes, [(4, 2), (2, 1), (1, 1)]);
        // Black and white averaged in linear light are a light grey, not 128.
        assert_eq!(levels[1].rgba[0], to_srgb(0.5));
        assert!(levels[1].rgba[0] > 180);
        let plain = mip_levels(&picture, false, 8192);
        assert_eq!(plain[1].rgba[0], 128);
        let capped = mip_levels(&picture, false, 2);
        assert_eq!((capped[0].width, capped[0].height), (2, 1));
    }

    #[test]
    fn a_frame_and_a_material_fill_their_uniforms_exactly() {
        let framing = Framing::of([0.0; 3], [1.0; 3], [[0.0f32; 3], [1.0; 3]].iter());
        assert_eq!(frame_floats(&framing, &Look::rest()).len(), FRAME_FLOATS);
        let floats = material_floats(&Material::default(), false, &[None, None, None, None, None]);
        assert_eq!(floats.len(), MATERIAL_FLOATS);
    }
}
