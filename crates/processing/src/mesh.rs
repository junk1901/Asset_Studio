//! 3D 파일의 정보 읽기. glTF는 `gltf`로, FBX와 OBJ는 `ufbx`로 읽는다.

use base64::Engine;
use gltf::{Semantic, buffer::Source, mesh::Mode};
use studio_core::{AppError, Clip, ErrorCode, ModelInfo, Result};

use crate::{guard, links};

mod check;
mod fit;
pub use check::validate;
pub use fit::{normalize, without_clips};

/// 이보다 큰 파일은 읽지 않고 보관만 한다.
pub const MAX_BYTES: u64 = 512 << 20;

/// ufbx가 쓸 수 있는 메모리. 압축을 풀면 터무니없이 커지는 파일을 막는다.
const MAX_MEMORY: usize = 2 << 30;

/// 크기를 재려고 계산하는 정점의 상한. 같은 메시를 수없이 놓은 파일에서 멈추지 않게 한다.
/// ponytail: 넘으면 크기를 알려 주지 않는다. 그런 장면이 필요해지면 상자의 꼭짓점만 옮겨 어림한다.
const MAX_MOVED: usize = 1 << 27;

/// 모양과 상관없어 몰라도 되는 glTF 확장.
const HARMLESS: [&str; 4] = [
    "KHR_materials_",
    "KHR_texture_",
    "EXT_texture_",
    "KHR_lights_",
];

type Read<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// 정보를 읽을 수 있는 형식인가.
pub fn readable(format: &str) -> bool {
    matches!(format, "glb" | "gltf" | "obj" | "fbx")
}

/// `read`는 파일에 적힌 이름으로 함께 쓰는 파일을 준다.
pub fn probe(format: &str, bytes: &[u8], read: Read<'_>) -> Result<ModelInfo> {
    Ok(open(format, bytes, read, false)?.info)
}

/// 파일에서 읽은 모델. `shapes`는 검사할 때만 채운다.
struct Model {
    info: ModelInfo,
    span: Span,
    shapes: Vec<check::Shape>,
}

fn open(format: &str, bytes: &[u8], read: Read<'_>, shapes: bool) -> Result<Model> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(AppError::new(ErrorCode::LimitExceeded)
            .with_detail(format!("3D 파일은 {}MB까지 읽습니다", MAX_BYTES >> 20)));
    }
    let mut model = guard(ErrorCode::DecoderPanic, || match format {
        "glb" | "gltf" => open_gltf(bytes, read, shapes),
        _ => open_ufbx(format, bytes, read, shapes),
    })?;
    let info = &mut model.info;
    info.size = model.span.size();
    if info.meshes == 0 && info.bones == 0 && info.clips.is_empty() {
        return Err(
            AppError::new(ErrorCode::FormatUnsupported).with_detail("모델이 들어 있지 않습니다")
        );
    }
    Ok(model)
}

fn fbx_names(bytes: &[u8]) -> Option<ufbx::SceneRoot> {
    let opts = ufbx::LoadOpts {
        ignore_geometry: true,
        ignore_animation: true,
        ..limited()
    };
    ufbx::load_memory(bytes, opts).ok()
}

/// FBX에 적힌 그림의 경로 모두. 파일 안에 든 그림과 만든 사람의 PC 경로도 넣는다.
pub(crate) fn fbx_paths(bytes: &[u8]) -> Vec<String> {
    let scene = fbx_names(bytes);
    let files = scene.iter().flat_map(|s| s.texture_files.iter());
    files
        .flat_map(|f| [&f.filename, &f.absolute_filename, &f.relative_filename])
        .map(|name| name.to_string())
        .collect()
}

/// FBX가 가리키는 그림의 이름. 파일 안에 든 그림은 뺀다.
pub(crate) fn fbx_links(bytes: &[u8]) -> Vec<String> {
    let Some(scene) = fbx_names(bytes) else {
        return vec![];
    };
    let outside = scene.texture_files.iter().filter(|f| f.content.is_empty());
    outside
        .map(|f| match f.relative_filename.is_empty() {
            true => f.filename.to_string(),
            false => f.relative_filename.to_string(),
        })
        .collect()
}

fn count(n: usize) -> u32 {
    n.try_into().unwrap_or(u32::MAX)
}

/// 점들을 모두 담는 상자.
#[derive(Clone, Default)]
struct Span(Option<([f32; 3], [f32; 3])>);

