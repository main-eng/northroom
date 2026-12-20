//! A binary glTF model (`.glb`) read into Northroom's own types (`Scene`) for the renderer
//! (`draw`). It follows the glTF 2.0 specification, and three.js's reader where the
//! specification leaves a choice, since three.js drew the stills until 2026-12-19.
//!
//! The model is laid out once, in its own space: each node's transform, a skin's joints where
//! its nodes put them and a mesh's morph targets at their default weights are worked into the
//! corners, so the renderer draws plain triangles. A primitive without normals is given its
//! faces' normals, which is how three.js shades it (flat). Points and lines are left out, as are
//! animations, cameras and lights the file names.
//!
//! Every count, offset and index is checked against what is there: a model is a file from
//! anyone. `pack` has gathered every buffer into the one binary chunk and every picture into a
//! buffer view.

use serde::Deserialize;
use std::collections::HashMap;

/// The most corners one primitive may have, so a damaged count can't ask for all memory.
const CORNERS_MAX: usize = 1 << 24;
/// The most corners a whole model may have once laid out.
const MODEL_CORNERS_MAX: usize = 1 << 26;
/// glTF's component types.
const BYTE: u32 = 5120;
const UNSIGNED_BYTE: u32 = 5121;
const SHORT: u32 = 5122;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;
const FLOAT: u32 = 5126;
/// glTF's primitive modes that draw triangles.
const TRIANGLES: u32 = 4;
const TRIANGLE_STRIP: u32 = 5;
const TRIANGLE_FAN: u32 = 6;
/// glTF's sampler numbers.
const NEAREST: u32 = 9728;
const LINEAR: u32 = 9729;
const NEAREST_MIPMAP_NEAREST: u32 = 9984;
const NEAREST_MIPMAP_LINEAR: u32 = 9986;
const LINEAR_MIPMAP_LINEAR: u32 = 9987;
const CLAMP_TO_EDGE: u32 = 33071;
const MIRRORED_REPEAT: u32 = 33648;
/// Extensions read here, so a model that requires only these is drawn. The rest of what three.js
/// reads is drawn without (`KHR_materials_transmission` as an opaque surface, for one), and a
/// model that requires something else is refused, as three.js refused it.
const READ_EXTENSIONS: [&str; 10] = [
    "KHR_materials_unlit",
    "KHR_materials_emissive_strength",
    "KHR_materials_ior",
    "KHR_materials_specular",
    "KHR_materials_clearcoat",
    "KHR_materials_sheen",
    "KHR_texture_transform",
    "KHR_mesh_quantization",
    "EXT_texture_webp",
    "EXT_texture_avif",
];

/// Why a model could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// Not a binary glTF 2.0 file.
    NotGlb,
    /// Its JSON did not read, with why.
    Json(String),
    /// It needs an extension not read here.
    Needs(String),
    /// A part of it names data that is not there, with which part.
    Damaged(String),
    /// It has no scene to draw.
    NoScene,
    /// Its scene has no triangles.
    Empty,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotGlb => formatter.write_str("not a binary glTF 2.0 file"),
            Self::Json(why) => write!(formatter, "its JSON does not read: {why}"),
            Self::Needs(extension) => write!(formatter, "it needs {extension}, not read here"),
            Self::Damaged(what) => write!(formatter, "{what} names data that is not there"),
            Self::NoScene => formatter.write_str("it has no scene"),
            Self::Empty => formatter.write_str("the model has no vertices"),
        }
    }
}

fn damaged<T>(what: impl Into<String>) -> Result<T, Unreadable> {
    Err(Unreadable::Damaged(what.into()))
}

// MARK: What is read

/// A model laid out in its own space, ready to draw.
#[derive(Debug, Default)]
pub struct Scene {
    pub parts: Vec<Part>,
    /// The file's materials, then glTF's default one for parts that name none.
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// Decoded pictures; `None` where the system could not decode one.
    pub pictures: Vec<Option<Picture>>,
}

impl Scene {
    /// The smallest box holding every corner, as its lowest and highest corner.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut corners = self.parts.iter().flat_map(|part| &part.corners);
        let first = corners.next()?.position;
        Some(corners.fold((first, first), |(low, high), corner| {
            (
                std::array::from_fn(|axis| low[axis].min(corner.position[axis])),
                std::array::from_fn(|axis| high[axis].max(corner.position[axis])),
            )
        }))
    }
}

/// One primitive's triangles, in the model's space, with one material.
#[derive(Debug, Default)]
pub struct Part {
    pub corners: Vec<Corner>,
    /// Three corners to a triangle.
    pub indices: Vec<u32>,
    pub material: usize,
    /// The corners carry the file's tangents; otherwise the renderer works them out.
    pub tangents: bool,
}

/// A corner of a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// The direction and handedness (w) of the texture's u, when the file gives it.
    pub tangent: [f32; 4],
    /// Texture coordinates of sets 0 and 1.
    pub uv: [[f32; 2]; 2],
    /// Linear RGBA, white when the file gives no colour.
    pub colour: [f32; 4],
}

impl Default for Corner {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            uv: [[0.0; 2]; 2],
            colour: [1.0; 4],
        }
    }
}

/// How a material's alpha is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alpha {
    Opaque,
    /// Drawn where alpha reaches the cutoff, not at all elsewhere.
    Mask(f32),
    /// Blended over what is behind it.
    Blend,
}

