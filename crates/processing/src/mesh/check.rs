//! 3D 모델의 모양과 규격 검사.
//!
//! 메시마다 위치가 같은 정점을 합친 사본을 만들어 검사한다. glTF는 노멀이나 UV가 갈라지는 곳에서
//! 정점을 나누므로 그대로 보면 멀쩡한 모델도 구멍투성이다.

use std::collections::HashMap;

use gltf::{Semantic, mesh::Mode};
use serde_json::json;
use studio_core::{
    AppError, Category, ErrorCode, Finding, Result,
    Severity::{self, Error, Info, Warn},
};

use super::{Read, Span, open};
use crate::guard;

/// 정점이 이만큼 가까우면 같은 자리로 본다. 메시 대각선에 대한 비율이고 키 2m인 사람에서 0.02mm다.
const NEAR: f64 = 1e-5;
/// 대각선이 메시의 이만큼보다 짧은 조각은 아주 작다고 알린다.
const TINY: f64 = 0.01;
/// 검사할 정점과 면 모서리의 상한. 실제 내용 없이 큰 수만 적은 파일을 막는다.
const MAX_CORNERS: usize = 1 << 26;
/// 화면에서 짚어 줄 자리의 상한. 규칙마다 센다.
const MAX_SPOTS: usize = 1000;
/// 사람의 키로 볼 수 있는 범위(m).
const HEIGHT: std::ops::RangeInclusive<f32> = 0.5..=3.0;
/// 발이 바닥에서 이만큼 떨어져도 된다. 키에 대한 비율이다.
const FLOOR: f32 = 0.02;

/// 검사할 메시 하나. 좌표는 메시 안의 자리다.
#[derive(Default)]
pub(super) struct Shape {
    name: String,
    points: Vec<[f32; 3]>,
    /// 모델을 처음 자세로 놓았을 때 `points`가 있는 자리(m, Y축이 위). 여러 번 놓은 메시는 처음 것이다.
    pub(super) placed: Vec<[f32; 3]>,
    /// 면마다 `points`의 번호를 차례로 잇는다.
    corners: Vec<u32>,
    /// 면이 끝나는 `corners`의 자리.
    ends: Vec<usize>,
    /// 노멀이나 UV 때문에 같은 자리의 정점을 나누는 형식인가.
    splits: bool,
    /// 그림을 입혔는데 UV가 없다.
    uv_missing: bool,
    uv_outside: usize,
}

/// 한 규칙으로 찾은 수와, 화면에서 짚어 줄 `Shape::points`의 번호.
#[derive(Default)]
struct Found(usize, Vec<u32>);

/// 메시마다 찾은 것. 순서가 `RULES`와 같다.
type Counts = [Found; RULES.len()];

const RULES: [(&str, Severity, &str); 11] = [
    (
        "mesh.non_manifold_edge",
        Error,
        "면이 셋 이상 만나는 모서리",
    ),
    (
        "mesh.non_manifold_vertex",
        Warn,
        "면들이 점 하나로만 이어진 곳",
    ),
    ("mesh.boundary", Warn, "구멍이나 열린 가장자리"),
    ("mesh.winding", Error, "이웃과 앞뒤가 반대인 모서리"),
    ("mesh.inverted", Warn, "안팎이 뒤집힌 조각"),
    ("mesh.duplicate_vertex", Info, "자리가 겹친 정점"),
    ("mesh.degenerate", Warn, "넓이가 없거나 잘못된 면"),
    ("mesh.components", Info, "서로 떨어진 조각"),
    ("mesh.tiny_component", Info, "떨어진 아주 작은 조각"),
    ("mesh.uv_missing", Error, "그림을 입혔지만 UV가 없는 메시"),
    ("mesh.uv_range", Warn, "0~1을 벗어난 UV"),
];