impl Span {
    fn add(&mut self, p: [f32; 3]) {
        if p.iter().any(|v| !v.is_finite()) {
            return;
        }
        let (lo, hi) = self.0.get_or_insert((p, p));
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }

    fn size(&self) -> Option<[f32; 3]> {
        self.0.map(|(lo, hi)| [0, 1, 2].map(|i| hi[i] - lo[i]))
    }
}

fn limited<'a>() -> ufbx::LoadOpts<'a> {
    let limit = || ufbx::AllocatorOpts {
        memory_limit: MAX_MEMORY,
        ..Default::default()
    };
    ufbx::LoadOpts {
        temp_allocator: limit(),
        result_allocator: limit(),
        ..Default::default()
    }
}

fn open_ufbx(format: &str, bytes: &[u8], read: Read<'_>, shapes: bool) -> Result<Model> {
    let obj = format == "obj";
    let names = if obj {
        links::links("obj", bytes)
    } else {
        vec![]
    };
    let mtl = names.iter().filter_map(|name| read(name));
    let mtl = mtl.collect::<Vec<_>>().join(&b'\n');
    let opts = ufbx::LoadOpts {
        file_format: if obj {
            ufbx::FileFormat::Obj
        } else {
            ufbx::FileFormat::Fbx
        },
        obj_mtl_data: ufbx::BlobOpt::Ref(&mtl),
        ignore_embedded: true,
        evaluate_skinning: true,
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: if obj { 0.0 } else { 1.0 },
        ..limited()
    };
    let scene = ufbx::load_memory(bytes, opts).map_err(|e| {
        use ufbx::ErrorType as T;
        let code = match e.type_ {
            T::MemoryLimit | T::AllocationLimit | T::OutOfMemory => ErrorCode::LimitExceeded,
            T::UnsupportedVersion | T::UnrecognizedFileFormat => ErrorCode::FormatUnsupported,
            _ => ErrorCode::FileTruncated,
        };
        AppError::new(code).with_detail(&*e.description)
    })?;
    let sum = |f: fn(&ufbx::Mesh) -> usize| count(scene.meshes.iter().map(|m| f(m)).sum());
    let clip = |a: &ufbx::AnimStack| Clip {
        name: a.element.name.to_string(),
        duration_ms: ((a.time_end - a.time_begin) * 1000.0).round() as u32,
    };
    let info = ModelInfo {
        meshes: count(scene.meshes.len()),
        vertices: sum(|m| m.num_vertices),
        faces: sum(|m| m.num_faces),
        triangles: sum(|m| m.num_triangles),
        materials: scene
            .materials
            .iter()
            .map(|m| m.element.name.to_string())
            .collect(),
        textures: count(scene.texture_files.len()),
        bones: count(scene.bones.len()),
        clips: scene.anim_stacks.iter().map(|a| clip(a)).collect(),
        size: None,
        in_meters: !obj,
    };
    let mut shapes = if shapes {
        check::ufbx_shapes(&scene)
    } else {
        vec![]
    };
    Ok(Model {
        info,
        span: ufbx_span(&scene, &mut shapes).unwrap_or_default(),
        shapes,
    })
}

/// 모든 정점을 담는 상자. 지나는 길에 `shapes`의 정점이 놓인 자리도 적는다.
fn ufbx_span(scene: &ufbx::Scene, shapes: &mut [check::Shape]) -> Option<Span> {
    let placed = || {
        scene
            .nodes
            .iter()
            .filter_map(|n| Some((n, n.mesh.as_ref()?)))
    };
    if placed().map(|(_, m)| m.num_vertices).sum::<usize>() > MAX_MOVED {
        return None;
    }
    let mut span = Span::default();
    for (node, mesh) in placed() {
        let mut shape = shapes
            .get_mut(mesh.element.typed_id as usize)
            .filter(|s| s.placed.is_empty());
        for v in mesh.skinned_position.values.iter() {
            let v = match mesh.skinned_is_local {
                true => ufbx::transform_position(&node.geometry_to_world, *v),
                false => *v,
            };
            let v = [v.x as f32, v.y as f32, v.z as f32];
            span.add(v);
            if let Some(shape) = &mut shape {
                shape.placed.push(v);
            }
        }
    }
    Some(span)
}