/// A texture as a material uses it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map {
    pub texture: usize,
    /// Which set of texture coordinates it reads: 0 or 1.
    pub uv_set: usize,
    /// `KHR_texture_transform` as the two rows of a 2×3 matrix: u' = m0·u + m1·v + m2 and
    /// v' = m3·u + m4·v + m5.
    pub transform: [f32; 6],
}

/// A material, metallic-roughness with the extensions read here.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Linear RGBA.
    pub base: [f32; 4],
    pub base_map: Option<Map>,
    pub metallic: f32,
    pub roughness: f32,
    pub metal_rough_map: Option<Map>,
    pub normal_map: Option<Map>,
    pub normal_scale: f32,
    pub occlusion_map: Option<Map>,
    pub occlusion_strength: f32,
    /// Linear RGB, with `KHR_materials_emissive_strength` worked in.
    pub emissive: [f32; 3],
    pub emissive_map: Option<Map>,
    pub alpha: Alpha,
    /// `KHR_materials_unlit`: its colour as it is, lit by nothing.
    pub unlit: bool,
    pub ior: f32,
    pub specular: f32,
    pub specular_colour: [f32; 3],
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub sheen_colour: [f32; 3],
    pub sheen_roughness: f32,
}

impl Default for Material {
    /// glTF's material for a primitive that names none: white, fully metallic and rough.
    fn default() -> Self {
        Self {
            base: [1.0; 4],
            base_map: None,
            metallic: 1.0,
            roughness: 1.0,
            metal_rough_map: None,
            normal_map: None,
            normal_scale: 1.0,
            occlusion_map: None,
            occlusion_strength: 1.0,
            emissive: [0.0; 3],
            emissive_map: None,
            alpha: Alpha::Opaque,
            unlit: false,
            ior: 1.5,
            specular: 1.0,
            specular_colour: [1.0; 3],
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_colour: [0.0; 3],
            sheen_roughness: 0.0,
        }
    }
}

/// How a texture's edges repeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    Repeat,
    Clamp,
    Mirror,
}

/// How a texture is sampled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sampler {
    /// Along u, then v.
    pub wrap: [Wrap; 2],
    /// Pixels are blended when magnified, not picked.
    pub smooth_up: bool,
    /// Pixels are blended when minified.
    pub smooth_down: bool,
    /// Smaller copies (mipmaps) are read when minified.
    pub mipmaps: bool,
    /// The two nearest copies are blended.
    pub smooth_between: bool,
}

impl Default for Sampler {
    /// three.js's sampler where the file names none: repeating, blended, with mipmaps.
    fn default() -> Self {
        Self {
            wrap: [Wrap::Repeat; 2],
            smooth_up: true,
            smooth_down: true,
            mipmaps: true,
            smooth_between: true,
        }
    }
}

/// A picture with a sampler.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Texture {
    pub picture: usize,
    pub sampler: Sampler,
}

/// A decoded picture: 8-bit RGBA with straight alpha, rows top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

