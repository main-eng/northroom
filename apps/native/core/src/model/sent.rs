//! A model as a paired device draws it itself (ADR-0016), so it turns under the person's
//! finger at the phone's own pace, wherever the phone is: everything this computer's renderer
//! puts on its GPU (`draw`), ready to draw, and the shader it draws with, translated for Metal
//! from the same source (`shade.wgsl`) by the translator wgpu runs on a Mac, so the phone draws
//! what the computer draws and its still does not jump when the model begins to turn.
//!
//! What is sent, one file a device reads a piece at a time: four bytes, the length of a JSON
//! head, little-endian; the head; then the data the head places, each part of it from a
//! multiple of four bytes. The head holds the shader and its two functions; the framing as
//! numbers (`look::Framing::numbers`); the frame's uniforms at rest, which a device changes
//! only where the turn, zoom and move go; the studio's reflections, each roughness a level of
//! half floats, and the DFG table; the textures, each a PNG of the picture the renderer reads
//! with how it is sampled; and the parts, each its corners and triangles, its material's
//! uniforms, the texture of each of its maps and whether it is see-through.

use super::draw::{corner_floats, frame_floats, lighting, material_floats, mip_levels};
use super::gltf::{Alpha, Map, Scene, Wrap};
use super::look::{Framing, Look};
use super::{studio, Undrawn};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

/// The most a model is sent as: one larger shows its still alone.
pub const SENT_MOST_BYTES: usize = 256 * 1024 * 1024;
/// A texture's longest side as it is sent: a larger picture is halved until it fits, as the
/// renderer makes its smaller copies, since a phone's screen shows no more and holds less.
const TEXTURE_SIDE_MOST: u32 = 2048;

/// The shader, translated for Metal, and the names its two functions have there.
#[derive(Clone, Debug, Serialize)]
pub struct Shader {
    pub source: String,
    pub vertex: String,
    pub fragment: String,
}

/// Where a run of data stands after the head: its offset and length in bytes.
type Span = [usize; 2];

#[derive(Serialize)]
struct Head<'a> {
    shader: &'a Shader,
    framing: [f32; 7],
    frame: Vec<f32>,
    studio: Vec<Level>,
    dfg: Level,
    textures: Vec<Sent>,
    parts: Vec<SentPart>,
}

/// A level of the studio's reflections, or the DFG table: where its half floats are and its
/// size.
#[derive(Serialize)]
struct Level {
    data: Span,
    width: usize,
    height: usize,
}

/// A texture as it is sent: its picture as a PNG, whether it is read as sRGB, and how it is
/// sampled.
#[derive(Serialize)]
struct Sent {
    png: Span,
    srgb: bool,
    wrap: [&'static str; 2],
    smooth_up: bool,
    smooth_down: bool,
    mipmaps: bool,
    smooth_between: bool,
}

#[derive(Serialize)]
struct SentPart {
    corners: Span,
    indices: Span,
    count: usize,
    material: Vec<f32>,
    /// The texture of each map, by its place in `textures`; -1 for none.
    maps: [i64; 5],
    blended: bool,
    middle: [f32; 3],
}

/// The data after the head, each run from a multiple of four bytes.
#[derive(Default)]
struct Data(Vec<u8>);

impl Data {
    fn put(&mut self, bytes: &[u8]) -> Span {
        while !self.0.len().is_multiple_of(4) {
            self.0.push(0);
        }
        let at = self.0.len();
        self.0.extend_from_slice(bytes);
        [at, bytes.len()]
    }

    fn floats(&mut self, floats: &[f32]) -> Span {
        let bytes: Vec<u8> = floats
            .iter()
            .flat_map(|float| float.to_le_bytes())
            .collect();
        self.put(&bytes)
    }

    fn halves(&mut self, values: impl Iterator<Item = f32>) -> Span {
        let bytes: Vec<u8> = values
            .flat_map(|value| studio::half(value).to_le_bytes())
            .collect();
        self.put(&bytes)
    }
}

/// The shader for Metal, translated once.
pub fn shader() -> Result<&'static Shader, Undrawn> {
    static SHADER: OnceLock<Result<Shader, String>> = OnceLock::new();
    SHADER
        .get_or_init(translate)
        .as_ref()
        .map_err(|why| Undrawn(why.clone()))
}