/// 모델에서 고칠 곳을 찾는다. 규칙마다 하나로 묶어 알린다.
///
/// 크기와 방향은 사람 모양으로 정해진 분류에서만 본다. 소품과 건물은 크기가 다양하다.
pub fn validate(
    format: &str,
    bytes: &[u8],
    read: Read<'_>,
    category: Category,
    max_triangles: Option<u32>,
) -> Result<Vec<Finding>> {
    let model = open(format, bytes, read, true)?;
    let mut found = vec![];
    let mut add = |rule: &str, severity, message: String, evidence| {
        found.push(Finding {
            rule_id: rule.into(),
            rule_version: 1,
            severity,
            message,
            evidence,
        });
    };
    let (counts, edges) = guard(ErrorCode::Internal, || {
        Ok(model
            .shapes
            .iter()
            .map(inspect)
            .unzip::<_, _, Vec<_>, Vec<_>>())
    })?;
    for (i, (rule, severity, what)) in RULES.into_iter().enumerate() {
        let total: usize = counts.iter().map(|c: &Counts| c[i].0).sum();
        if total == 0 {
            continue;
        }
        let bad = model.shapes.iter().zip(&counts).filter(|(_, c)| c[i].0 > 0);
        let names: Vec<_> = bad.map(|(s, _)| s.name.as_str()).collect();
        let mut evidence = json!({ "count": total, "meshes": &names[..names.len().min(20)] });
        let spots = model.shapes.iter().zip(&counts).flat_map(|(s, c)| {
            let ids = c[i].1.iter();
            ids.filter_map(|id| s.placed.get(*id as usize))
        });
        let spots = spots.filter(|p| p.iter().all(|v| v.is_finite()));
        let spots: Vec<_> = spots.take(MAX_SPOTS).collect();
        if !spots.is_empty() {
            evidence["spots"] = json!(spots);
        }
        if rule == "mesh.boundary" {
            evidence["edges"] = edges.iter().sum::<usize>().into();
        }
        let more = match names.len() {
            1 => String::new(),
            n => format!(" 외 {}개", n - 1),
        };
        let name = match names[0] {
            "" => "이름 없는 메시",
            name => name,
        };
        add(
            rule,
            severity,
            format!("{what} {total}개 ({name}{more})"),
            evidence,
        );
    }

    let triangles = model.info.triangles;
    if let Some(max) = max_triangles.filter(|max| triangles > *max) {
        add(
            "mesh.poly_limit",
            Error,
            format!("삼각형이 {triangles}개로 상한 {max}개보다 많습니다"),
            json!({ "expected": max, "actual": triangles }),
        );
    }
    if matches!(category, Category::Character | Category::BaseMesh)
        && let (Some(size), Some((lo, _))) = (model.info.size, model.span.0)
    {
        let height = size[1];
        if !model.info.in_meters {
            add(
                "mesh.scale",
                Warn,
                "파일에 단위가 없어 실제 크기를 확인하지 못했습니다".into(),
                json!({ "actual": height }),
            );
        } else if !HEIGHT.contains(&height) {
            let (min, max) = (HEIGHT.start(), HEIGHT.end());
            add(
                "mesh.scale",
                Error,
                format!("높이가 {height:.2}m입니다. 캐릭터는 {min}~{max}m여야 합니다"),
                json!({ "expected": [min, max], "actual": height }),
            );
        }
        let message = if height * 3.0 < size[0].max(size[2]) {
            Some("누워 있습니다. Y축이 위여야 합니다")
        } else if lo[1].abs() > height * FLOOR {
            Some("발이 바닥(높이 0)에 있지 않습니다")
        } else {
            None
        };
        if let Some(message) = message {
            let evidence = json!({ "size": size, "bottom": lo[1] });
            add("mesh.axis", Error, message.into(), evidence);
        }
    }
    Ok(found)
}

pub(super) fn ufbx_shapes(scene: &ufbx::Scene) -> Vec<Shape> {
    let shape = |mesh: &ufbx::Mesh| {
        let mut shape = Shape {
            name: mesh.element.name.to_string(),
            points: mesh
                .vertices
                .iter()
                .map(|v| [v.x as f32, v.y as f32, v.z as f32])
                .collect(),
            ..Default::default()
        };
        if shape.name.is_empty()
            && let Some(node) = mesh.element.instances.iter().next()
        {
            shape.name = node.element.name.to_string();
        }
        // 점이나 선은 면이 아니다.
        for face in mesh.faces.iter().filter(|f| f.num_indices >= 3) {
            let from = face.index_begin as usize;
            let ids = &mesh.vertex_indices.as_ref()[from..from + face.num_indices as usize];
            shape.corners.extend(ids);
            shape.ends.push(shape.corners.len());
        }
        if mesh.materials.iter().any(|m| !m.textures.is_empty()) {
            shape.uv_missing = !mesh.vertex_uv.exists;
            let uv = mesh.vertex_uv.values.iter();
            shape.uv_outside = uv.filter(|v| outside([v.x as f32, v.y as f32])).count();
        }
        shape
    };
    scene.meshes.iter().map(|m| shape(m)).collect()
}

/// 소수점 오차로 0이나 1을 살짝 넘는 것은 봐준다.
fn outside(uv: [f32; 2]) -> bool {
    uv.iter().any(|v| !(-0.001..=1.001).contains(v))
}

pub(super) fn has_faces(mode: Mode) -> bool {
    use Mode::{TriangleFan, TriangleStrip, Triangles};
    matches!(mode, Triangles | TriangleStrip | TriangleFan)
}