fn open_gltf(bytes: &[u8], read: Read<'_>, shapes: bool) -> Result<Model> {
    let bad = |e: gltf::Error| match e {
        gltf::Error::Binary(gltf::binary::Error::Version(_)) => {
            AppError::new(ErrorCode::FormatUnsupported).with_detail(e)
        }
        e => AppError::new(ErrorCode::FileTruncated).with_detail(e),
    };
    let gltf::Gltf { document, blob } =
        gltf::Gltf::from_slice_without_validation(bytes).map_err(bad)?;
    let mut json = document.into_json();
    json.extensions_required
        .retain(|name| !HARMLESS.iter().any(|h| name.starts_with(h)));
    if !json.extensions_required.is_empty() {
        let names = json.extensions_required.join(", ");
        return Err(AppError::new(ErrorCode::FormatUnsupported)
            .with_detail(format!("읽지 못하는 glTF 확장을 씁니다: {names}")));
    }
    let doc = gltf::Document::from_json(json).map_err(bad)?;

    let mut info = ModelInfo {
        meshes: count(doc.meshes().len()),
        materials: doc
            .materials()
            .map(|m| m.name().unwrap_or_default().to_owned())
            .collect(),
        textures: count(doc.images().len()),
        in_meters: true,
        ..Default::default()
    };
    let mut positions: Vec<_> = vec![];
    let mut triangles = 0_usize;
    for p in doc.meshes().flat_map(|m| m.primitives()) {
        let points = p.get(&Semantic::Positions);
        positions.extend(points.as_ref().map(|a| (a.index(), a.count())));
        let used = p.indices().or(points).map_or(0, |a| a.count());
        triangles = triangles.saturating_add(match p.mode() {
            Mode::Triangles => used / 3,
            Mode::TriangleStrip | Mode::TriangleFan => used.saturating_sub(2),
            _ => 0,
        });
    }
    // 재질만 다른 조각들은 정점을 함께 쓰기도 한다.
    positions.sort_unstable();
    positions.dedup();
    let vertices = positions.iter().fold(0_usize, |n, p| n.saturating_add(p.1));
    info.vertices = count(vertices);
    info.triangles = count(triangles);
    info.faces = info.triangles;

    let mut bones: Vec<_> = doc
        .skins()
        .flat_map(|s| s.joints().map(|j| j.index()))
        .collect();
    bones.sort_unstable();
    bones.dedup();
    info.bones = count(bones.len());
    for a in doc.animations() {
        let ends = a
            .samplers()
            .filter_map(|s| s.input().max()?.get(0)?.as_f64());
        info.clips.push(Clip {
            name: a.name().unwrap_or_default().to_owned(),
            duration_ms: (ends.fold(0.0, f64::max) * 1000.0).round() as u32,
        });
    }
    let buffers: Option<Vec<Vec<u8>>> = doc
        .buffers()
        .map(|b| match b.source() {
            Source::Bin => blob.clone(),
            Source::Uri(uri) => match uri.strip_prefix("data:") {
                Some(data) => base64::engine::general_purpose::STANDARD
                    .decode(data.split_once(";base64,")?.1)
                    .ok(),
                None => read(&links::percent_decode(uri)),
            },
        })
        .collect();
    let mut shapes = match &buffers {
        _ if !shapes => vec![],
        Some(buffers) => check::gltf_shapes(&doc, buffers)?,
        None => {
            return Err(AppError::new(ErrorCode::SidecarMissing)
                .with_detail("모양이 든 파일(.bin)이 없습니다"));
        }
    };
    let span = buffers.and_then(|b| gltf_span(&doc, &b, &mut shapes));
    Ok(Model {
        info,
        span: span.unwrap_or_default(),
        shapes,
    })
}

/// 세로로 읽는 4x4 행렬. glTF와 같다.
type Matrix = [[f32; 4]; 4];

const STILL: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    b.map(|col| [0, 1, 2, 3].map(|r| (0..4).map(|i| a[i][r] * col[i]).sum()))
}

fn moved(m: &Matrix, p: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
}