/// `shade.wgsl` as Metal's shading language, its resources at the slots a device binds them
/// to: the frame's uniforms at buffer 0 and the material's at buffer 1; the studio and the DFG
/// table at textures and samplers 0 and 1, and the five maps at 2 to 6. The corners come in as
/// the vertex stage's input, which a device reads from buffer 2.
fn translate() -> Result<Shader, String> {
    use naga::back::msl;
    let module = naga::front::wgsl::parse_str(include_str!("shade.wgsl"))
        .map_err(|error| format!("the shader did not read: {error}"))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|error| format!("the shader is not valid: {error:?}"))?;
    let slot = |group: u32, binding: u32| naga::ResourceBinding { group, binding };
    let mut resources = std::collections::BTreeMap::new();
    let buffer = |at: u8| msl::BindTarget {
        buffer: Some(at),
        ..Default::default()
    };
    let texture = |at: u8| msl::BindTarget {
        texture: Some(at),
        ..Default::default()
    };
    let sampler = |at: u8| msl::BindTarget {
        sampler: Some(msl::BindSamplerTarget::Resource(at)),
        ..Default::default()
    };
    resources.insert(slot(0, 0), buffer(0));
    resources.insert(slot(1, 0), buffer(1));
    for (index, binding) in [1u32, 3].into_iter().enumerate() {
        resources.insert(slot(0, binding), texture(index as u8));
        resources.insert(slot(0, binding + 1), sampler(index as u8));
    }
    for map in 0..5u8 {
        let binding = 1 + u32::from(map) * 2;
        resources.insert(slot(1, binding), texture(2 + map));
        resources.insert(slot(1, binding + 1), sampler(2 + map));
    }
    let entry = msl::EntryPointResources {
        resources,
        ..Default::default()
    };
    let options = msl::Options {
        lang_version: (2, 4),
        per_entry_point_map: ["vertex", "fragment"]
            .into_iter()
            .map(|name| (name.to_owned(), entry.clone()))
            .collect(),
        ..Default::default()
    };
    // The corners come through the vertex stage's own input, which a device describes.
    let pipeline = msl::PipelineOptions::default();
    let (source, translated) = msl::write_string(&module, &info, &options, &pipeline)
        .map_err(|error| format!("the shader did not translate: {error}"))?;
    let named = |at: usize| {
        translated
            .entry_point_names
            .get(at)
            .and_then(|name| name.as_ref().ok())
            .cloned()
            .ok_or_else(|| "the shader names no function".to_owned())
    };
    let (vertex, fragment) = match module.entry_points.first().map(|entry| entry.stage) {
        Some(naga::ShaderStage::Vertex) => (named(0)?, named(1)?),
        _ => (named(1)?, named(0)?),
    };
    Ok(Shader {
        source,
        vertex,
        fragment,
    })
}

fn wrap_word(wrap: Wrap) -> &'static str {
    match wrap {
        Wrap::Repeat => "repeat",
        Wrap::Clamp => "clamp",
        Wrap::Mirror => "mirror",
    }
}

/// The model at `path` as a device draws it; `Undrawn` when it cannot be read or is larger
/// than a device is sent.
pub fn sent(path: &Path) -> Result<Vec<u8>, Undrawn> {
    let scene = super::scene(path)?;
    let shader = shader()?;
    let (low, high) = scene.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let positions = scene
        .parts
        .iter()
        .flat_map(|part| part.corners.iter().map(|corner| &corner.position));
    let framing = Framing::of(low, high, positions);
    let mut data = Data::default();
    let (rounds, table) = lighting();
    let studio = rounds
        .iter()
        .map(|round| Level {
            data: data.halves(
                round
                    .rgb
                    .iter()
                    .flat_map(|[red, green, blue]| [*red, *green, *blue, 1.0]),
            ),
            width: round.width,
            height: round.height,
        })
        .collect();
    let dfg = Level {
        data: data.halves(table.iter().flatten().copied()),
        width: studio::DFG_SIDE,
        height: studio::DFG_SIDE,
    };
    let mut textures = Textures::default();
    let parts = scene
        .parts
        .iter()
        .filter(|part| !part.indices.is_empty())
        .map(|part| {
            let material = &scene.materials[part.material];
            let slots = [
                (material.base_map, true),
                (material.metal_rough_map, false),
                (material.normal_map, false),
                (material.occlusion_map, false),
                (material.emissive_map, true),
            ];
            let mut maps = [-1i64; 5];
            let mut mapped: [Option<Map>; 5] = [None; 5];
            for (slot, (map, srgb)) in slots.iter().enumerate() {
                let Some(map) = map else { continue };
                if let Some(at) = textures.get(&scene, map.texture, *srgb, &mut data) {
                    maps[slot] = at as i64;
                    mapped[slot] = Some(*map);
                }
            }
            let (corners, middle) = corner_floats(part);
            let indices: Vec<u8> = part
                .indices
                .iter()
                .flat_map(|at| at.to_le_bytes())
                .collect();
            SentPart {
                corners: data.floats(&corners),
                indices: data.put(&indices),
                count: part.indices.len(),
                material: material_floats(material, part.tangents, &mapped),
                maps,
                blended: material.alpha == Alpha::Blend,
                middle,
            }
        })
        .collect();
    let head = Head {
        shader,
        framing: framing.numbers(),
        frame: frame_floats(&framing, &Look::rest()),
        studio,
        dfg,
        textures: textures.sent,
        parts,
    };
    let head = serde_json::to_vec(&head).map_err(|error| Undrawn(error.to_string()))?;
    let length = u32::try_from(head.len()).map_err(|_| Undrawn("the head is too long".into()))?;
    let mut sent = Vec::with_capacity(4 + head.len() + data.0.len());
    sent.extend_from_slice(&length.to_le_bytes());
    sent.extend_from_slice(&head);
    sent.extend_from_slice(&data.0);
    if sent.len() > SENT_MOST_BYTES {
        return Err(Undrawn(
            "the model is larger than a device is sent".to_owned(),
        ));
    }
    Ok(sent)
}

