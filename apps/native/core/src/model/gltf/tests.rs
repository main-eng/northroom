use super::*;
use serde_json::json;

/// A `.glb` holding `document` and `binary`, padded as the format asks.
fn glb(document: &serde_json::Value, binary: &[u8]) -> Vec<u8> {
    let mut json = document.to_string().into_bytes();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut binary = binary.to_vec();
    while !binary.len().is_multiple_of(4) {
        binary.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + binary.len();
    let mut out = Vec::new();
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(binary.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&binary);
    out
}

fn floats(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Pictures are not decoded in these tests.
fn no_pictures(_: &[u8]) -> Option<Picture> {
    None
}

/// One triangle at `positions` in one node with `node`'s transform, and `extra` merged into
/// the document.
fn triangle(node: serde_json::Value, extra: serde_json::Value) -> Vec<u8> {
    let binary = floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let mut document = json!({
        "asset": {"version": "2.0"},
        "scenes": [{"nodes": [0]}],
        "nodes": [node],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "buffers": [{"byteLength": 36}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
    });
    if let (Some(into), Some(from)) = (document.as_object_mut(), extra.as_object()) {
        for (key, value) in from {
            into.insert(key.clone(), value.clone());
        }
    }
    glb(&document, &binary)
}

#[test]
fn a_triangle_without_normals_is_shaded_flat_in_the_default_material() {
    let scene = read(&triangle(json!({"mesh": 0}), json!({})), no_pictures).expect("read");
    assert_eq!(scene.parts.len(), 1);
    let part = &scene.parts[0];
    assert_eq!(part.indices, [0, 1, 2]);
    assert!(part
        .corners
        .iter()
        .all(|corner| corner.normal == [0.0, 0.0, 1.0]));
    assert_eq!(scene.materials[part.material], Material::default());
    assert_eq!(scene.bounds(), Some(([0.0; 3], [1.0, 1.0, 0.0])));
}

#[test]
fn a_nodes_transform_is_worked_into_its_corners_and_a_mirror_winds_them_back() {
    let moved = json!({"mesh": 0, "translation": [10.0, 0.0, 0.0], "scale": [2.0, 2.0, 2.0]});
    let scene = read(&triangle(moved, json!({})), no_pictures).expect("read");
    let positions: Vec<[f32; 3]> = scene.parts[0].corners.iter().map(|c| c.position).collect();
    assert_eq!(
        positions,
        [[10.0, 0.0, 0.0], [12.0, 0.0, 0.0], [10.0, 2.0, 0.0]]
    );

    let mirrored = json!({"mesh": 0, "scale": [-1.0, 1.0, 1.0]});
    let scene = read(&triangle(mirrored, json!({})), no_pictures).expect("read");
    let part = &scene.parts[0];
    // Wound back, the face still points at the viewer (+z).
    assert!(part
        .corners
        .iter()
        .all(|corner| corner.normal == [0.0, 0.0, 1.0]));

    let parent = json!({
        "scenes": [{"nodes": [1]}],
        "nodes": [{"mesh": 0}, {"children": [0], "translation": [0.0, 5.0, 0.0]}],
    });
    let scene = read(&triangle(json!({}), parent), no_pictures).expect("read");
    assert_eq!(scene.parts[0].corners[0].position, [0.0, 5.0, 0.0]);
}

#[test]
fn quantized_and_sparse_numbers_read_as_the_format_says() {
    // Positions as unnormalized shorts (KHR_mesh_quantization), one moved by a sparse value.
    let mut binary: Vec<u8> = [0i16, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let sparse_at = binary.len();
    binary.extend_from_slice(&[2, 0, 0, 0]);
    binary.extend_from_slice(&[0, 0, 4, 0, 0, 0]);
    let document = json!({
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}}]}],
        "buffers": [{"byteLength": binary.len() + 6}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 24, "byteStride": 8},
            {"buffer": 0, "byteOffset": sparse_at, "byteLength": 2},
            {"buffer": 0, "byteOffset": sparse_at + 4, "byteLength": 6},
            {"buffer": 0, "byteOffset": 0, "byteLength": 24},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5122, "count": 3, "type": "VEC3",
             "sparse": {"count": 1,
                        "indices": {"bufferView": 1, "componentType": 5121},
                        "values": {"bufferView": 2}}},
            {"bufferView": 3, "componentType": 5123, "normalized": true, "count": 3, "type": "VEC2"},
        ],
    });
    let scene = read(&glb(&document, &binary), no_pictures).expect("read");
    let corners = &scene.parts[0].corners;
    assert_eq!(corners[1].position, [2.0, 0.0, 0.0]);
    assert_eq!(corners[2].position, [0.0, 4.0, 0.0], "the sparse value");
    assert_eq!(corners[2].uv[0], [2.0 / 65535.0, 0.0]);
}

