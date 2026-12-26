//! 모델을 표준 좌표로 맞춘다. 모양과 동작은 건드리지 않고, 장면 맨 위에 옮기고 돌리고 키우는 노드를 하나 더한다.

use serde_json::{Value, json};
use studio_core::{AppError, ErrorCode, ModelNormalize, Result, recipe::UpAxis};

use super::open;

/// 긴 변의 이만큼까지는 어긋나도 맞은 것으로 본다.
const SLACK: f64 = 1e-5;

/// GLB를 표준 좌표로 맞춘다. 이미 맞으면 `None`이다.
pub fn normalize(glb: &[u8], to: &ModelNormalize) -> Result<Option<Vec<u8>>> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    if !(1e-6..=1e6).contains(&to.scale) || !to.turn.is_multiple_of(90) || to.turn >= 360 {
        return Err(bad("크기나 각도가 올바르지 않습니다"));
    }
    let (lo, hi) = open("glb", glb, &|_| None, false)?
        .span
        .0
        .ok_or_else(|| bad("모델의 크기를 잴 수 없습니다"))?;
    let turned = |p: [f32; 3]| {
        let [x, y, z] = p.map(f64::from);
        let [x, y, z] = match to.up {
            UpAxis::Y => [x, y, z],
            UpAxis::Z => [x, z, -y],
        };
        let [x, z] = match to.turn {
            90 => [z, -x],
            180 => [-x, -z],
            270 => [-z, x],
            _ => [x, z],
        };
        [x, y, z].map(|v| v * to.scale)
    };
    // 90도씩만 돌리므로 상자의 두 꼭짓점만 옮겨도 정확하다.
    let (a, b) = (turned(lo), turned(hi));
    let middle = |i: usize| -(a[i] + b[i]) / 2.0;
    let center = |i| if to.center { middle(i) } else { 0.0 };
    let shift = [center(0), -a[1].min(b[1]), center(2)];
    let side = (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
    let still = to.scale == 1.0 && to.up == UpAxis::Y && to.turn == 0;
    if still && shift.iter().all(|v| v.abs() <= side * SLACK) {
        return Ok(None);
    }

    let (sin, cos) = (f64::from(to.turn) / 2.0).to_radians().sin_cos();
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let rotation = match to.up {
        UpAxis::Y => [0.0, sin, 0.0, cos],
        UpAxis::Z => [-cos * half, sin * half, sin * half, cos * half],
    };
    let scale = [to.scale; 3];
    let node = json!({
        "name": "root", "translation": shift, "rotation": rotation, "scale": scale,
    });
    Ok(Some(on_top(glb, node)?))
}

/// `keep`번째 동작만 남긴 GLB. Blender는 가져오면서 첫 동작의 자세를 취하므로, 그릴 것만 넘긴다.
pub fn only_clip(glb: &[u8], keep: Option<u32>) -> Result<Vec<u8>> {
    edit(glb, |json| {
        let all = json.as_object_mut().ok_or_else(broken)?;
        let clips = all.remove("animations");
        if let Some(i) = keep {
            let clip = clips
                .as_ref()
                .and_then(|c| c.get(i as usize))
                .ok_or_else(|| AppError::new(ErrorCode::NoAnimation))?;
            all.insert("animations".into(), json!([clip]));
        }
        Ok(())
    })
}

/// 장면의 모든 것을 `node` 아래에 넣는다.
fn on_top(glb: &[u8], mut node: Value) -> Result<Vec<u8>> {
    edit(glb, |json| {
        // 다른 장면이 같은 노드를 쓰면 부모가 둘이 된다.
        if json["scenes"].as_array().is_none_or(|s| s.len() != 1) {
            return Err(AppError::new(ErrorCode::FormatUnsupported)
                .with_detail("장면이 하나인 파일만 맞출 수 있습니다"));
        }
        let nodes = json["nodes"].as_array_mut().ok_or_else(broken)?;
        let top = nodes.len();
        nodes.push(Value::Null);
        let scene = &mut json["scenes"][0]["nodes"];
        node["children"] = std::mem::replace(scene, json!([top]));
        json["nodes"][top] = node;
        Ok(())
    })
}

fn broken() -> AppError {
    AppError::new(ErrorCode::FileTruncated)
}