/// The textures sent, each once for each colour encoding it is read in, as the renderer
/// uploads them.
#[derive(Default)]
struct Textures {
    placed: HashMap<(usize, bool), Option<usize>>,
    sent: Vec<Sent>,
}

impl Textures {
    fn get(&mut self, scene: &Scene, texture: usize, srgb: bool, data: &mut Data) -> Option<usize> {
        if let Some(placed) = self.placed.get(&(texture, srgb)) {
            return *placed;
        }
        let placed = scene.textures.get(texture).and_then(|texture| {
            let picture = scene.pictures.get(texture.picture)?.as_ref()?;
            let level = mip_levels(picture, srgb, TEXTURE_SIDE_MOST).swap_remove(0);
            let png = crate::deck::picture::encode_png(level.width, level.height, &level.rgba);
            let sampler = texture.sampler;
            self.sent.push(Sent {
                png: data.put(&png),
                srgb,
                wrap: sampler.wrap.map(wrap_word),
                smooth_up: sampler.smooth_up,
                smooth_down: sampler.smooth_down,
                mipmaps: sampler.mipmaps,
                smooth_between: sampler.smooth_between,
            });
            Some(self.sent.len() - 1)
        });
        self.placed.insert((texture, srgb), placed);
        placed
    }
}

#[cfg(test)]
mod tests {
    use super::super::draw;
    use super::*;

    #[test]
    fn the_shader_translates_for_metal_with_its_resources_where_a_device_binds_them() {
        let shader = shader().expect("the shader translates");
        assert!(shader.source.contains("#include <metal_stdlib>"));
        assert_ne!(shader.vertex, shader.fragment);
        // The frame's uniforms at buffer 0 and the material's at buffer 1.
        assert!(shader.source.contains("[[buffer(0)]]"), "{}", shader.source);
        assert!(shader.source.contains("[[buffer(1)]]"));
        assert!(shader.source.contains("[[texture(6)]]"));
        assert!(shader.source.contains("[[sampler(6)]]"));
    }

    #[test]
    fn a_model_is_sent_as_a_head_and_the_data_it_places() {
        let folder = tempfile::tempdir().unwrap();
        let cube = folder.path().join("Cube.stl");
        let mesh = crate::mesh::Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            colours: None,
            triangles: vec![[0, 1, 2]],
        };
        let glb = folder.path().join("Cube.glb");
        std::fs::write(&glb, crate::mesh::write_glb(&mesh)).unwrap();
        let sent = match sent(&glb) {
            Ok(sent) => sent,
            Err(Undrawn(why)) => panic!("{why}"),
        };
        let length = u32::from_le_bytes(sent[..4].try_into().unwrap()) as usize;
        let head: serde_json::Value = serde_json::from_slice(&sent[4..4 + length]).unwrap();
        assert_eq!(head["frame"].as_array().unwrap().len(), 84);
        assert_eq!(head["framing"].as_array().unwrap().len(), 7);
        assert_eq!(head["studio"].as_array().unwrap().len(), studio::LEVELS);
        let part = &head["parts"][0];
        assert_eq!(part["count"], 3);
        assert_eq!(part["material"].as_array().unwrap().len(), 68);
        assert_eq!(part["maps"], serde_json::json!([-1, -1, -1, -1, -1]));
        let [at, bytes] = [
            part["corners"][0].as_u64().unwrap(),
            part["corners"][1].as_u64().unwrap(),
        ];
        assert_eq!(at % 4, 0);
        assert_eq!(bytes as usize, 3 * draw::CORNER_FLOATS * 4);
        assert!(4 + length + (at + bytes) as usize <= sent.len());
        assert!(!cube.exists());
    }
}