#[test]
fn strips_and_fans_become_lists_of_triangles() {
    assert_eq!(triangles(&[0, 1, 2, 3], TRIANGLE_STRIP), [0, 1, 2, 2, 1, 3]);
    assert_eq!(triangles(&[0, 1, 2, 3], TRIANGLE_FAN), [0, 1, 2, 0, 2, 3]);
    assert_eq!(triangles(&[0, 1, 2, 3], TRIANGLES), [0, 1, 2]);
}

#[test]
fn a_material_reads_its_extensions_and_its_texture_transform() {
    let extra = json!({
        "materials": [{
            "pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.25, 1.0, 1.0], "metallicFactor": 0.0,
                "baseColorTexture": {"index": 0, "extensions": {"KHR_texture_transform":
                    {"offset": [0.5, 0.0], "scale": [2.0, 2.0], "texCoord": 1}}}},
            "emissiveFactor": [1.0, 0.5, 0.0],
            "alphaMode": "MASK",
            "extensions": {
                "KHR_materials_emissive_strength": {"emissiveStrength": 4.0},
                "KHR_materials_clearcoat": {"clearcoatFactor": 1.0, "clearcoatRoughnessFactor": 0.1},
            },
        }],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
    });
    let scene = read(&triangle(json!({"mesh": 0}), extra), no_pictures).expect("read");
    let material = &scene.materials[scene.parts[0].material];
    assert_eq!(material.base, [0.5, 0.25, 1.0, 1.0]);
    assert_eq!(material.emissive, [4.0, 2.0, 0.0]);
    assert_eq!(material.alpha, Alpha::Mask(0.5));
    assert_eq!(
        (material.clearcoat, material.clearcoat_roughness),
        (1.0, 0.1)
    );
    let map = material.base_map.expect("a base map");
    assert_eq!(map.uv_set, 1);
    assert_eq!(map.transform, [2.0, 0.0, 0.5, -0.0, 2.0, 0.0]);
}

#[test]
fn a_skin_puts_its_corners_where_its_joints_are() {
    // Every corner hangs on joint 1, which its node moves up by 3.
    let joints: Vec<u8> = [0u8, 0, 0, 0].repeat(3).into_iter().map(|_| 1).collect();
    let mut binary = floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let joints_at = binary.len();
    binary.extend_from_slice(&joints);
    let weights_at = binary.len();
    binary.extend_from_slice(&floats(&[1.0, 0.0, 0.0, 0.0].repeat(3)));
    let document = json!({
        "scenes": [{"nodes": [0, 1, 2]}],
        "nodes": [{"mesh": 0, "skin": 0}, {}, {"translation": [0.0, 3.0, 0.0]}],
        "skins": [{"joints": [1, 2]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}]}],
        "buffers": [{"byteLength": binary.len()}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": joints_at, "byteLength": 12},
            {"buffer": 0, "byteOffset": weights_at, "byteLength": 48},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5121, "count": 3, "type": "VEC4"},
            {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"},
        ],
    });
    let scene = read(&glb(&document, &binary), no_pictures).expect("read");
    assert_eq!(scene.parts[0].corners[2].position, [0.0, 4.0, 0.0]);
}

