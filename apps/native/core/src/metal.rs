//! A shader of the core's translated for Metal, so a paired device draws what this computer draws
//! from the same source (`model::sent`, `scene::sent`): by the translator wgpu runs on a Mac.

use naga::back::msl;
use std::collections::BTreeMap;

/// What a device binds a resource of the shader to, by its kind.
#[derive(Clone, Copy, Debug)]
pub enum Slot {
    Buffer(u8),
    Texture(u8),
    Sampler(u8),
}

/// `wgsl` as Metal's shading language, each resource (its group and binding) at the slot a device
/// binds it to, and the names its entry points, `named` as the source names them, have there.
pub fn translated<const N: usize>(
    wgsl: &str,
    slots: &[((u32, u32), Slot)],
    named: [&str; N],
) -> Result<(String, [String; N]), String> {
    let module = naga::front::wgsl::parse_str(wgsl)
        .map_err(|error| format!("the shader did not read: {error}"))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|error| format!("the shader is not valid: {error:?}"))?;
    let resources: BTreeMap<_, _> = slots
        .iter()
        .map(|&((group, binding), slot)| {
            let mut target = msl::BindTarget::default();
            match slot {
                Slot::Buffer(at) => target.buffer = Some(at),
                Slot::Texture(at) => target.texture = Some(at),
                Slot::Sampler(at) => {
                    target.sampler = Some(msl::BindSamplerTarget::Resource(at));
                }
            }
            (naga::ResourceBinding { group, binding }, target)
        })
        .collect();
    let entry = msl::EntryPointResources {
        resources,
        ..Default::default()
    };
    let options = msl::Options {
        lang_version: (2, 4),
        per_entry_point_map: named
            .into_iter()
            .map(|name| (name.to_owned(), entry.clone()))
            .collect(),
        ..Default::default()
    };
    let pipeline = msl::PipelineOptions::default();
    let (source, info) = msl::write_string(&module, &info, &options, &pipeline)
        .map_err(|error| format!("the shader did not translate: {error}"))?;
    let mut names = named.map(|_| String::new());
    for (name, wanted) in names.iter_mut().zip(named) {
        let at = module
            .entry_points
            .iter()
            .position(|entry| entry.name == wanted);
        *name = at
            .and_then(|at| info.entry_point_names.get(at)?.as_ref().ok())
            .cloned()
            .ok_or_else(|| format!("the shader has no function {wanted}"))?;
    }
    Ok((source, names))
}