/// GLB의 정보만 고친다. 모양과 그림이 든 뒷부분은 그대로 둔다.
fn edit(glb: &[u8], change: impl FnOnce(&mut Value) -> Result<()>) -> Result<Vec<u8>> {
    let len = glb
        .get(12..)
        .and_then(|b| b.first_chunk())
        .ok_or_else(broken)?;
    let end = 20 + u32::from_le_bytes(*len) as usize;
    let text = glb.get(20..end).ok_or_else(broken)?;
    let mut json: Value = serde_json::from_slice(text).map_err(|e| broken().with_detail(e))?;
    change(&mut json)?;

    let mut text = json.to_string();
    text.extend(std::iter::repeat_n(
        ' ',
        text.len().next_multiple_of(4) - text.len(),
    ));
    let rest = &glb[end..];
    let size = |n: usize| {
        u32::try_from(n)
            .map(u32::to_le_bytes)
            .map_err(|_| AppError::new(ErrorCode::LimitExceeded))
    };
    let total = size(20 + text.len() + rest.len())?;
    Ok([
        &glb[..8],
        &total,
        &size(text.len())?,
        b"JSON",
        text.as_bytes(),
        rest,
    ]
    .concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::probe;

    const KEEP: ModelNormalize = ModelNormalize {
        scale: 1.0,
        up: UpAxis::Y,
        turn: 0,
        center: true,
        blender: None,
    };

    /// 점 네 개로 된 모델. 코가 앞(+Z)으로 나와 있어 어디를 보는지 알 수 있다.
    const PERSON: [[f32; 3]; 4] = [
        [-0.3, 0.0, -0.1],
        [0.5, 0.2, -0.1],
        [0.1, 1.7, 0.0],
        [0.1, 1.5, 0.3],
    ];

    fn glb(points: [[f32; 3]; 4], more: &str) -> Vec<u8> {
        let mut data: Vec<u8> = points
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        data.extend([0_u16, 1, 2, 0, 1, 3].iter().flat_map(|i| i.to_le_bytes()));
        let edge = |f: fn(f32, f32) -> f32| {
            let all = points
                .into_iter()
                .reduce(|a, b| [0, 1, 2].map(|i| f(a[i], b[i])));
            format!("{:?}", all.unwrap())
        };
        let (min, max) = (edge(f32::min), edge(f32::max));
        let mut json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}{more}],"nodes":[{{"mesh":0}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":{min},"max":{max}}},
            {{"bufferView":1,"componentType":5123,"count":6,"type":"SCALAR"}}],
            "bufferViews":[{{"buffer":0,"byteLength":48}},{{"buffer":0,"byteOffset":48,"byteLength":12}}],
            "buffers":[{{"byteLength":60}}]}}"#
        );
        while json.len() % 4 != 0 {
            json.push(' ');
        }
        let mut out = b"glTF\x02\0\0\0".to_vec();
        out.extend((12 + 8 + json.len() as u32 + 8 + 60).to_le_bytes());
        for (name, part) in [(b"JSON", json.as_bytes()), (b"BIN\0", &data)] {
            out.extend((part.len() as u32).to_le_bytes());
            out.extend(name);
            out.extend(part);
        }
        out
    }

    /// 정점이 놓인 자리.
    fn placed(glb: &[u8]) -> Vec<[f32; 3]> {
        let model = open("glb", glb, &|_| None, true).unwrap();
        model.shapes.into_iter().flat_map(|s| s.placed).collect()
    }

    fn close(a: &[[f32; 3]], b: &[[f32; 3]]) {
        assert_eq!(a.len(), b.len());
        let far = a.iter().flatten().zip(b.iter().flatten());
        assert!(
            far.clone().all(|(a, b)| (a - b).abs() < 1e-4),
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn tc_m07_03_the_same_model_in_other_units_and_axes_ends_up_the_same() {
        let want = PERSON.map(|[x, y, z]| [x - 0.1, y, z - 0.1]);
        // 미터, 바닥이 떠 있고 옆으로 비켜 있다.
        let metres = PERSON.map(|[x, y, z]| [x + 3.0, y + 0.5, z - 2.0]);
        let made = normalize(&glb(metres, ""), &KEEP).unwrap().unwrap();
        close(&placed(&made), &want);
        // 센티미터, 뒤를 보고 있다.
        let back = PERSON.map(|[x, y, z]| [-x * 100.0, y * 100.0, -z * 100.0]);
        let to = ModelNormalize {
            scale: 0.01,
            turn: 180,
            ..KEEP
        };
        close(
            &placed(&normalize(&glb(back, ""), &to).unwrap().unwrap()),
            &want,
        );
        // 인치, Z가 위이고 앞은 -Y다.
        let inches = PERSON.map(|[x, y, z]| [x / 0.0254, -z / 0.0254, y / 0.0254]);
        let to = ModelNormalize {
            scale: 0.0254,
            up: UpAxis::Z,
            ..KEEP
        };
        close(
            &placed(&normalize(&glb(inches, ""), &to).unwrap().unwrap()),
            &want,
        );
    }

    #[test]
    fn turning_goes_counterclockwise_seen_from_above() {
        let to = ModelNormalize {
            turn: 90,
            center: false,
            ..KEEP
        };
        let made = normalize(&glb(PERSON, ""), &to).unwrap().unwrap();
        close(&placed(&made), &PERSON.map(|[x, y, z]| [z, y, -x]));
        // 눕힌 것을 세우면서 돌린다.
        let to = ModelNormalize {
            up: UpAxis::Z,
            turn: 270,
            center: false,
            ..KEEP
        };
        let lying = PERSON.map(|[x, y, z]| [x, -z, y]);
        let made = normalize(&glb(lying, ""), &to).unwrap().unwrap();
        close(&placed(&made), &PERSON.map(|[x, y, z]| [-z, y, x]));
    }

    #[test]
    fn the_middle_can_be_left_where_the_author_put_it() {
        let up = PERSON.map(|[x, y, z]| [x, y + 1.0, z]);
        let to = ModelNormalize {
            center: false,
            ..KEEP
        };
        close(
            &placed(&normalize(&glb(up, ""), &to).unwrap().unwrap()),
            &PERSON,
        );
    }

    #[test]
    fn bones_motion_and_pictures_are_kept() {
        let robot = std::fs::read("../../tests/fixtures/model/robot.glb").unwrap();
        let none = |_: &str| None;
        let was = probe("glb", &robot, &none).unwrap();
        let to = ModelNormalize { scale: 2.0, ..KEEP };
        let mut now = probe("glb", &normalize(&robot, &to).unwrap().unwrap(), &none).unwrap();
        let size = now.size.take().unwrap().map(|v| (v * 1e3).round() / 1e3);
        assert_eq!(size, [2.0, 3.4, 2.0]);
        assert_eq!(now, crate::mesh::ModelInfo { size: None, ..was });
    }

    #[test]
    fn only_the_wanted_clip_is_left() {
        let robot = std::fs::read("../../tests/fixtures/model/robot.glb").unwrap();
        let was = probe("glb", &robot, &|_| None).unwrap();
        assert_eq!(was.clips.len(), 2);
        let kept = |keep| only_clip(&robot, keep).map(|glb| probe("glb", &glb, &|_| None).unwrap());
        assert_eq!(kept(Some(1)).unwrap().clips, was.clips[1..]);
        assert_eq!(kept(Some(2)).unwrap_err().code, ErrorCode::NoAnimation);
        let now = kept(None).unwrap();
        assert_eq!(
            now,
            crate::mesh::ModelInfo {
                clips: vec![],
                ..was
            }
        );
    }

    #[test]
    fn what_cannot_be_done_is_said() {
        let code = |glb: &[u8], to| normalize(glb, &to).unwrap_err();
        for to in [
            ModelNormalize { scale: 0.0, ..KEEP },
            ModelNormalize {
                scale: f64::NAN,
                ..KEEP
            },
            ModelNormalize { scale: 1e9, ..KEEP },
            ModelNormalize { turn: 45, ..KEEP },
        ] {
            assert_eq!(code(&glb(PERSON, ""), to).code, ErrorCode::InvalidInput);
        }
        let done = normalize(&glb(PERSON, ""), &KEEP).unwrap().unwrap();
        assert_eq!(
            normalize(&done, &KEEP).unwrap(),
            None,
            "두 번 맞추지 않는다"
        );
        let e = code(&glb(PERSON, r#",{"nodes":[0]}"#), KEEP);
        assert!(e.detail.unwrap().contains("장면"));
        assert_eq!(code(b"glTF", KEEP).code, ErrorCode::FileTruncated);
    }
}