pub(super) fn gltf_shapes(doc: &gltf::Document, buffers: &[Vec<u8>]) -> Result<Vec<Shape>> {
    let data = |b: gltf::Buffer<'_>| buffers.get(b.index()).map(Vec::as_slice);
    let broken = || AppError::new(ErrorCode::FileTruncated);
    let mut left = MAX_CORNERS;
    let mut spend = |n: usize| {
        left = left.checked_sub(n).ok_or(ErrorCode::LimitExceeded)?;
        Ok::<_, AppError>(())
    };
    let mut shapes = vec![];
    for mesh in doc.meshes() {
        let mut shape = Shape {
            name: mesh.name().unwrap_or_default().into(),
            splits: true,
            ..Default::default()
        };
        // 재질이 여럿이면 한 메시가 여러 조각으로 나뉘어 있다. 이어 붙여서 봐야 사이가 구멍이 아니다.
        for p in mesh.primitives() {
            let Some(points) = p.get(&Semantic::Positions) else {
                continue;
            };
            if !has_faces(p.mode()) {
                continue;
            }
            let step = if p.mode() == Mode::Triangles { 3 } else { 1 };
            let used = p.indices().map_or(points.count(), |a| a.count());
            spend(points.count())?;
            spend(used.saturating_mul(3 / step))?;
            let reader = p.reader(data);
            let first = shape.points.len() as u32;
            shape
                .points
                .extend(reader.read_positions().ok_or_else(broken)?);
            let ids: Vec<u32> = match p.indices() {
                Some(_) => reader
                    .read_indices()
                    .ok_or_else(broken)?
                    .into_u32()
                    .map(|i| i.saturating_add(first))
                    .collect(),
                None => (first..shape.points.len() as u32).collect(),
            };
            for i in (0..ids.len().saturating_sub(2)).step_by(step) {
                let [a, b, c] = [ids[i], ids[i + 1], ids[i + 2]];
                let face = match p.mode() {
                    Mode::TriangleStrip if i % 2 == 1 => [b, a, c],
                    Mode::TriangleFan => [ids[0], b, c],
                    _ => [a, b, c],
                };
                // 띠는 멀리 떨어진 면을 이으려고 일부러 겹친 정점을 넣는다.
                if step == 1 && (a == b || b == c || a == c) {
                    continue;
                }
                shape.corners.extend(face);
                shape.ends.push(shape.corners.len());
            }
            let m = p.material();
            let pbr = m.pbr_metallic_roughness();
            let mut sets = vec![
                pbr.base_color_texture().map(|t| t.tex_coord()),
                pbr.metallic_roughness_texture().map(|t| t.tex_coord()),
                m.normal_texture().map(|t| t.tex_coord()),
                m.occlusion_texture().map(|t| t.tex_coord()),
                m.emissive_texture().map(|t| t.tex_coord()),
            ];
            sets.sort_unstable();
            sets.dedup();
            for set in sets.into_iter().flatten() {
                let Some(uv) = p.get(&Semantic::TexCoords(set)) else {
                    shape.uv_missing = true;
                    continue;
                };
                spend(uv.count())?;
                let uv = reader.read_tex_coords(set).ok_or_else(broken)?.into_f32();
                shape.uv_outside += uv.filter(|v| outside(*v)).count();
            }
        }
        shapes.push(shape);
    }
    Ok(shapes)
}

/// 합치기 숲. 이어진 것끼리 같은 뿌리를 가진다.
struct Groups(Vec<u32>);

impl Groups {
    fn new(n: usize) -> Self {
        Self((0..n as u32).collect())
    }

    fn root(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            let up = self.0[self.0[i as usize] as usize];
            self.0[i as usize] = up;
            i = up;
        }
        i
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b) as usize] = a.min(b);
    }

    /// `of`에 든 것들이 몇 무리인가.
    fn count(&mut self, of: impl Iterator<Item = u32>) -> usize {
        let mut roots: Vec<_> = of.map(|i| self.root(i)).collect();
        roots.sort_unstable();
        roots.dedup();
        roots.len()
    }
}

/// 합친 정점의 자리와, 거기 있던 첫 정점의 원래 번호.
type Welded = ([f64; 3], u32);

/// 좌표를 쓸 수 없는 정점.
const BAD: u32 = u32::MAX;

/// 가까운 정점을 합친다. 정점마다 새 번호를, 그리고 새 번호의 자리와 원래 번호, 겹친 정점을 돌려준다.
/// 정점을 나누는 형식에서는 자리가 똑같은 것은 세지 않는다.
fn weld(
    points: &[[f32; 3]],
    splits: bool,
    lo: [f64; 3],
    near: f64,
) -> (Vec<u32>, Vec<Welded>, Vec<u32>) {
    // 칸을 크게 잡아 대부분 한 칸만 본다. 한 칸의 점들은 서로 `near`보다 멀어 얼마 되지 않는다.
    let cell = near * 8.0;
    let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    let mut seen: HashMap<[u32; 3], u32> = HashMap::new();
    let (mut out, mut doubled): (Vec<Welded>, _) = (vec![], vec![]);
    let mut find = |(own, p): (u32, &[f32; 3])| {
        if p.iter().any(|v| !v.is_finite()) {
            return BAD;
        }
        // 0과 -0은 같은 자리다.
        let bits = p.map(|v| (v + 0.0).to_bits());
        if let Some(id) = seen.get(&bits) {
            if !splits {
                doubled.push(own);
            }
            return *id;
        }
        let p = p.map(f64::from);
        let at = |add: f64| [0, 1, 2].map(|i| ((p[i] - lo[i] + add) / cell).floor() as i32);
        let (from, to) = (at(-near), at(near));
        let mut id = None;
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    let there = cells.get(&[x, y, z]).into_iter().flatten();
                    let close = |i: &&u32| length(sub(out[**i as usize].0, p)) <= near;
                    id = id.or(there.copied().find(|i| close(&i)));
                }
            }
        }
        let id = match id {
            Some(id) => {
                doubled.push(own);
                id
            }
            None => {
                out.push((p, own));
                let id = out.len() as u32 - 1;
                cells.entry(at(0.0)).or_default().push(id);
                id
            }
        };
        seen.insert(bits, id);
        id
    };
    let ids = (0..).zip(points).map(&mut find).collect();
    (ids, out, doubled)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// 규칙마다 찾은 수와, 열린 모서리의 수.