/// 처음 자세에서 모든 정점을 담는 상자. 정점을 읽지 못하는 메시가 있으면 없다.
/// 지나는 길에 `shapes`의 정점이 놓인 자리도 적는다.
fn gltf_span(
    doc: &gltf::Document,
    buffers: &[Vec<u8>],
    shapes: &mut [check::Shape],
) -> Option<Span> {
    // 노드가 서로를 자식으로 둔 잘못된 파일도 있으므로 한 번 지난 노드는 다시 보지 않는다.
    let mut world: Vec<Option<Matrix>> = vec![None; doc.nodes().len()];
    let scene = doc.default_scene().or_else(|| doc.scenes().next())?;
    let mut left: Vec<_> = scene.nodes().map(|n| (n, STILL)).collect();
    let mut placed = vec![];
    while let Some((node, parent)) = left.pop() {
        let at = &mut world[node.index()];
        if at.is_some() {
            continue;
        }
        let here = mul(&parent, &node.transform().matrix());
        *at = Some(here);
        left.extend(node.children().map(|c| (c, here)));
        placed.extend(node.mesh().map(|mesh| (mesh, node.skin(), here)));
    }

    let data = |b: gltf::Buffer<'_>| buffers.get(b.index()).map(Vec::as_slice);
    let (mut span, mut budget) = (Span::default(), MAX_MOVED);
    for (mesh, skin, here) in placed {
        // 뼈로 움직이는 메시는 노드의 자리를 무시하고 뼈만 따른다.
        let pose: Option<Vec<Matrix>> = skin.map(|skin| {
            let inverse = skin.reader(data).read_inverse_bind_matrices();
            let inverse = inverse
                .into_iter()
                .flatten()
                .chain(std::iter::repeat(STILL));
            let joints = skin.joints().zip(inverse);
            joints
                .map(|(j, inverse)| mul(&world[j.index()].unwrap_or(STILL), &inverse))
                .collect()
        });
        let mut shape = shapes.get_mut(mesh.index()).filter(|s| s.placed.is_empty());
        for p in mesh.primitives() {
            let Some(points) = p.get(&Semantic::Positions) else {
                continue;
            };
            budget = budget.checked_sub(points.count())?;
            let reader = p.reader(data);
            let points = reader.read_positions()?;
            let weights = reader.read_joints(0).zip(reader.read_weights(0));
            // 검사할 때도 점과 선은 건너뛴다. 순서가 어긋나면 엉뚱한 자리를 짚는다.
            let mut shape = shape.as_mut().filter(|_| check::has_faces(p.mode()));
            let mut add = |at| {
                span.add(at);
                if let Some(shape) = &mut shape {
                    shape.placed.push(at);
                }
            };
            match (&pose, weights) {
                (Some(pose), Some((joints, weights))) => {
                    let each = joints.into_u16().zip(weights.into_f32());
                    for (p, (joints, weights)) in points.zip(each) {
                        add(bent(pose, p, joints, weights));
                    }
                }
                _ => points.for_each(|p| add(moved(&here, p))),
            }
        }
    }
    Some(span)
}