#[test]
fn a_morph_target_counts_at_its_default_weight() {
    let mut binary = floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    binary.extend_from_slice(&floats(&[0.0, 0.0, 2.0].repeat(3)));
    let document = json!({
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"weights": [0.5],
            "primitives": [{"attributes": {"POSITION": 0}, "targets": [{"POSITION": 1}]}]}],
        "buffers": [{"byteLength": 72}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 36}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
        ],
    });
    let scene = read(&glb(&document, &binary), no_pictures).expect("read");
    assert!(scene.parts[0]
        .corners
        .iter()
        .all(|corner| corner.position[2] == 1.0));
}

#[test]
fn a_damaged_model_is_refused_without_reading_past_its_data() {
    let long = json!({"accessors": [{"bufferView": 0, "componentType": 5126, "count": 4000, "type": "VEC3"}]});
    assert_eq!(
        read(&triangle(json!({"mesh": 0}), long), no_pictures).err(),
        Some(Unreadable::Damaged("accessor 0".to_owned()))
    );
    let huge =
        json!({"accessors": [{"componentType": 5126, "count": usize::MAX / 2, "type": "VEC3"}]});
    assert!(read(&triangle(json!({"mesh": 0}), huge), no_pictures).is_err());
    let looped = json!({"nodes": [{"mesh": 0, "children": [0]}]});
    assert!(read(&triangle(json!({}), looped), no_pictures).is_err());
    let draco = json!({"extensionsRequired": ["KHR_draco_mesh_compression"]});
    assert_eq!(
        read(&triangle(json!({"mesh": 0}), draco), no_pictures).err(),
        Some(Unreadable::Needs("KHR_draco_mesh_compression".to_owned()))
    );
    let sceneless = json!({"scenes": []});
    assert_eq!(
        read(&triangle(json!({"mesh": 0}), sceneless), no_pictures).err(),
        Some(Unreadable::NoScene)
    );
    assert_eq!(read(b"glTF", no_pictures).err(), Some(Unreadable::NotGlb));
    let mut cut = triangle(json!({"mesh": 0}), json!({}));
    cut.truncate(cut.len() - 8);
    assert!(read(&cut, no_pictures).is_err());
}

#[test]
fn a_picture_is_decoded_from_its_buffer_view_and_a_texture_names_it() {
    let mut binary = floats(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    binary.extend_from_slice(b"PICT");
    let extra = json!({
        "buffers": [{"byteLength": 40}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 4}],
        "images": [{"bufferView": 1, "mimeType": "image/png"}],
        "samplers": [{"magFilter": 9728, "minFilter": 9729, "wrapS": 33071}],
        "textures": [{"source": 0, "sampler": 0}],
    });
    let packed = triangle(json!({"mesh": 0}), extra);
    let mut document =
        serde_json::from_slice::<serde_json::Value>(chunks(&packed).expect("chunks").0)
            .expect("json");
    document["buffers"] = json!([{"byteLength": 40}]);
    let decode = |bytes: &[u8]| {
        (bytes == b"PICT").then(|| Picture {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        })
    };
    document["images"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView": 0, "mimeType": "image/webp"}));
    document["textures"][0]["extensions"] = json!({"EXT_texture_webp": {"source": 1}});
    let scene = read(&glb(&document, &binary), decode).expect("read");
    assert!(scene.pictures[0].is_some());
    assert!(scene.pictures[1].is_none());
    assert_eq!(scene.textures[0].picture, 0);
    let sampler = scene.textures[0].sampler;
    assert_eq!(sampler.wrap, [Wrap::Clamp, Wrap::Repeat]);
    assert!(!sampler.smooth_up && sampler.smooth_down && !sampler.mipmaps);
}