// MARK: The file's JSON

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Document {
    scene: Option<usize>,
    scenes: Vec<SceneJson>,
    nodes: Vec<Node>,
    meshes: Vec<MeshJson>,
    accessors: Vec<Accessor>,
    buffer_views: Vec<BufferView>,
    buffers: Vec<serde_json::Value>,
    materials: Vec<MaterialJson>,
    textures: Vec<TextureJson>,
    images: Vec<ImageJson>,
    samplers: Vec<SamplerJson>,
    skins: Vec<Skin>,
    extensions_required: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SceneJson {
    nodes: Vec<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Node {
    children: Vec<usize>,
    mesh: Option<usize>,
    skin: Option<usize>,
    matrix: Option<[f32; 16]>,
    translation: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<[f32; 3]>,
    weights: Option<Vec<f32>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MeshJson {
    primitives: Vec<Primitive>,
    weights: Vec<f32>,
}

#[derive(Deserialize)]
#[serde(default)]
struct Primitive {
    attributes: HashMap<String, usize>,
    indices: Option<usize>,
    material: Option<usize>,
    mode: u32,
    targets: Vec<HashMap<String, usize>>,
}

impl Default for Primitive {
    fn default() -> Self {
        Self {
            attributes: HashMap::new(),
            indices: None,
            material: None,
            mode: TRIANGLES,
            targets: Vec::new(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Accessor {
    buffer_view: Option<usize>,
    byte_offset: usize,
    component_type: u32,
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    shape: String,
    sparse: Option<Sparse>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Sparse {
    count: usize,
    indices: SparseIndices,
    values: SparseValues,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SparseIndices {
    buffer_view: usize,
    byte_offset: usize,
    component_type: u32,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SparseValues {
    buffer_view: usize,
    byte_offset: usize,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BufferView {
    buffer: usize,
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Skin {
    inverse_bind_matrices: Option<usize>,
    joints: Vec<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TextureInfo {
    index: usize,
    tex_coord: usize,
    scale: Option<f32>,
    strength: Option<f32>,
    extensions: TextureInfoExtensions,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TextureInfoExtensions {
    #[serde(rename = "KHR_texture_transform")]
    transform: Option<TextureTransform>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct TextureTransform {
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
    tex_coord: Option<usize>,
}

impl Default for TextureTransform {
    fn default() -> Self {
        Self {
            offset: [0.0; 2],
            rotation: 0.0,
            scale: [1.0; 2],
            tex_coord: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct MaterialJson {
    pbr_metallic_roughness: Pbr,
    normal_texture: Option<TextureInfo>,
    occlusion_texture: Option<TextureInfo>,
    emissive_texture: Option<TextureInfo>,
    emissive_factor: [f32; 3],
    alpha_mode: String,
    alpha_cutoff: f32,
    extensions: MaterialExtensions,
}

impl Default for MaterialJson {
    fn default() -> Self {
        Self {
            pbr_metallic_roughness: Pbr::default(),
            normal_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
            emissive_factor: [0.0; 3],
            alpha_mode: "OPAQUE".to_owned(),
            alpha_cutoff: 0.5,
            extensions: MaterialExtensions::default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Pbr {
    base_color_factor: [f32; 4],
    base_color_texture: Option<TextureInfo>,
    metallic_factor: f32,
    roughness_factor: f32,
    metallic_roughness_texture: Option<TextureInfo>,
}

impl Default for Pbr {
    fn default() -> Self {
        Self {
            base_color_factor: [1.0; 4],
            base_color_texture: None,
            metallic_factor: 1.0,
            roughness_factor: 1.0,
            metallic_roughness_texture: None,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MaterialExtensions {
    #[serde(rename = "KHR_materials_unlit")]
    unlit: Option<serde_json::Value>,
    #[serde(rename = "KHR_materials_emissive_strength")]
    emissive_strength: Option<EmissiveStrength>,
    #[serde(rename = "KHR_materials_ior")]
    ior: Option<Ior>,
    #[serde(rename = "KHR_materials_specular")]
    specular: Option<Specular>,
    #[serde(rename = "KHR_materials_clearcoat")]
    clearcoat: Option<Clearcoat>,
    #[serde(rename = "KHR_materials_sheen")]
    sheen: Option<Sheen>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct EmissiveStrength {
    emissive_strength: f32,
}

impl Default for EmissiveStrength {
    fn default() -> Self {
        Self {
            emissive_strength: 1.0,
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct Ior {
    ior: f32,
}

impl Default for Ior {
    fn default() -> Self {
        Self { ior: 1.5 }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Specular {
    specular_factor: f32,
    specular_color_factor: [f32; 3],
}

impl Default for Specular {
    fn default() -> Self {
        Self {
            specular_factor: 1.0,
            specular_color_factor: [1.0; 3],
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Clearcoat {
    clearcoat_factor: f32,
    clearcoat_roughness_factor: f32,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Sheen {
    sheen_color_factor: [f32; 3],
    sheen_roughness_factor: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TextureJson {
    source: Option<usize>,
    sampler: Option<usize>,
    extensions: HashMap<String, SourceOnly>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SourceOnly {
    source: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ImageJson {
    buffer_view: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SamplerJson {
    mag_filter: Option<u32>,
    min_filter: Option<u32>,
    wrap_s: Option<u32>,
    wrap_t: Option<u32>,
}

// MARK: Reading

/// The JSON and binary chunk of a `.glb`.
fn chunks(glb: &[u8]) -> Result<(&[u8], &[u8]), Unreadable> {
    let word = |at: usize| -> Option<usize> {
        Some(u32::from_le_bytes(glb.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let well_formed = glb.get(..4) == Some(b"glTF")
        && word(4) == Some(2)
        && word(8).is_some_and(|length| length <= glb.len())
        && glb.get(16..20) == Some(b"JSON");
    if !well_formed {
        return Err(Unreadable::NotGlb);
    }
    let json_end = word(12)
        .and_then(|length| length.checked_add(20))
        .filter(|end| *end <= glb.len())
        .ok_or(Unreadable::NotGlb)?;
    let json = &glb[20..json_end];
    let binary = match (word(json_end), glb.get(json_end + 4..json_end + 8)) {
        (Some(length), Some(b"BIN\0")) => glb
            .get(json_end + 8..json_end + 8 + length)
            .ok_or(Unreadable::NotGlb)?,
        _ => &[],
    };
    Ok((json, binary))
}

/// Reads `glb` into a scene, decoding its pictures with `decode`.
pub fn read(glb: &[u8], decode: impl Fn(&[u8]) -> Option<Picture>) -> Result<Scene, Unreadable> {
    let (json, binary) = chunks(glb)?;
    let document: Document =
        serde_json::from_slice(json).map_err(|error| Unreadable::Json(error.to_string()))?;
    if let Some(needed) = document
        .extensions_required
        .iter()
        .find(|extension| !READ_EXTENSIONS.contains(&extension.as_str()))
    {
        return Err(Unreadable::Needs(needed.clone()));
    }
    if document.buffers.len() > 1 {
        return damaged("a buffer beside the binary chunk");
    }
    let reader = Reader {
        document: &document,
        binary,
    };
    let mut scene = Scene {
        pictures: reader.pictures(&decode),
        textures: reader.textures(),
        materials: document.materials.iter().map(material).collect(),
        parts: Vec::new(),
    };
    scene.materials.push(Material::default());
    reader.lay_out(&mut scene)?;
    if scene.parts.iter().all(|part| part.indices.is_empty()) {
        return Err(Unreadable::Empty);
    }
    Ok(scene)
}

struct Reader<'a> {
    document: &'a Document,
    binary: &'a [u8],
}

/// How many numbers an accessor of `shape` holds per element.
fn components_of(shape: &str) -> Option<usize> {
    Some(match shape {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        _ => return None,
    })
}

/// The size in bytes of one number of `component_type`.
fn component_bytes(component_type: u32) -> Option<usize> {
    Some(match component_type {
        BYTE | UNSIGNED_BYTE => 1,
        SHORT | UNSIGNED_SHORT => 2,
        UNSIGNED_INT | FLOAT => 4,
        _ => return None,
    })
}

/// One number of `component_type` at the start of `bytes`, scaled to 0 to 1 (or -1 to 1) when
/// `normalized`, as glTF says.
fn number(bytes: &[u8], component_type: u32, normalized: bool) -> f32 {
    let raw = match component_type {
        BYTE => f32::from(bytes[0] as i8),
        UNSIGNED_BYTE => f32::from(bytes[0]),
        SHORT => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])),
        UNSIGNED_SHORT => f32::from(u16::from_le_bytes([bytes[0], bytes[1]])),
        UNSIGNED_INT => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32,
        _ => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
    };
    if !normalized {
        return raw;
    }
    match component_type {
        BYTE => (raw / 127.0).max(-1.0),
        UNSIGNED_BYTE => raw / 255.0,
        SHORT => (raw / 32767.0).max(-1.0),
        UNSIGNED_SHORT => raw / 65535.0,
        _ => raw,
    }
}

/// An accessor's numbers, `components` to an element.
struct Values {
    components: usize,
    numbers: Vec<f32>,
}

impl Values {
    fn count(&self) -> usize {
        self.numbers.len() / self.components.max(1)
    }

    fn element(&self, index: usize) -> &[f32] {
        &self.numbers[index * self.components..(index + 1) * self.components]
    }
}

impl Reader<'_> {
    /// The bytes of buffer view `index`, as a slice of the binary chunk.
    fn view(&self, index: usize) -> Result<(&[u8], Option<usize>), Unreadable> {
        let Some(view) = self.document.buffer_views.get(index) else {
            return damaged(format!("buffer view {index}"));
        };
        let bytes = view
            .byte_offset
            .checked_add(view.byte_length)
            .and_then(|end| self.binary.get(view.byte_offset..end))
            .filter(|_| view.buffer == 0);
        match bytes {
            Some(bytes) => Ok((bytes, view.byte_stride)),
            None => damaged(format!("buffer view {index}")),
        }
    }

    /// Accessor `index`'s numbers.
    fn values(&self, index: usize) -> Result<Values, Unreadable> {
        let what = || format!("accessor {index}");
        let Some(accessor) = self.document.accessors.get(index) else {
            return damaged(what());
        };
        let (Some(components), Some(size)) = (
            components_of(&accessor.shape),
            component_bytes(accessor.component_type),
        ) else {
            return damaged(what());
        };
        if accessor.count > CORNERS_MAX {
            return damaged(what());
        }
        let mut numbers = vec![0.0; accessor.count * components];
        if let Some(view) = accessor.buffer_view {
            let (bytes, stride) = self.view(view)?;
            let element = components * size;
            let stride = stride.unwrap_or(element).max(element);
            let read = Packed {
                bytes,
                start: accessor.byte_offset,
                stride,
                size,
                component_type: accessor.component_type,
                normalized: accessor.normalized,
            };
            read.fill(&mut numbers, components)
                .ok_or_else(|| Unreadable::Damaged(what()))?;
        }
        if let Some(sparse) = &accessor.sparse {
            self.overlay(sparse, accessor, components, &mut numbers)
                .ok_or_else(|| Unreadable::Damaged(what()))?;
        }
        Ok(Values {
            components,
            numbers,
        })
    }

    /// Writes a sparse accessor's values over `numbers`.
    fn overlay(
        &self,
        sparse: &Sparse,
        accessor: &Accessor,
        components: usize,
        numbers: &mut [f32],
    ) -> Option<()> {
        let index_size = component_bytes(sparse.indices.component_type)?;
        let (index_bytes, _) = self.view(sparse.indices.buffer_view).ok()?;
        let (value_bytes, _) = self.view(sparse.values.buffer_view).ok()?;
        let size = component_bytes(accessor.component_type)?;
        for slot in 0..sparse.count.min(accessor.count) {
            let at = sparse.indices.byte_offset + slot * index_size;
            let target = number(
                index_bytes.get(at..at + index_size)?,
                sparse.indices.component_type,
                false,
            ) as usize;
            for component in 0..components {
                let at = sparse.values.byte_offset + (slot * components + component) * size;
                let value = number(
                    value_bytes.get(at..at + size)?,
                    accessor.component_type,
                    accessor.normalized,
                );
                *numbers.get_mut(target * components + component)? = value;
            }
        }
        Some(())
    }

    /// Accessor `index` read as corner indices.
    fn indices(&self, index: usize) -> Result<Vec<u32>, Unreadable> {
        let values = self.values(index)?;
        Ok(values.numbers.iter().map(|value| *value as u32).collect())
    }
}

/// Numbers packed in a buffer view.
struct Packed<'a> {
    bytes: &'a [u8],
    start: usize,
    stride: usize,
    size: usize,
    component_type: u32,
    normalized: bool,
}

impl Packed<'_> {
    /// Fills `numbers`, `components` to an element; `None` when the view is too short.
    fn fill(&self, numbers: &mut [f32], components: usize) -> Option<()> {
        for (element, out) in numbers.chunks_mut(components).enumerate() {
            let at = self.start.checked_add(element.checked_mul(self.stride)?)?;
            for (component, slot) in out.iter_mut().enumerate() {
                let from = at + component * self.size;
                let bytes = self.bytes.get(from..from + self.size)?;
                *slot = number(bytes, self.component_type, self.normalized);
            }
        }
        Some(())
    }
}

// MARK: Materials and textures

/// A texture info as a map, with its transform worked out.
fn map(info: &TextureInfo) -> Map {
    let transform = info.extensions.transform.as_ref();
    let uv_set = transform
        .and_then(|transform| transform.tex_coord)
        .unwrap_or(info.tex_coord)
        .min(1);
    let matrix = transform.map_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], |transform| {
        let (sin, cos) = transform.rotation.sin_cos();
        let [scale_u, scale_v] = transform.scale;
        let [offset_u, offset_v] = transform.offset;
        [
            cos * scale_u,
            sin * scale_v,
            offset_u,
            -sin * scale_u,
            cos * scale_v,
            offset_v,
        ]
    });
    Map {
        texture: info.index,
        uv_set,
        transform: matrix,
    }
}

fn material(json: &MaterialJson) -> Material {
    let pbr = &json.pbr_metallic_roughness;
    let extensions = &json.extensions;
    let strength = extensions
        .emissive_strength
        .as_ref()
        .map_or(1.0, |strength| strength.emissive_strength);
    let alpha = match json.alpha_mode.as_str() {
        "MASK" => Alpha::Mask(json.alpha_cutoff),
        "BLEND" => Alpha::Blend,
        _ => Alpha::Opaque,
    };
    let specular = extensions.specular.as_ref();
    let clearcoat = extensions.clearcoat.as_ref();
    let sheen = extensions.sheen.as_ref();
    Material {
        base: pbr.base_color_factor,
        base_map: pbr.base_color_texture.as_ref().map(map),
        metallic: pbr.metallic_factor,
        roughness: pbr.roughness_factor,
        metal_rough_map: pbr.metallic_roughness_texture.as_ref().map(map),
        normal_map: json.normal_texture.as_ref().map(map),
        normal_scale: json
            .normal_texture
            .as_ref()
            .and_then(|info| info.scale)
            .unwrap_or(1.0),
        occlusion_map: json.occlusion_texture.as_ref().map(map),
        occlusion_strength: json
            .occlusion_texture
            .as_ref()
            .and_then(|info| info.strength)
            .unwrap_or(1.0),
        emissive: json.emissive_factor.map(|channel| channel * strength),
        emissive_map: json.emissive_texture.as_ref().map(map),
        alpha,
        unlit: extensions.unlit.is_some(),
        ior: extensions.ior.as_ref().map_or(1.5, |ior| ior.ior),
        specular: specular.map_or(1.0, |specular| specular.specular_factor),
        specular_colour: specular.map_or([1.0; 3], |specular| specular.specular_color_factor),
        clearcoat: clearcoat.map_or(0.0, |coat| coat.clearcoat_factor),
        clearcoat_roughness: clearcoat.map_or(0.0, |coat| coat.clearcoat_roughness_factor),
        sheen_colour: sheen.map_or([0.0; 3], |sheen| sheen.sheen_color_factor),
        sheen_roughness: sheen.map_or(0.0, |sheen| sheen.sheen_roughness_factor),
    }
}

fn wrap(number: Option<u32>) -> Wrap {
    match number {
        Some(CLAMP_TO_EDGE) => Wrap::Clamp,
        Some(MIRRORED_REPEAT) => Wrap::Mirror,
        _ => Wrap::Repeat,
    }
}

fn sampler(json: &SamplerJson) -> Sampler {
    let minify = json.min_filter.unwrap_or(LINEAR_MIPMAP_LINEAR);
    Sampler {
        wrap: [wrap(json.wrap_s), wrap(json.wrap_t)],
        smooth_up: json.mag_filter != Some(NEAREST),
        smooth_down: !matches!(
            minify,
            NEAREST | NEAREST_MIPMAP_NEAREST | NEAREST_MIPMAP_LINEAR
        ),
        mipmaps: !matches!(minify, NEAREST | LINEAR),
        smooth_between: matches!(minify, NEAREST_MIPMAP_LINEAR | LINEAR_MIPMAP_LINEAR),
    }
}

impl Reader<'_> {
    fn pictures(&self, decode: &impl Fn(&[u8]) -> Option<Picture>) -> Vec<Option<Picture>> {
        self.document
            .images
            .iter()
            .map(|image| {
                let (bytes, _) = self.view(image.buffer_view?).ok()?;
                decode(bytes)
            })
            .collect()
    }

    fn textures(&self) -> Vec<Texture> {
        self.document
            .textures
            .iter()
            .map(|texture| {
                // A source in WebP or AVIF is preferred, as three.js prefers it, when the system
                // decodes it; a KTX2 source (`KHR_texture_basisu`) never decodes here.
                let preferred = ["EXT_texture_webp", "EXT_texture_avif"]
                    .iter()
                    .filter_map(|name| texture.extensions.get(*name)?.source)
                    .find(|source| self.decoded(*source));
                Texture {
                    picture: preferred.or(texture.source).unwrap_or(usize::MAX),
                    sampler: texture
                        .sampler
                        .and_then(|index| self.document.samplers.get(index))
                        .map(sampler)
                        .unwrap_or_default(),
                }
            })
            .collect()
    }

    /// Whether image `index` has a buffer view, which every picture `pack` gathered has.
    fn decoded(&self, index: usize) -> bool {
        self.document
            .images
            .get(index)
            .is_some_and(|image| image.buffer_view.is_some())
    }
}

// MARK: Laying out

/// A 4×4 matrix, column by column, as glTF writes one.
type Matrix = [f32; 16];

const IDENTITY: Matrix = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|at| {
        let (column, row) = (at / 4, at % 4);
        (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum()
    })
}

/// A node's own transform: its matrix, or its translation, rotation and scale.
fn local(node: &Node) -> Matrix {
    if let Some(matrix) = node.matrix {
        return matrix;
    }
    let [x, y, z, w] = node.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let [sx, sy, sz] = node.scale.unwrap_or([1.0; 3]);
    let [tx, ty, tz] = node.translation.unwrap_or([0.0; 3]);
    [
        (1.0 - 2.0 * (y * y + z * z)) * sx,
        2.0 * (x * y + z * w) * sx,
        2.0 * (x * z - y * w) * sx,
        0.0,
        2.0 * (x * y - z * w) * sy,
        (1.0 - 2.0 * (x * x + z * z)) * sy,
        2.0 * (y * z + x * w) * sy,
        0.0,
        2.0 * (x * z + y * w) * sz,
        2.0 * (y * z - x * w) * sz,
        (1.0 - 2.0 * (x * x + y * y)) * sz,
        0.0,
        tx,
        ty,
        tz,
        1.0,
    ]
}

fn apply_point(matrix: &Matrix, point: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| {
        matrix[row] * point[0]
            + matrix[4 + row] * point[1]
            + matrix[8 + row] * point[2]
            + matrix[12 + row]
    })
}

fn apply_direction(matrix: &Matrix, direction: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| {
        matrix[row] * direction[0] + matrix[4 + row] * direction[1] + matrix[8 + row] * direction[2]
    })
}

/// The matrix normals are moved by: the inverse transpose of `matrix`'s upper 3×3, as a 4×4.
fn normal_matrix(matrix: &Matrix) -> Matrix {
    let m = |column: usize, row: usize| matrix[column * 4 + row];
    // Each cofactor of the 3×3 is the inverse transpose up to the determinant's scale, which
    // normalizing takes away; its sign is kept so a mirrored transform turns normals out.
    let cofactor = |column: usize, row: usize| {
        let (c1, c2) = ((column + 1) % 3, (column + 2) % 3);
        let (r1, r2) = ((row + 1) % 3, (row + 2) % 3);
        m(c1, r1) * m(c2, r2) - m(c2, r1) * m(c1, r2)
    };
    let sign = determinant(matrix).signum();
    let mut out = IDENTITY;
    for column in 0..3 {
        for row in 0..3 {
            out[column * 4 + row] = cofactor(column, row) * sign;
        }
    }
    out
}

fn determinant(matrix: &Matrix) -> f32 {
    let m = |column: usize, row: usize| matrix[column * 4 + row];
    m(0, 0) * (m(1, 1) * m(2, 2) - m(2, 1) * m(1, 2))
        - m(1, 0) * (m(0, 1) * m(2, 2) - m(2, 1) * m(0, 2))
        + m(2, 0) * (m(0, 1) * m(1, 2) - m(1, 1) * m(0, 2))
}

fn normalized(vector: [f32; 3]) -> [f32; 3] {
    let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
    if length > 0.0 {
        vector.map(|axis| axis / length)
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// A primitive's corners as the file gives them, before any transform.
struct Raw {
    positions: Vec<[f32; 3]>,
    normals: Option<Vec<[f32; 3]>>,
    tangents: Option<Vec<[f32; 4]>>,
    uvs: [Option<Values>; 2],
    colours: Option<Values>,
    joints: Option<Values>,
    weights: Option<Values>,
}

fn triples(values: &Values) -> Vec<[f32; 3]> {
    (0..values.count())
        .map(|index| {
            let element = values.element(index);
            [element[0], element[1], element[2]]
        })
        .collect()
}

fn quadruples(values: &Values) -> Vec<[f32; 4]> {
    (0..values.count())
        .map(|index| {
            let element = values.element(index);
            [element[0], element[1], element[2], element[3]]
        })
        .collect()
}

impl Reader<'_> {
    /// Each node's transform in the model's space, for nodes in the default scene.
    fn worlds(&self) -> Result<Vec<Option<Matrix>>, Unreadable> {
        let nodes = &self.document.nodes;
        let index = self.document.scene.unwrap_or(0);
        let Some(scene) = self.document.scenes.get(index) else {
            return Err(Unreadable::NoScene);
        };
        let mut worlds: Vec<Option<Matrix>> = vec![None; nodes.len()];
        let mut pending: Vec<(usize, Matrix)> =
            scene.nodes.iter().map(|root| (*root, IDENTITY)).collect();
        while let Some((at, parent)) = pending.pop() {
            let Some(node) = nodes.get(at) else {
                return damaged(format!("node {at}"));
            };
            // A node reached twice would loop; glTF's nodes form trees.
            if worlds[at].is_some() {
                return damaged(format!("node {at}"));
            }
            let world = multiply(&parent, &local(node));
            worlds[at] = Some(world);
            pending.extend(node.children.iter().map(|child| (*child, world)));
        }
        Ok(worlds)
    }

    fn lay_out(&self, scene: &mut Scene) -> Result<(), Unreadable> {
        let worlds = self.worlds()?;
        let mut corners = 0;
        for (at, world) in worlds.iter().enumerate() {
            let (Some(world), Some(mesh)) = (world, self.document.nodes[at].mesh) else {
                continue;
            };
            let Some(mesh_json) = self.document.meshes.get(mesh) else {
                return damaged(format!("mesh {mesh}"));
            };
            let node = &self.document.nodes[at];
            let weights = node.weights.as_deref().unwrap_or(&mesh_json.weights);
            let skin = node
                .skin
                .map(|skin| self.joint_matrices(skin, &worlds))
                .transpose()?;
            for primitive in &mesh_json.primitives {
                let placed = Placement {
                    world,
                    skin: skin.as_deref(),
                    weights,
                };
                let Some(part) = self.part(primitive, &placed, scene.materials.len() - 1)? else {
                    continue;
                };
                corners += part.corners.len();
                if corners > MODEL_CORNERS_MAX {
                    return damaged("the model's corners");
                }
                scene.parts.push(part);
            }
        }
        Ok(())
    }

    /// A skin's joint matrices: each joint's transform after its inverse bind matrix.
    fn joint_matrices(
        &self,
        skin: usize,
        worlds: &[Option<Matrix>],
    ) -> Result<Vec<Matrix>, Unreadable> {
        let Some(skin_json) = self.document.skins.get(skin) else {
            return damaged(format!("skin {skin}"));
        };
        let inverse = skin_json
            .inverse_bind_matrices
            .map(|accessor| self.values(accessor))
            .transpose()?;
        skin_json
            .joints
            .iter()
            .enumerate()
            .map(|(slot, joint)| {
                let world = worlds.get(*joint).copied().flatten().unwrap_or(IDENTITY);
                let bind = inverse
                    .as_ref()
                    .filter(|values| values.components == 16 && slot < values.count())
                    .map_or(IDENTITY, |values| {
                        std::array::from_fn(|at| values.element(slot)[at])
                    });
                Ok(multiply(&world, &bind))
            })
            .collect()
    }
}

/// Where a primitive's corners go: its node's transform, or its skin's joints, after its
/// morph targets at `weights`.
struct Placement<'a> {
    world: &'a Matrix,
    skin: Option<&'a [Matrix]>,
    weights: &'a [f32],
}

impl Reader<'_> {
    /// Attribute `name`'s values, if the primitive has it.
    fn attribute(&self, primitive: &Primitive, name: &str) -> Result<Option<Values>, Unreadable> {
        primitive
            .attributes
            .get(name)
            .map(|accessor| self.values(*accessor))
            .transpose()
    }

    fn raw(&self, primitive: &Primitive) -> Result<Option<Raw>, Unreadable> {
        let Some(positions) = self.attribute(primitive, "POSITION")? else {
            return Ok(None);
        };
        if positions.components != 3 {
            return damaged("POSITION");
        }
        let count = positions.count();
        let matching = |values: Option<Values>, components: &[usize]| {
            values
                .filter(|values| values.count() == count && components.contains(&values.components))
        };
        Ok(Some(Raw {
            positions: triples(&positions),
            normals: matching(self.attribute(primitive, "NORMAL")?, &[3])
                .map(|values| triples(&values)),
            tangents: matching(self.attribute(primitive, "TANGENT")?, &[4])
                .map(|values| quadruples(&values)),
            uvs: [
                matching(self.attribute(primitive, "TEXCOORD_0")?, &[2]),
                matching(self.attribute(primitive, "TEXCOORD_1")?, &[2]),
            ],
            colours: matching(self.attribute(primitive, "COLOR_0")?, &[3, 4]),
            joints: matching(self.attribute(primitive, "JOINTS_0")?, &[4]),
            weights: matching(self.attribute(primitive, "WEIGHTS_0")?, &[4]),
        }))
    }

    /// Adds each morph target at its weight to the positions, normals and tangents.
    fn morph(
        &self,
        primitive: &Primitive,
        weights: &[f32],
        raw: &mut Raw,
    ) -> Result<(), Unreadable> {
        for (target, weight) in primitive.targets.iter().zip(weights) {
            if *weight == 0.0 {
                continue;
            }
            if let Some(deltas) = target
                .get("POSITION")
                .map(|at| self.values(*at))
                .transpose()?
            {
                add_deltas(&mut raw.positions, &deltas, *weight);
            }
            if let (Some(normals), Some(deltas)) = (
                raw.normals.as_mut(),
                target
                    .get("NORMAL")
                    .map(|at| self.values(*at))
                    .transpose()?,
            ) {
                add_deltas(normals, &deltas, *weight);
            }
        }
        Ok(())
    }

    /// The primitive laid out, or `None` when it draws no triangles (points, lines, no
    /// positions).
    fn part(
        &self,
        primitive: &Primitive,
        placed: &Placement,
        default_material: usize,
    ) -> Result<Option<Part>, Unreadable> {
        if !matches!(primitive.mode, TRIANGLES | TRIANGLE_STRIP | TRIANGLE_FAN) {
            return Ok(None);
        }
        let Some(mut raw) = self.raw(primitive)? else {
            return Ok(None);
        };
        self.morph(primitive, placed.weights, &mut raw)?;
        let count = raw.positions.len();
        let listed = match primitive.indices {
            Some(accessor) => self.indices(accessor)?,
            None => (0..count as u32).collect(),
        };
        if listed.iter().any(|index| *index as usize >= count) {
            return damaged("a primitive's indices");
        }
        let mut indices = triangles(&listed, primitive.mode);
        let tangents = raw.tangents.is_some() && raw.normals.is_some();
        let mut corners = corners_of(&raw, placed);
        // A mirroring transform turns the triangles over; wind them back so their fronts face
        // out, as three.js does.
        if placed.skin.is_none() && determinant(placed.world) < 0.0 {
            for triangle in indices.chunks_mut(3) {
                triangle.swap(1, 2);
            }
        }
        if raw.normals.is_none() {
            (corners, indices) = flat(&corners, &indices);
        }
        let material = primitive
            .material
            .filter(|material| *material < default_material)
            .unwrap_or(default_material);
        Ok(Some(Part {
            corners,
            indices,
            material,
            tangents,
        }))
    }
}

fn add_deltas(onto: &mut [[f32; 3]], deltas: &Values, weight: f32) {
    if deltas.components != 3 {
        return;
    }
    for (index, value) in onto.iter_mut().enumerate().take(deltas.count()) {
        let delta = deltas.element(index);
        for axis in 0..3 {
            value[axis] += delta[axis] * weight;
        }
    }
}

/// `listed` corners in `mode` as a list of triangles.
fn triangles(listed: &[u32], mode: u32) -> Vec<u32> {
    match mode {
        TRIANGLE_STRIP => (2..listed.len())
            .flat_map(|at| {
                if at % 2 == 0 {
                    [listed[at - 2], listed[at - 1], listed[at]]
                } else {
                    [listed[at - 1], listed[at - 2], listed[at]]
                }
            })
            .collect(),
        TRIANGLE_FAN => (2..listed.len())
            .flat_map(|at| [listed[0], listed[at - 1], listed[at]])
            .collect(),
        _ => listed[..listed.len() / 3 * 3].to_vec(),
    }
}

/// The skin matrix of corner `index`: its joints' matrices by their weights.
fn skinned(skin: &[Matrix], raw: &Raw, index: usize) -> Option<Matrix> {
    let joints = raw.joints.as_ref()?.element(index);
    let weights = raw.weights.as_ref()?.element(index);
    let mut sum = [0.0; 16];
    for (joint, weight) in joints.iter().zip(weights) {
        let matrix = skin.get(*joint as usize)?;
        for (slot, value) in sum.iter_mut().zip(matrix) {
            *slot += value * weight;
        }
    }
    Some(sum)
}

/// The corners of `raw` in the model's space.
fn corners_of(raw: &Raw, placed: &Placement) -> Vec<Corner> {
    (0..raw.positions.len())
        .map(|index| {
            let matrix = placed
                .skin
                .and_then(|skin| skinned(skin, raw, index))
                .unwrap_or(*placed.world);
            let turn = normal_matrix(&matrix);
            let uv = |set: usize| {
                raw.uvs[set].as_ref().map_or([0.0; 2], |values| {
                    let element = values.element(index);
                    [element[0], element[1]]
                })
            };
            let colour = raw.colours.as_ref().map_or([1.0; 4], |values| {
                let element = values.element(index);
                [
                    element[0],
                    element[1],
                    element[2],
                    element.get(3).copied().unwrap_or(1.0),
                ]
            });
            let tangent = raw
                .tangents
                .as_ref()
                .map_or([1.0, 0.0, 0.0, 1.0], |tangents| {
                    let [x, y, z, w] = tangents[index];
                    let [x, y, z] = normalized(apply_direction(&matrix, [x, y, z]));
                    [x, y, z, if w < 0.0 { -1.0 } else { 1.0 }]
                });
            Corner {
                position: apply_point(&matrix, raw.positions[index]),
                normal: raw.normals.as_ref().map_or([0.0, 0.0, 1.0], |normals| {
                    normalized(apply_direction(&turn, normals[index]))
                }),
                tangent,
                uv: [uv(0), uv(1)],
                colour,
            }
        })
        .collect()
}

/// Each triangle given corners of its own with its face's normal, as three.js shades a
/// primitive without normals.
fn flat(corners: &[Corner], indices: &[u32]) -> (Vec<Corner>, Vec<u32>) {
    let mut out = Vec::with_capacity(indices.len());
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|at| corners[at as usize]);
        let (u, v) = (
            std::array::from_fn::<f32, 3, _>(|axis| b.position[axis] - a.position[axis]),
            std::array::from_fn::<f32, 3, _>(|axis| c.position[axis] - a.position[axis]),
        );
        let normal = normalized([
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]);
        out.extend([a, b, c].map(|corner| Corner { normal, ..corner }));
    }
    let indices = (0..out.len() as u32).collect();
    (out, indices)
}

#[cfg(test)]
mod tests;