/// 뼈의 움직임을 가중치대로 섞는다.
fn bent(pose: &[Matrix], p: [f32; 3], joints: [u16; 4], weights: [f32; 4]) -> [f32; 3] {
    let total: f32 = weights.iter().sum();
    let mut out = [0.0; 3];
    for (joint, weight) in joints.into_iter().zip(weights) {
        let to = pose.get(usize::from(joint)).map_or(p, |m| moved(m, p));
        for i in 0..3 {
            out[i] += to[i] * weight / total;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_core::{Category, Clip, ErrorCode};

    fn file(name: &str) -> Vec<u8> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn beside(name: &str) -> Option<Vec<u8>> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).ok()
    }

    /// `tests/fixtures/model/make.py`가 만든 로봇. 어느 형식이든 같아야 하는 값이다.
    fn robot(vertices: u32, faces: u32) -> ModelInfo {
        let clip = |name: &str, duration_ms| Clip {
            name: name.into(),
            duration_ms,
        };
        ModelInfo {
            meshes: 2,
            vertices,
            faces,
            triangles: 24,
            materials: vec!["몸".into(), "나무".into()],
            textures: 1,
            bones: 2,
            clips: vec![clip("idle", 500), clip("walk", 1200)],
            size: Some([1.0, 1.7, 1.0]),
            in_meters: true,
        }
    }

    /// 크기는 0.1mm까지만 본다.
    fn same(mut got: ModelInfo, want: ModelInfo, name: &str) {
        for side in got.size.iter_mut().flatten() {
            *side = (*side * 1e4).round() / 1e4;
        }
        assert_eq!(got, want, "{name}");
    }

    #[test]
    fn tc_m07_01_the_same_model_reads_the_same_from_every_format() {
        for name in ["robot.glb", "robot.gltf"] {
            let format = &name[6..];
            same(
                probe(format, &file(name), &beside).unwrap(),
                robot(48, 24),
                name,
            );
        }
        for name in ["robot.fbx", "robot-text.fbx"] {
            same(
                probe("fbx", &file(name), &beside).unwrap(),
                robot(16, 12),
                name,
            );
        }
        let still = ModelInfo {
            bones: 0,
            clips: vec![],
            in_meters: false,
            ..robot(16, 12)
        };
        same(
            probe("obj", &file("robot.obj"), &beside).unwrap(),
            still,
            "robot.obj",
        );
    }

    /// glTF는 `_`로 시작하는 속성을 마음대로 더할 수 있게 한다. VRM의 윤곽선 굵기 따위가 여기에 담긴다.
    #[test]
    fn custom_vertex_data_is_ignored() {
        let text = String::from_utf8(file("robot.gltf")).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        for mesh in json["meshes"].as_array_mut().unwrap() {
            let attributes = &mut mesh["primitives"][0]["attributes"];
            attributes["_OUTLINE"] = attributes["POSITION"].clone();
        }
        let read = probe("gltf", json.to_string().as_bytes(), &beside).unwrap();
        same(read, robot(48, 24), "_OUTLINE");
    }

    #[test]
    fn missing_companions_lose_only_what_was_in_them() {
        let alone = |_: &str| None;
        let gltf = probe("gltf", &file("robot.gltf"), &alone).unwrap();
        same(
            gltf,
            ModelInfo {
                size: None,
                ..robot(48, 24)
            },
            "정점 자리는 .bin에 있다",
        );
        let obj = probe("obj", &file("robot.obj"), &alone).unwrap();
        assert_eq!((obj.materials.len(), obj.textures), (2, 0));
        assert!(obj.size.is_some());
    }

    #[test]
    fn broken_files_say_why() {
        let read = |format: &str, bytes: &[u8]| probe(format, bytes, &beside).unwrap_err().code;
        for name in ["robot.glb", "robot.gltf", "robot.fbx"] {
            let bytes = file(name);
            let half = &bytes[..bytes.len() / 2];
            assert_eq!(read(&name[6..], half), ErrorCode::FileTruncated, "{name}");
        }
        assert_eq!(read("obj", b"hello\nworld\n"), ErrorCode::FormatUnsupported);
        assert_eq!(
            read("fbx", b"; FBX 7.4.0 project file\n"),
            ErrorCode::FileTruncated
        );
    }

    /// `robot.gltf`의 글을 바꾼다.
    fn edited(from: &str, to: &str) -> Vec<u8> {
        let text = String::from_utf8(file("robot.gltf")).unwrap();
        assert!(text.contains(from), "{from}");
        text.replace(from, to).into_bytes()
    }

    fn json(change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let mut v = serde_json::from_slice(&file("robot.gltf")).unwrap();
        change(&mut v);
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn size_follows_the_bones() {
        // 가슴뼈를 50cm 올리면 몸통이 늘어난다. 메시의 정점은 그대로다.
        let gltf = edited("[0,80,0]", "[0,130,0]");
        let fbx = String::from_utf8(file("robot-text.fbx")).unwrap();
        let line = "\"Lcl Translation\", \"\", \"A\",0.0,0.0,";
        let raised = fbx.replace(&format!("{line}80.0"), &format!("{line}130.0"));
        assert_ne!(raised, fbx);
        for (format, bytes) in [("gltf", gltf), ("fbx", raised.into_bytes())] {
            let height = probe(format, &bytes, &beside).unwrap().size.unwrap()[1];
            assert!((height - 2.2).abs() < 1e-4, "{format} {height}");
        }
    }

    #[test]
    fn shared_parts_are_counted_once() {
        let bytes = json(|v| {
            let first = v["meshes"][0]["primitives"][0].clone();
            let list = v["meshes"][0]["primitives"].as_array_mut().unwrap();
            list.push(first);
            let skin = v["skins"][0].clone();
            v["skins"].as_array_mut().unwrap().push(skin);
        });
        let info = probe("gltf", &bytes, &beside).unwrap();
        assert_eq!((info.vertices, info.triangles, info.bones), (48, 36, 2));
    }

    #[test]
    fn a_file_with_only_motion_is_a_model_too() {
        let bytes = json(|v| {
            let v = v.as_object_mut().unwrap();
            v.remove("meshes");
            v.remove("skins");
            for node in v["nodes"].as_array_mut().unwrap() {
                let node = node.as_object_mut().unwrap();
                node.remove("mesh");
                node.remove("skin");
            }
        });
        let info = probe("gltf", &bytes, &beside).unwrap();
        assert_eq!((info.meshes, info.clips.len(), info.size), (0, 2, None));
        assert!(probe("gltf", br#"{"asset":{"version":"2.0"}}"#, &beside).is_err());
    }

    #[test]
    fn pictures_inside_an_fbx_are_not_looked_for() {
        let text = String::from_utf8(file("robot-text.fbx")).unwrap();
        assert_eq!(fbx_links(text.as_bytes()), ["robot.png"]);
        let texture = text.split("Texture: ").nth(1).unwrap();
        let id = texture.split(',').next().unwrap();
        let video = "Objects:  {\n\tVideo: 9000, \"Video::p\", \"Clip\" {\n\t\tRelativeFilename: \"robot.png\"\n\t\tContent: ,\n\t\t\t\"aGVsbG8=\"\n\t}\n";
        let link = format!("Connections:  {{\n\tC: \"OO\", 9000, {id}\n");
        let inside = text
            .replace("Objects:  {\n", video)
            .replace("Connections:  {\n", &link);
        assert!(fbx_links(inside.as_bytes()).is_empty());
        assert_eq!(
            probe("fbx", inside.as_bytes(), &beside).unwrap().textures,
            1
        );
    }

    #[test]
    fn extensions_that_hide_the_shape_are_refused() {
        let with = |name: &str| {
            edited(
                "{\"asset\"",
                &format!("{{\"extensionsRequired\":[\"{name}\"],\"asset\""),
            )
        };
        let e = probe("gltf", &with("KHR_draco_mesh_compression"), &beside).unwrap_err();
        assert_eq!(e.code, ErrorCode::FormatUnsupported);
        assert!(e.detail.unwrap().contains("KHR_draco_mesh_compression"));
        for harmless in ["KHR_materials_clearcoat", "KHR_texture_basisu"] {
            assert!(
                probe("gltf", &with(harmless), &beside).is_ok(),
                "{harmless}"
            );
        }
    }

    #[test]
    fn damaged_bytes_never_crash() {
        for name in [
            "robot.glb",
            "robot.gltf",
            "robot.fbx",
            "robot-text.fbx",
            "robot.obj",
        ] {
            let whole = file(name);
            let format = name.rsplit_once('.').unwrap().1;
            for i in (0..whole.len()).step_by(whole.len() / 300 + 1) {
                for value in [0, 0x7F, 0xFF] {
                    let mut bytes = whole.clone();
                    bytes[i] = value;
                    let found = validate(format, &bytes, &beside, Category::Character, Some(9));
                    if let Err(e) = found {
                        assert_ne!(e.code, ErrorCode::Internal, "{name} {i}");
                    }
                }
                let _ = validate(format, &whole[..i], &beside, Category::Prop, None);
            }
        }
    }

    #[test]
    fn hostile_numbers_and_loops_do_not_hang_or_crash() {
        // 자기 자신을 자식으로 둔 노드
        let looped = edited("\"children\":[1]", "\"children\":[0,1]");
        assert!(probe("gltf", &looped, &beside).is_ok());
        // 버퍼에 없는 만큼을 적은 정점 수
        let huge = edited(
            "\"count\":24,\"type\":\"VEC3\",\"min\"",
            "\"count\":4000000000,\"type\":\"VEC3\",\"min\"",
        );
        assert_eq!(probe("gltf", &huge, &beside).unwrap().size, None);
        // 자료 없이 0으로 채우라고 적은 정점 수십억 개
        let zeros = json(|v| {
            let a = &mut v["accessors"][0];
            a.as_object_mut().unwrap().remove("bufferView");
            a["count"] = 4_000_000_000_u32.into();
            a["sparse"] = serde_json::json!({"count": 1,
                "indices": {"bufferView": 5, "componentType": 5123}, "values": {"bufferView": 1}});
        });
        assert_eq!(probe("gltf", &zeros, &beside).unwrap().size, None);
        // 없는 뼈를 가리키는 스킨
        let lost = edited("\"joints\":[1,2]", "\"joints\":[1]");
        assert!(probe("gltf", &lost, &beside).is_ok());
    }
}
