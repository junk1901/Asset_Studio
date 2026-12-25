use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AlphaMode, AnchorKind, AppError, ErrorCode, Result, ScaleMethod, StylePreset, VerticalAlign,
};

/// 결과를 다시 만드는 데 필요한 처리 순서. 결과 리비전과 함께 저장한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Recipe {
    pub schema_version: u32,
    pub preset_revision_id: Option<String>,
    pub nodes: Vec<Node>,
    pub tools: Vec<Tool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Node {
    pub key: String,
    #[serde(flatten)]
    pub op: Op,
    pub version: u32,
    pub inputs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Tool {
    pub kind: String,
    pub version: String,
}

/// 처리 하나. 결과가 달라지게 고치면 노드 버전을 올린다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
#[ts(export)]
pub enum Op {
    AlphaClean(AlphaClean),
    PixelSnap(PixelSnap),
    CropTrim(CropTrim),
    PixelResize(PixelResize),
    Pad(Pad),
    PaletteMap(PaletteMap),
}

macro_rules! params {
    ($($(#[$doc:meta])* $name:ident { $($field:ident: $ty:ty),* $(,)? })+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(deny_unknown_fields)]
        #[ts(export)]
        pub struct $name { $(pub $field: $ty,)* }
    )+};
}

params! {
    AlphaClean { threshold: u8, mode: AlphaMode }
    /// 가짜 도트를 칸마다 픽셀 하나로 줄인다. `cell`이 없으면 칸 크기를 찾아 쓴다.
    PixelSnap { cell: Option<f64> }
    CropTrim {}
    PixelResize { method: ScaleMethod, width: u32, height: u32, fit: Fit, align: VerticalAlign }
    Pad { left: u32, top: u32, right: u32, bottom: u32 }
    PaletteMap { space: ColorSpace, palette_revision_id: String }
}

crate::types::str_enum!(
    /// `contain`은 비율을 지키고 남는 곳을 비운다. `stretch`는 크기를 그대로 맞춘다. `original`은
    /// 크기를 바꾸지 않고 넣으며, 들어가지 않을 때만 `contain`처럼 줄인다.
    Fit { Contain = "contain", Stretch = "stretch", Original = "original" }
);
crate::types::str_enum!(ColorSpace { Oklab = "oklab" });

const INPUT: &str = "$input";

impl Recipe {
    /// 프리셋 규격에 맞추는 기본 변환(P01).
    pub fn from_preset(preset_revision_id: &str, p: &StylePreset) -> Self {
        // 도트 단위로 작게 만든 뒤 마지막에 정수배로 키운다.
        let dot = p.pixel_size;
        let (w, h) = (p.canvas.width / dot, p.canvas.height / dot);
        let (x, y) = (p.anchor.x / dot, p.anchor.y / dot);
        // 기준점이 발밑이면 그림의 아래 가운데를 기준점에 맞춘다.
        let half = x.min(w - x);
        let on_ground = p.anchor.kind == AnchorKind::GroundCenter && y > 0 && half > 0;
        let (area, align) = if on_ground {
            ((half * 2, y), VerticalAlign::Bottom)
        } else {
            ((w, h), VerticalAlign::Center)
        };
        let resize = |width, height, fit, align| {
            Op::PixelResize(PixelResize {
                method: p.scale.method,
                width,
                height,
                fit,
                align,
            })
        };
        let mut ops = vec![
            (
                "alpha",
                Op::AlphaClean(AlphaClean {
                    threshold: p.alpha.threshold,
                    mode: p.alpha.mode,
                }),
            ),
            ("trim", Op::CropTrim(CropTrim {})),
            ("scale", resize(area.0, area.1, Fit::Contain, align)),
        ];
        if area != (w, h) {
            let left = if on_ground { x - half } else { 0 };
            let pad = Pad {
                left,
                top: 0,
                right: w - area.0 - left,
                bottom: h - area.1,
            };
            ops.push(("pad", Op::Pad(pad)));
        }
        if let Some(id) = &p.palette_revision_id {
            let map = PaletteMap {
                space: ColorSpace::Oklab,
                palette_revision_id: id.clone(),
            };
            ops.push(("palette", Op::PaletteMap(map)));
        }
        if dot > 1 {
            ops.push((
                "dots",
                resize(
                    p.canvas.width,
                    p.canvas.height,
                    Fit::Stretch,
                    VerticalAlign::Center,
                ),
            ));
        }
        let mut from = INPUT.to_owned();
        let nodes = ops
            .into_iter()
            .map(|(key, op)| {
                let input = std::mem::replace(&mut from, format!("{key}.image"));
                Node {
                    key: key.into(),
                    op,
                    version: 1,
                    inputs: [("image".into(), input)].into(),
                }
            })
            .collect();
        Self {
            schema_version: 1,
            preset_revision_id: Some(preset_revision_id.into()),
            nodes,
            tools: vec![Tool {
                kind: "native".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            }],
        }
    }

    pub fn validate(&self) -> Result<()> {
        let bad = |detail: String| Err(AppError::new(ErrorCode::InvalidInput).with_detail(detail));
        if self.schema_version != 1 {
            return bad(format!(
                "레시피 형식 {}은 읽을 수 없습니다",
                self.schema_version
            ));
        }
        if self.nodes.is_empty() {
            return bad("처리 단계가 없습니다".into());
        }
        let mut from = INPUT.to_owned();
        for (i, node) in self.nodes.iter().enumerate() {
            if node.version != 1 {
                return bad(format!(
                    "{}: 버전 {}을 실행할 수 없습니다",
                    node.key, node.version
                ));
            }
            if node.key.is_empty() || self.nodes[..i].iter().any(|n| n.key == node.key) {
                return bad(format!("단계 이름이 비었거나 겹칩니다: '{}'", node.key));
            }
            if node.inputs.len() != 1 || node.inputs.get("image") != Some(&from) {
                return bad(format!("{}: 입력은 {from}이어야 합니다", node.key));
            }
            from = format!("{}.image", node.key);
        }
        Ok(())
    }

    /// 이 레시피가 쓰는 팔레트 리비전.
    pub fn palettes(&self) -> impl Iterator<Item = &str> {
        self.nodes.iter().filter_map(|n| match &n.op {
            Op::PaletteMap(p) => Some(p.palette_revision_id.as_str()),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Canvas, StylePreset};

    fn example() -> Recipe {
        let doc = include_str!("../../../docs/data-model.md").replace("\r\n", "\n");
        let from = doc.find("### 7.2").unwrap();
        let body = &doc[from + doc[from..].find("```json\n").unwrap() + 8..];
        serde_json::from_str(&body[..body.find("```").unwrap()]).unwrap()
    }

    #[test]
    fn document_example_matches_default_preset() {
        let r = example();
        r.validate().unwrap();
        let spec = StylePreset {
            palette_revision_id: Some("0194…".into()),
            ..Default::default()
        };
        let made = Recipe::from_preset("0194…", &spec);
        assert_eq!(made.nodes, r.nodes);
        assert_eq!(
            serde_json::from_str::<Recipe>(&serde_json::to_string(&r).unwrap()).unwrap(),
            r
        );
    }

    #[test]
    fn large_dots_are_made_small_first() {
        let spec = StylePreset {
            canvas: Canvas {
                width: 128,
                height: 128,
            },
            pixel_size: 4,
            ..Default::default()
        };
        let sizes: Vec<_> = Recipe::from_preset("p", &spec)
            .nodes
            .iter()
            .filter_map(|n| match &n.op {
                Op::PixelResize(r) => Some((r.width, r.height)),
                _ => None,
            })
            .collect();
        assert_eq!(sizes, [(32, 29), (128, 128)]);
    }

    #[test]
    fn only_a_single_chain_is_accepted() {
        let broken: [fn(&mut Recipe); 6] = [
            |r| r.nodes.clear(),
            |r| r.schema_version = 2,
            |r| r.nodes[1].version = 9,
            |r| r.nodes[2].key = "alpha".into(),
            |r| {
                drop(
                    r.nodes[2]
                        .inputs
                        .insert("image".into(), "alpha.image".into()),
                )
            },
            |r| drop(r.nodes[0].inputs.insert("mask".into(), "$input".into())),
        ];
        for (i, change) in broken.iter().enumerate() {
            let mut r = example();
            change(&mut r);
            assert_eq!(
                r.validate().unwrap_err().code,
                ErrorCode::InvalidInput,
                "{i}"
            );
        }
        let unknown =
            r#"{"key":"a","type":"alpha_clean","version":1,"params":{"thresh":1},"inputs":{}}"#;
        assert!(serde_json::from_str::<Node>(unknown).is_err());
    }
}
