//! 3D models, drawn by the core itself on the GPU device it shares with the video preview
//! (ADR-0015): a model's still for its card, row and thumbnail (`still`, kept by
//! `model_still`), and an opened model the person turns, zooms and moves (`view`). One renderer
//! (`draw`) lit by one studio (`studio`) and framed one way (`look`) draws both, so an opened
//! model at rest is its still.
//!
//! Every 3D kind reaches the renderer as binary glTF (`glb`): a `.glb` as it is, a `.gltf` with
//! the files beside it gathered in (`pack`), and the other kinds read as triangle meshes
//! (`mesh`). `gltf` reads that into Northroom's own types, decoding its pictures through the
//! system (`picture`, ADR-0004).

pub mod draw;
pub mod ffi;
pub mod gltf;
pub mod look;
pub mod pack;
pub(crate) mod picture;
pub mod sent;
pub mod still;
mod studio;
pub mod view;

use std::path::Path;

/// Why a model could not be drawn, in words for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undrawn(pub String);

impl std::fmt::Display for Undrawn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<pack::Refused> for Undrawn {
    fn from(refused: pack::Refused) -> Self {
        Self(refused.to_string())
    }
}

impl From<gltf::Unreadable> for Undrawn {
    fn from(unreadable: gltf::Unreadable) -> Self {
        Self(unreadable.to_string())
    }
}

/// The model at `path` as binary glTF: a `.glb` or `.gltf` with every file it names gathered
/// in (`pack::glb`), another 3D file read as a mesh (`mesh::read`).
pub fn glb(path: &Path) -> Result<Vec<u8>, Undrawn> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match extension.as_str() {
        "glb" | "gltf" => Ok(pack::glb(path)?),
        mesh if crate::mesh::is_mesh_extension(mesh) => {
            pack::plain_file(path, pack::PACKED_MAX_BYTES)?;
            let mesh = crate::mesh::read(path)
                .ok_or_else(|| Undrawn("the file holds no triangles".to_owned()))?;
            Ok(crate::mesh::write_glb(&mesh))
        }
        _ => Err(Undrawn("not a 3D file".to_owned())),
    }
}

/// The model at `path`, read for the renderer with its pictures decoded by the system.
pub fn scene(path: &Path) -> Result<gltf::Scene, Undrawn> {
    let glb = glb(path)?;
    Ok(gltf::read(&glb, picture::decode)?)
}