fn inspect(shape: &Shape) -> (Counts, usize) {
    let mut span = Span::default();
    shape.points.iter().for_each(|p| span.add(*p));
    let Some((lo, hi)) = span
        .0
        .map(|(lo, hi)| (lo.map(f64::from), hi.map(f64::from)))
    else {
        return Default::default();
    };
    let diagonal = length(sub(hi, lo));
    let near = diagonal * NEAR;
    let (ids, points, doubled) = weld(&shape.points, shape.splits, lo, near);
    let at = |i: u32| sub(points[i as usize].0, lo);

    // 남길 면. 합친 뒤에도 정점이 셋 이상이고 같은 정점을 두 번 지나지 않는다.
    let (mut corners, mut faces, mut degenerate) = (vec![], vec![], vec![]);
    // 조각마다의 부피는 면마다 구한 값을 나중에 모은다.
    let mut volumes = vec![];
    let mut start = 0;
    for &end in &shape.ends {
        let face = &shape.corners[start..end];
        start = end;
        // 없는 정점만 쓰는 면은 짚어 줄 자리가 없다. `placed`에서 찾지 못해 빠진다.
        let first_id = face[0];
        let mut face: Vec<u32> = face
            .iter()
            .map(|i| ids.get(*i as usize).copied().unwrap_or(BAD))
            .collect();
        if face.contains(&BAD) {
            degenerate.push(first_id);
            continue;
        }
        let whole = face.len();
        face.dedup();
        if face.last() == face.first() {
            face.pop();
        }
        let mut each = face.clone();
        each.sort_unstable();
        each.dedup();
        if face.len() < 3 || each.len() < face.len() {
            degenerate.push(first_id);
            continue;
        }
        let (mut normal, mut longest, mut volume) = ([0.0; 3], 0.0_f64, 0.0);
        let first = at(face[0]);
        for (i, &a) in face.iter().enumerate() {
            let (a, b) = (at(a), at(face[(i + 1) % face.len()]));
            longest = longest.max(length(sub(b, a)));
            let turn = cross(sub(a, first), sub(b, first));
            normal = [0, 1, 2].map(|i| normal[i] + turn[i]);
            volume += dot(first, turn);
        }
        // 삼각형이라면 높이가 `near`보다 낮은 것이다.
        if face.len() < whole || length(normal) <= near * longest {
            degenerate.push(first_id);
        }
        let from = corners.len() as u32;
        corners.extend(face);
        faces.push((from, corners.len() as u32));
        volumes.push(volume);
    }

    // 모서리를 (작은 번호, 큰 번호)로 늘어놓아 같은 모서리를 쓰는 면을 모은다.
    let mut edges = Vec::with_capacity(corners.len());
    let mut pieces = Groups::new(points.len());
    for &(from, to) in &faces {
        for i in from..to {
            let next = if i + 1 == to { from } else { i + 1 };
            let (a, b) = (corners[i as usize], corners[next as usize]);
            pieces.join(a, b);
            // 끝점마다 이 면이 그 점에 닿는 자리와, 작은 번호에서 큰 번호로 지나는지도 적는다.
            edges.push(if a < b {
                (a, b, i, next, true)
            } else {
                (b, a, next, i, false)
            });
        }
    }
    edges.sort_unstable();
    let mut fans = Groups::new(corners.len());
    let mut rims = Groups::new(points.len());
    let mut open = vec![false; points.len()];
    // 모서리는 양 끝을 이어 적는다.
    let (mut crowded, mut turned, mut rim) = (vec![], vec![], vec![]);
    for group in edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let (a, b, at_a, at_b, _) = group[0];
        for (_, _, x, y, _) in &group[1..] {
            fans.join(at_a, *x);
            fans.join(at_b, *y);
        }
        // 이웃한 두 면은 모서리를 서로 반대로 지나야 한다.
        let forward = group.iter().filter(|e| e.4).count();
        match group.len() {
            1 => {
                rims.join(a, b);
                rim.extend([a, b]);
            }
            2 if forward == 1 => continue,
            2 => turned.extend([a, b]),
            _ => crowded.extend([a, b]),
        }
        open[pieces.root(a) as usize] = true;
    }

    // 정점마다 닿은 면들이 모서리로 한 무리인가.
    let mut touching: Vec<_> = (0..corners.len() as u32)
        .map(|i| (corners[i as usize], fans.root(i)))
        .collect();
    touching.sort_unstable();
    touching.dedup();
    let pinched = touching
        .chunk_by(|a, b| a.0 == b.0)
        .filter(|g| g.len() > 1)
        .map(|g| g[0].0);

    let mut parts: HashMap<u32, (Span, f64)> = HashMap::new();
    for (&(from, to), volume) in faces.iter().zip(volumes) {
        let part = parts
            .entry(pieces.root(corners[from as usize]))
            .or_default();
        part.1 += volume;
        for &i in &corners[from as usize..to as usize] {
            part.0.add(at(i).map(|v| v as f32));
        }
    }
    let mut parts: Vec<_> = parts.into_iter().collect();
    parts.sort_unstable_by_key(|(root, _)| *root);
    let pieces_where = |keep: &dyn Fn(u32, &Span, f64) -> bool| {
        let kept = parts.iter().filter(|(root, (s, v))| keep(*root, s, *v));
        kept.map(|(root, _)| *root).collect::<Vec<_>>()
    };
    let inverted = pieces_where(&|root, _, volume| !open[root as usize] && volume < 0.0);
    let tiny = pieces_where(&|_, span, _| {
        let size = span.size().unwrap_or_default().map(f64::from);
        length(size) < diagonal * TINY
    });
    let apart = if parts.len() > 1 {
        pieces_where(&|_, _, _| true)
    } else {
        vec![]
    };

    let holes = rims.count(rim.iter().copied());
    let open_edges = rim.len() / 2;
    // 합친 번호를 원래 번호로 되돌린다.
    let first = |ids: Vec<u32>| {
        let mut ids: Vec<_> = ids.into_iter().map(|i| points[i as usize].1).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let each = |ids: Vec<u32>| Found(ids.len(), first(ids));
    let counts = [
        Found(crowded.len() / 2, first(crowded)),
        each(pinched.collect()),
        Found(holes, first(rim)),
        Found(turned.len() / 2, first(turned)),
        each(inverted),
        Found(doubled.len(), doubled),
        Found(degenerate.len(), degenerate),
        each(apart),
        each(tiny),
        Found(usize::from(shape.uv_missing), vec![]),
        Found(shape.uv_outside, vec![]),
    ];
    (counts, open_edges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use studio_core::{
        ErrorCode,
        Severity::{self, Error, Info, Warn},
    };

    fn file(name: &str) -> Vec<u8> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn beside(name: &str) -> Option<Vec<u8>> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).ok()
    }

    fn rules(found: &[Finding]) -> Vec<(&str, Severity)> {
        found
            .iter()
            .map(|f| (f.rule_id.as_str(), f.severity))
            .collect()
    }

    type Cube = (Vec<[f64; 3]>, Vec<Vec<usize>>);

    /// `at`에서 시작하는 한 변 1의 정육면체. `first`는 첫 정점의 번호다.
    fn cube(at: [f64; 3], first: usize) -> Cube {
        let corner = |i: usize| [i >> 2 & 1, i >> 1 & 1, i & 1];
        let points = (0..8).map(|i| [0, 1, 2].map(|a| at[a] + corner(i)[a] as f64));
        let faces = [
            [0, 1, 3, 2],
            [4, 6, 7, 5],
            [0, 4, 5, 1],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 5, 7, 3],
        ];
        let faces = faces.map(|f| f.map(|i| i + first).to_vec());
        (points.collect(), faces.to_vec())
    }

    fn obj((points, faces): Cube) -> Vec<u8> {
        let mut text = "o 상자\n".to_owned();
        for [x, y, z] in points {
            text += &format!("v {x} {y} {z}\n");
        }
        for face in faces {
            let ids: Vec<_> = face.iter().map(|i| (i + 1).to_string()).collect();
            text += &format!("f {}\n", ids.join(" "));
        }
        text.into_bytes()
    }

    fn prop(cube: Cube) -> Vec<Finding> {
        validate("obj", &obj(cube), &beside, Category::Prop, None).unwrap()
    }

    /// 두 번째 상자의 정점 가운데 첫 상자와 자리가 같은 것을 하나로 합친다.
    fn joined(at: [f64; 3]) -> Cube {
        let ((mut points, mut faces), (more, others)) = (cube([0.0; 3], 0), cube(at, 0));
        let ids: Vec<usize> = more
            .into_iter()
            .map(|p| {
                points.iter().position(|q| *q == p).unwrap_or_else(|| {
                    points.push(p);
                    points.len() - 1
                })
            })
            .collect();
        faces.extend(
            others
                .iter()
                .map(|f| f.iter().map(|i| ids[*i]).collect::<Vec<_>>()),
        );
        (points, faces)
    }

    #[test]
    fn tc_m07_02_sound_models_have_no_findings() {
        for name in ["robot.glb", "robot.gltf", "robot.fbx", "robot-text.fbx"] {
            let format = name.rsplit_once('.').unwrap().1;
            let found = validate(format, &file(name), &beside, Category::Character, Some(24));
            assert_eq!(found.unwrap(), [], "{name}");
        }
        let robot = file("robot.obj");
        let found = validate("obj", &robot, &beside, Category::Prop, None);
        assert_eq!(found.unwrap(), []);
        assert_eq!(prop(cube([0.0; 3], 0)), []);
    }

    #[test]
    fn tc_m07_02_each_defect_raises_only_its_rule() {
        let only = |name: &str, severity, count: u32, cube: Cube| {
            let found = prop(cube);
            assert_eq!(rules(&found), [(name, severity)]);
            assert_eq!(found[0].evidence["count"], count, "{name}");
            assert_eq!(found[0].evidence["meshes"], json!(["상자"]), "{name}");
        };
        let sound = || cube([0.0; 3], 0);

        only("mesh.non_manifold_edge", Error, 1, joined([1.0, 1.0, 0.0]));
        only("mesh.non_manifold_vertex", Warn, 1, joined([1.0; 3]));

        let mut open = sound();
        open.1.pop();
        only("mesh.boundary", Warn, 1, open.clone());
        open.1.remove(0);
        let found = prop(open);
        assert_eq!(found[0].evidence["edges"], 6, "이웃한 두 면이 없다");

        let mut flipped = sound();
        flipped.1[0].reverse();
        only("mesh.winding", Error, 4, flipped);

        let mut inside_out = sound();
        inside_out.1.iter_mut().for_each(|f| f.reverse());
        only("mesh.inverted", Warn, 1, inside_out.clone());
        // 열린 조각은 어디가 안쪽인지 부피로 알 수 없다.
        inside_out.1.pop();
        only("mesh.boundary", Warn, 1, inside_out);

        // 자리가 같거나 거의 같은 정점은 붙은 것으로 보아 구멍이라고 하지 않는다.
        for gap in [0.0, 1e-6] {
            let mut split = sound();
            split.0.push([gap, 0.0, 0.0]);
            split.1[0][0] = 8;
            only("mesh.duplicate_vertex", Info, 1, split);
        }

        let mut folded = sound();
        folded.1.push(vec![0, 0, 1]);
        only("mesh.degenerate", Warn, 1, folded);
        // 정점 하나를 거듭 적었을 뿐인 면은 빼지 않는다. 빼면 구멍이 생긴다.
        let mut repeated = sound();
        repeated.1[0] = vec![0, 0, 1, 3, 2];
        only("mesh.degenerate", Warn, 1, repeated);
        // 0번과 1번 사이에 점을 하나 넣어 생긴, 넓이가 없는 삼각형
        let mut sliver = sound();
        sliver.0.push([0.0, 0.0, 0.5]);
        sliver.1[0] = vec![0, 8, 1, 3, 2];
        sliver.1.push(vec![0, 1, 8]);
        only("mesh.degenerate", Warn, 1, sliver);

        let (mut points, mut faces) = sound();
        let (more, others) = cube([3.0, 0.0, 0.0], 8);
        points.extend(&more);
        faces.extend(others.clone());
        only("mesh.components", Info, 2, (points.clone(), faces.clone()));
        for p in &mut points[8..] {
            *p = p.map(|v| 3.0 + v * 0.001);
        }
        let found = prop((points, faces));
        assert_eq!(
            rules(&found),
            [("mesh.components", Info), ("mesh.tiny_component", Info)]
        );
    }

    /// `robot.gltf`의 내용을 바꾼다.
    fn gltf(change: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut v = serde_json::from_slice(&file("robot.gltf")).unwrap();
        change(&mut v);
        serde_json::to_vec(&v).unwrap()
    }

    /// 로봇 전체를 한 노드 밑에 넣고 옮긴다.
    fn placed(how: Value) -> Vec<u8> {
        gltf(|v| {
            let mut node = how;
            node["children"] = json!([0, 3, 4]);
            v["nodes"].as_array_mut().unwrap().push(node);
            v["scenes"][0]["nodes"] = json!([5]);
        })
    }

    #[test]
    fn tc_m20_06_limits_scale_axis_and_uv_are_errors() {
        let check = |bytes: &[u8], category, max| {
            let found = validate("gltf", bytes, &beside, category, max).unwrap();
            let rules = rules(&found);
            rules
                .into_iter()
                .map(|(r, s)| (r.to_owned(), s))
                .collect::<Vec<_>>()
        };
        let one = |rule: &str, severity| vec![(rule.to_owned(), severity)];
        let robot = file("robot.gltf");
        let person = Category::Character;
        assert_eq!(
            check(&robot, person, Some(23)),
            one("mesh.poly_limit", Error)
        );

        let large = placed(json!({"scale": [100, 100, 100]}));
        assert_eq!(check(&large, person, None), one("mesh.scale", Error));
        let small = placed(json!({"scale": [0.1, 0.1, 0.1]}));
        assert_eq!(check(&small, person, None), one("mesh.scale", Error));
        // 사람처럼 얇게 줄여 앞으로 눕힌다. 높이가 0.4m가 되어 크기에도 걸린다.
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let lying = placed(json!({"rotation": [half, 0, 0, half], "scale": [0.4, 1, 0.4]}));
        assert_eq!(check(&lying, person, None)[0].0, "mesh.scale");
        assert_eq!(check(&lying, person, None)[1], ("mesh.axis".into(), Error));
        let floating = placed(json!({"translation": [0, -0.85, 0]}));
        assert_eq!(check(&floating, person, None), one("mesh.axis", Error));
        let found = validate("gltf", &lying, &beside, person, None).unwrap();
        assert!(found[1].message.contains("누워"));
        for odd in [&large, &small, &lying, &floating] {
            assert_eq!(
                check(odd, Category::Prop, None),
                [],
                "소품은 크기가 다양하다"
            );
        }

        let bare = gltf(|v| {
            let part = &mut v["meshes"][1]["primitives"][0]["attributes"];
            part.as_object_mut().unwrap().remove("TEXCOORD_0");
        });
        assert_eq!(check(&bare, person, None), one("mesh.uv_missing", Error));
        let text = String::from_utf8(file("robot.obj")).unwrap();
        let text = (1..5).fold(text, |t, i| t.replace(&format!("/{i}"), ""));
        let found = validate("obj", text.as_bytes(), &beside, Category::Prop, None).unwrap();
        assert_eq!(rules(&found), [("mesh.uv_missing", Error)]);
        // 그림을 입히지 않는 몸통에는 UV가 없어도 된다.
        let bare = gltf(|v| {
            let part = &mut v["meshes"][0]["primitives"][0]["attributes"];
            part.as_object_mut().unwrap().remove("TEXCOORD_0");
        });
        assert_eq!(check(&bare, person, None), []);
        // 정점 자리를 UV로 읽으면 0보다 작은 값이 있다.
        let outside = gltf(|v| {
            v["accessors"][8]["bufferView"] = json!(6);
            v["bufferViews"][6]["byteStride"] = json!(12);
        });
        assert_eq!(check(&outside, person, None), one("mesh.uv_range", Warn));
    }

    #[test]
    fn size_without_a_unit_is_a_warning() {
        let found = validate(
            "obj",
            &file("robot.obj"),
            &beside,
            Category::Character,
            None,
        );
        assert_eq!(rules(&found.unwrap()), [("mesh.scale", Warn)]);
    }

    #[test]
    fn a_model_that_cannot_be_read_does_not_pass() {
        let check = |bytes: &[u8], read: Read<'_>| {
            validate("gltf", bytes, read, Category::Prop, None)
                .unwrap_err()
                .code
        };
        let robot = file("robot.gltf");
        assert_eq!(check(&robot, &|_| None), ErrorCode::SidecarMissing);
        let short = |_: &str| Some(vec![0; 100]);
        assert_eq!(check(&robot, &short), ErrorCode::FileTruncated);
        let huge = gltf(|v| v["accessors"][0]["count"] = json!(4_000_000_000_u32));
        assert_eq!(check(&huge, &beside), ErrorCode::LimitExceeded);
    }

    #[test]
    fn places_are_where_the_viewer_draws_them() {
        let spots = |found: &[Finding], rule: &str| {
            let f = found.iter().find(|f| f.rule_id == rule).unwrap();
            serde_json::from_value::<Vec<[f32; 3]>>(f.evidence["spots"].clone()).unwrap()
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3);
        // 몸통의 마지막 면을 빼면 네 귀퉁이가 열린다. glTF는 cm와 뼈를, FBX는 cm와 Z축을 거친다.
        let gltf = gltf(|v| v["accessors"][5]["count"] = json!(30));
        let text = String::from_utf8(file("robot-text.fbx")).unwrap();
        let fbx = text.replacen(",1,5,7,-4", "", 1);
        let fbx = fbx.replacen("PolygonVertexIndex: *24", "PolygonVertexIndex: *20", 1);
        assert_ne!(fbx, text);
        for (format, bytes) in [("gltf", gltf), ("fbx", fbx.into_bytes())] {
            let found = validate(format, &bytes, &beside, Category::Prop, None).unwrap();
            let spots = spots(&found, "mesh.boundary");
            assert_eq!(spots.len(), 4, "{format}");
            for want in [
                [-0.3, 0.1, 0.2],
                [0.3, 0.1, 0.2],
                [0.3, 1.7, 0.2],
                [-0.3, 1.7, 0.2],
            ] {
                assert!(spots.iter().any(|s| near(*s, want)), "{format} {spots:?}");
            }
        }

        let mut split = cube([0.0; 3], 0);
        split.0.push([1e-6, 0.0, 0.0]);
        split.1[0][0] = 8;
        assert_eq!(
            spots(&prop(split), "mesh.duplicate_vertex"),
            [[1e-6, 0.0, 0.0]]
        );
        // 앞에 겹친 정점이 있으면 합친 번호와 파일의 번호가 어긋난다.
        let mut shifted = cube([0.0; 3], 1);
        shifted.0.insert(0, [0.0; 3]);
        shifted.1[0][0] = 0;
        shifted.1.pop();
        let rim = spots(&prop(shifted), "mesh.boundary");
        assert!(rim.len() == 4 && rim.iter().all(|p| p[2] == 1.0), "{rim:?}");
        let mut flat = cube([0.0; 3], 0);
        for i in 0..1500 {
            let at = f64::from(i) * 10.0;
            let first = flat.0.len();
            flat.0
                .extend([[at, 5.0, 0.0], [at, 6.0, 0.0], [at, 5.0, 1.0]]);
            flat.1.push(vec![first, first + 1, first + 2]);
        }
        let found = prop(flat);
        assert_eq!(spots(&found, "mesh.boundary").len(), MAX_SPOTS);
        assert_eq!(found[0].evidence["count"], 1500, "수는 끝까지 센다");
    }

    #[test]
    fn close_vertices_are_joined_across_cells() {
        let points = [
            [7.6, 0.0, 0.0],
            [8.4, 0.0, 0.0],
            [9.8, 0.0, 0.0],
            [0.0; 3],
            [-0.0; 3],
            [f32::NAN, 0.0, 0.0],
        ];
        let (ids, kept, doubled) = weld(&points, true, [0.0; 3], 1.0);
        assert_eq!(ids, [0, 0, 1, 2, 2, BAD]);
        assert_eq!(
            (kept.len(), doubled.len()),
            (3, 1),
            "0과 -0은 똑같은 자리다"
        );
        assert_eq!(weld(&points, false, [0.0; 3], 1.0).2.len(), 2);
    }

    /// 사면체의 네 점과 `parts`(그리는 방식, 정점이 시작하는 자리, 번호)로 만든 메시를 검사한다.
    fn tetrahedron(parts: &[(u32, u32, &[u16])]) -> Vec<Finding> {
        let points: [[f32; 3]; 4] = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let floats = points.iter().flatten();
        let mut bin: Vec<u8> = floats.flat_map(|v| v.to_le_bytes()).collect();
        let (mut views, mut accessors, mut primitives) = (vec![], vec![], vec![]);
        for (mode, skip, ids) in parts {
            let n = accessors.len();
            views.push(json!({"buffer": 0, "byteOffset": skip * 12, "byteLength": 48 - skip * 12}));
            views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": ids.len() * 2}));
            accessors.push(
                json!({"bufferView": n, "componentType": 5126, "count": 4 - skip,
                "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 1]}),
            );
            accessors.push(
                json!({"bufferView": n + 1, "componentType": 5123, "count": ids.len(),
                "type": "SCALAR"}),
            );
            primitives.push(json!({"attributes": {"POSITION": n}, "indices": n + 1, "mode": mode}));
            bin.extend(ids.iter().flat_map(|i| i.to_le_bytes()));
        }
        let text = json!({
            "asset": {"version": "2.0"}, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": primitives}], "bufferViews": views, "accessors": accessors,
            "buffers": [{"uri": "a.bin", "byteLength": bin.len()}]
        });
        let bytes = serde_json::to_vec(&text).unwrap();
        validate("gltf", &bytes, &|_| Some(bin.clone()), Category::Prop, None).unwrap()
    }

    #[test]
    fn strips_and_fans_are_read_like_triangles() {
        let inverted = [("mesh.inverted", Warn)];
        let list: &[u16] = &[0, 1, 2, 2, 1, 3, 2, 3, 0, 0, 3, 1];
        assert_eq!(rules(&tetrahedron(&[(4, 0, list)])), inverted);
        // 띠의 끝에는 다음 띠로 건너뛰려고 겹친 번호가 들어가기도 한다.
        let strip: &[u16] = &[0, 1, 2, 3, 0, 1, 1];
        assert_eq!(rules(&tetrahedron(&[(5, 0, strip)])), inverted);
        // 0번을 둘러싼 세 면과 바닥 한 면
        let parts: &[(u32, u32, &[u16])] = &[(6, 0, &[0, 1, 2, 3, 1]), (4, 0, &[2, 1, 3])];
        assert_eq!(rules(&tetrahedron(parts)), inverted);
    }

    #[test]
    fn parts_with_different_materials_are_one_mesh() {
        // 앞 조각은 1~3번 점만 가진다. 뒤 조각의 번호와 섞이면 구멍이 생긴다.
        let parts: &[(u32, u32, &[u16])] =
            &[(4, 1, &[0, 1, 2]), (4, 0, &[0, 2, 1, 2, 0, 3, 0, 1, 3])];
        assert_eq!(tetrahedron(parts), []);
        // 앞에 든 선은 검사하지 않는다. 그 점을 세면 엉뚱한 자리를 짚는다.
        let parts: &[(u32, u32, &[u16])] = &[(1, 1, &[0, 1]), (4, 0, &[0, 2, 1])];
        let spots = &tetrahedron(parts)[0].evidence["spots"];
        assert_eq!(
            *spots,
            json!([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
        );
    }
}
