use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AlphaMode, AppError, ErrorCode, Result};

/// 프로젝트의 그림 규격. 저장하면 바뀌지 않는 리비전이 된다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StylePreset {
    pub schema_version: u32,
    pub canvas: Canvas,
    /// 도트 하나가 차지하는 화면 픽셀 수.
    pub pixel_size: u32,
    /// 팔레트 에셋의 리비전. 없으면 색을 바꾸지 않는다.
    pub palette_revision_id: Option<String>,
    pub alpha: AlphaRule,
    pub scale: ScaleRule,
    pub camera: Camera,
    pub directions: Vec<Direction>,
    pub anchor: Anchor,
    pub animation: Animation,
    /// 3D 모델 하나의 삼각형 상한. 없으면 검사하지 않는다.
    #[serde(default)]
    pub max_triangles: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AlphaRule {
    pub threshold: u8,
    pub mode: AlphaMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ScaleRule {
    pub method: ScaleMethod,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Camera {
    pub projection: Projection,
    pub elevation_deg: f64,
    pub pixels_per_meter: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Anchor {
    pub kind: AnchorKind,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Animation {
    pub fps: u32,
    pub name_pattern: String,
}

crate::types::str_enum!(
    /// 줄이는 방법. `mode`는 칸마다 가장 많은 색을 고르고, `superpixel`은 칸의 모양을 그림에 맞춰
    /// 눈과 입을 살리고, `contrast`는 가는 윤곽선과 눈에 띄는 색을 살린다. 키울 때는 모두 가장 가까운 픽셀을 쓴다.
    ScaleMethod {
        Nearest = "nearest", Mode = "mode", Superpixel = "superpixel", Contrast = "contrast",
    }
);
crate::types::str_enum!(Projection { Orthographic = "orthographic", Perspective = "perspective" });
crate::types::str_enum!(AnchorKind { GroundCenter = "ground_center", Center = "center", Custom = "custom" });
crate::types::str_enum!(
    /// 화면에서 대상이 바라보는 방향. S에서 시작해 22.5도씩 돈다.
    Direction {
        S = "S", SSE = "SSE", SE = "SE", ESE = "ESE", E = "E", ENE = "ENE", NE = "NE", NNE = "NNE",
        N = "N", NNW = "NNW", NW = "NW", WNW = "WNW", W = "W", WSW = "WSW", SW = "SW", SSW = "SSW",
    }
);

impl Direction {
    /// 이 방향을 보려면 대상의 앞에 있는 카메라가 대상을 도는 각도. 위에서 보아 시계 반대 방향이다.
    pub fn azimuth_deg(self) -> f64 {
        f64::from(16 - self as u8) % 16.0 * 22.5
    }
}

impl Default for StylePreset {
    fn default() -> Self {
        Self {
            schema_version: 1,
            canvas: Canvas {
                width: 128,
                height: 128,
            },
            pixel_size: 1,
            palette_revision_id: None,
            alpha: AlphaRule {
                threshold: 128,
                mode: AlphaMode::Binary,
            },
            scale: ScaleRule {
                method: ScaleMethod::Nearest,
            },
            camera: Camera {
                projection: Projection::Orthographic,
                elevation_deg: 35.264,
                pixels_per_meter: 64.0,
            },
            directions: Direction::ALL.iter().copied().step_by(2).collect(),
            anchor: Anchor {
                kind: AnchorKind::GroundCenter,
                x: 64,
                y: 116,
            },
            animation: Animation {
                fps: 12,
                name_pattern: "{asset}_{action}_{dir}_{frame:02}".into(),
            },
            max_triangles: None,
        }
    }
}

impl StylePreset {
    pub fn validate(&self) -> Result<()> {
        let check = |ok: bool, field: &str, rule: &str| {
            if ok {
                Ok(())
            } else {
                Err(AppError::new(ErrorCode::PresetInvalid).with_detail(format!("{field}: {rule}")))
            }
        };
        let Canvas {
            width: w,
            height: h,
        } = self.canvas;
        check(
            self.schema_version == 1,
            "schema_version",
            "1만 읽을 수 있습니다",
        )?;
        check(
            (1..=8192).contains(&w) && (1..=8192).contains(&h),
            "canvas",
            "한 변은 1~8192입니다",
        )?;
        let p = self.pixel_size;
        check(
            p > 0 && w.is_multiple_of(p) && h.is_multiple_of(p),
            "pixel_size",
            "캔버스 크기를 나누어떨어지게 해야 합니다",
        )?;
        check(
            self.max_triangles != Some(0),
            "max_triangles",
            "1 이상이어야 합니다",
        )?;
        let c = &self.camera;
        check(
            (-90.0..=90.0).contains(&c.elevation_deg)
                && c.pixels_per_meter.is_finite()
                && c.pixels_per_meter > 0.0,
            "camera",
            "각도는 -90~90, 미터당 픽셀은 0보다 커야 합니다",
        )?;
        let unique = self
            .directions
            .iter()
            .enumerate()
            .all(|(i, d)| !self.directions[..i].contains(d));
        check(
            !self.directions.is_empty() && unique,
            "directions",
            "하나 이상이고 겹치지 않아야 합니다",
        )?;
        check(
            self.anchor.x <= w && self.anchor.y <= h,
            "anchor",
            "캔버스 안에 있어야 합니다",
        )?;
        check(
            (1..=120).contains(&self.animation.fps),
            "animation",
            "초당 1~120프레임입니다",
        )?;
        check(
            pattern_is_valid(&self.animation.name_pattern),
            "name_pattern",
            "{asset}이 있어야 하고 {action}, {dir}, {frame}, {frame:02}만 더 쓸 수 있습니다",
        )
    }
}

fn pattern_is_valid(pattern: &str) -> bool {
    let mut rest = pattern;
    let mut has_asset = false;
    while let Some(open) = rest.find('{') {
        let Some(len) = rest[open..].find('}') else {
            return false;
        };
        match &rest[open + 1..open + len] {
            "asset" => has_asset = true,
            "action" | "dir" | "frame" | "frame:02" | "frame:03" | "frame:04" => {}
            _ => return false,
        }
        rest = &rest[open + len + 1..];
    }
    has_asset && !rest.contains('}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tc_m04_01_round_trip_and_unknown_field() {
        let p = StylePreset::default();
        p.validate().unwrap();
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(serde_json::from_value::<StylePreset>(v.clone()).unwrap(), p);

        let mut typo = v.clone();
        typo["pixle_size"] = json!(2);
        assert!(serde_json::from_value::<StylePreset>(typo).is_err());
        let mut nested = v;
        nested["alpha"]["treshold"] = json!(3);
        assert!(serde_json::from_value::<StylePreset>(nested).is_err());
    }

    /// 설계 문서의 예시를 실제로 읽을 수 있어야 한다.
    #[test]
    fn design_document_example_is_valid() {
        let doc = include_str!("../../../docs/data-model.md").replace("\r\n", "\n");
        let from = doc.find("### 7.1").unwrap();
        let body = &doc[from + doc[from..].find("```json\n").unwrap() + 8..];
        let p: StylePreset = serde_json::from_str(&body[..body.find("```").unwrap()]).unwrap();
        p.validate().unwrap();
        let names: Vec<_> = p.directions.iter().map(|d| d.as_str()).collect();
        assert_eq!(names, ["S", "SE", "E", "NE", "N", "NW", "W", "SW"]);
        // docs/3d-to-2d-pipeline.md의 예와 같다.
        let turn = |d: Direction| d.azimuth_deg();
        assert_eq!(
            [
                Direction::S,
                Direction::SSE,
                Direction::E,
                Direction::N,
                Direction::W
            ]
            .map(turn),
            [0.0, 337.5, 270.0, 180.0, 90.0]
        );
    }

    #[test]
    fn rejects_out_of_range_values() {
        type Case = (&'static str, fn(&mut StylePreset));
        let cases: [Case; 11] = [
            ("schema_version", |p| p.schema_version = 2),
            ("canvas", |p| p.canvas.width = 0),
            ("canvas", |p| p.canvas.height = 40_000),
            ("pixel_size", |p| p.pixel_size = 0),
            ("pixel_size", |p| p.pixel_size = 3),
            ("camera", |p| p.camera.pixels_per_meter = f64::NAN),
            ("directions", |p| p.directions.clear()),
            ("directions", |p| {
                p.directions = vec![Direction::S, Direction::S]
            }),
            ("anchor", |p| p.anchor.y = 129),
            ("animation", |p| p.animation.fps = 0),
            ("name_pattern", |p| {
                p.animation.name_pattern = "{asset}_{who}".into()
            }),
        ];
        for (field, change) in cases {
            let mut p = StylePreset::default();
            change(&mut p);
            let e = p.validate().unwrap_err();
            assert_eq!(e.code, ErrorCode::PresetInvalid);
            assert!(e.detail.unwrap().starts_with(field), "{field}");
        }
    }
}
