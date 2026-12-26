use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AlphaMode, AnchorKind, AppError, Direction, ErrorCode, Result, ScaleMethod, StylePreset,
    VerticalAlign,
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

impl Tool {
    fn native() -> Self {
        Self {
            kind: "native".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }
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
    /// 색을 맞추기 전에 프레임 사이의 작은 색 변화를 없앤다.
    Stabilize(Stabilize),
    PaletteMap(PaletteMap),
    Despeckle(Despeckle),
    Outline(Outline),
    /// 여러 그림을 받으므로 다른 처리와 이을 수 없다.
    SheetPack(SheetPack),
    /// 그림은 그대로 두고 프레임의 자리만 정한다.
    SheetSplit(SheetSplit),
    SheetUnfold(SheetUnfold),
    SheetAseprite(SheetAseprite),
    SvgRaster(SvgRaster),
    BackgroundRemove(BackgroundRemove),
    OggEncode(OggEncode),
    ModelNormalize(ModelNormalize),
}

macro_rules! params {
    ($($(#[$doc:meta])* $name:ident { $($(#[$attr:meta])* $field:ident: $ty:ty),* $(,)? })+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(deny_unknown_fields)]
        #[ts(export)]
        pub struct $name { $($(#[$attr])* pub $field: $ty,)* }
    )+};
}

params! {
    AlphaClean { threshold: u8, mode: AlphaMode }
    /// 가짜 도트를 칸마다 픽셀 하나로 줄인다. `cell`이 없으면 칸 크기를 찾아 쓴다.
    PixelSnap { cell: Option<f64> }
    CropTrim {}
    PixelResize { method: ScaleMethod, width: u32, height: u32, fit: Fit, align: VerticalAlign }
    Pad { left: u32, top: u32, right: u32, bottom: u32 }
    /// `dither`는 섞는 세기(0~100)이고, 0이면 가장 가까운 색만 쓴다.
    PaletteMap { space: ColorSpace, palette_revision_id: String, #[serde(default)] dither: u8 }
    /// 앞 프레임과의 색 차이가 `tolerance`(OKLab 거리의 100배) 이하면 앞 프레임의 색을 이어 쓴다.
    Stabilize { tolerance: u8 }
    /// 이웃에 같은 색이 없는 픽셀을 없앤다.
    Despeckle {}
    /// 바깥에 한 픽셀 두께의 선을 두른다. `color`가 없으면 그림에서 가장 어두운 색을 쓴다.
    Outline { color: Option<[u8; 3]> }
    /// 프레임을 시트 한 장에 놓는다. `columns`가 있으면 같은 크기의 칸에 순서대로, 없으면 투명한
    /// 가장자리를 자르고 빈틈없이 놓는다. `extrude`는 옆 프레임이 비치지 않도록 가장자리 색을 늘리는
    /// 폭이다. `duration_ms`는 시간이 없는 그림 한 장을 보여 줄 시간이다.
    SheetPack { columns: Option<u32>, margin: u32, spacing: u32, extrude: u32, max_side: u32,
        duration_ms: u32 }
    /// 시트를 같은 크기의 칸으로 나눈다. `rows`가 있으면 줄마다 동작과 방향의 이름을 붙인다.
    SheetSplit {
        width: u32, height: u32, margin: u32, spacing: u32, duration_ms: u32, rows: Vec<SheetRow>,
    }
    /// 움직이는 그림의 모든 프레임을 시트로 펼친다. 시간은 파일에 적힌 대로 쓴다.
    SheetUnfold {}
    /// Aseprite로 ASE 파일의 모든 프레임을 시트로 펼친다. `version`은 그때 쓴 Aseprite다.
    SheetAseprite { version: String }
    /// SVG를 긴 변이 `side`픽셀인 그림으로 그린다.
    SvgRaster { side: u32 }
    /// 모델로 배경을 투명하게 한다. 어떤 모델이었는지 파일의 해시로 남긴다.
    BackgroundRemove { model: String, sha256: String }
    /// 소리를 OGG(Vorbis)로 바꾼다. `quality`는 0~10이고 클수록 좋고 크다. `version`은 그때 쓴 FFmpeg다.
    OggEncode { quality: u8, version: String }
    /// 모델을 표준 좌표(m, +Y가 위, +Z가 앞, 바닥이 0)로 맞춘 GLB로 만든다. 파일의 1이 `scale`m이고,
    /// 세운 다음 위에서 보아 시계 반대 방향으로 `turn`도 돌린다. `center`면 바닥의 가운데를 원점으로 옮긴다.
    /// `blender`는 GLB로 바꿀 때 쓴 버전이고, 처음부터 GLB였으면 없다.
    ModelNormalize { scale: f64, up: UpAxis, turn: u16, center: bool, #[serde(default)] blender: Option<String> }
    /// 시트의 한 줄. `frames`는 앞에서부터 쓰는 칸의 수이고, 없으면 줄 전체를 쓴다.
    SheetRow { action: String, direction: Option<Direction>, frames: Option<u32> }
}

crate::types::str_enum!(
    /// `contain`은 비율을 지키고 남는 곳을 비운다. `stretch`는 크기를 그대로 맞춘다. `original`은
    /// 크기를 바꾸지 않고 넣으며, 들어가지 않을 때만 `contain`처럼 줄인다.
    Fit { Contain = "contain", Stretch = "stretch", Original = "original" }
);
crate::types::str_enum!(
    /// 파일에서 위를 향한 축. `z`는 앞이 -Y인 Blender의 방향이다.
    UpAxis { Y = "y", Z = "z" }
);
crate::types::str_enum!(ColorSpace { Oklab = "oklab" });

const INPUT: &str = "$input";

impl Recipe {
    /// 처리 하나로 된 레시피.
    pub fn single(key: &str, op: Op, preset_revision_id: Option<String>) -> Self {
        Self {
            schema_version: 1,
            preset_revision_id,
            nodes: vec![Node {
                key: key.into(),
                op,
                version: 1,
                inputs: [("image".into(), INPUT.into())].into(),
            }],
            tools: vec![Tool::native()],
        }
    }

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
                dither: 0,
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
            tools: vec![Tool::native()],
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

    #[test]
    fn finishing_steps_are_off_unless_chosen() {
        let preset = StylePreset {
            palette_revision_id: Some("p".into()),
            ..Default::default()
        };
        let made = Recipe::from_preset("x", &preset);
        assert!(made.nodes.iter().all(|n| match &n.op {
            Op::PaletteMap(p) => p.dither == 0,
            Op::Despeckle(_) | Op::Outline(_) | Op::Stabilize(_) => false,
            _ => true,
        }));
        // 디더링이 생기기 전에 저장한 레시피도 읽는다.
        let old = r#"{"type":"palette_map","params":{"space":"oklab","palette_revision_id":"p"}}"#;
        let op: Op = serde_json::from_str(old).unwrap();
        assert!(matches!(op, Op::PaletteMap(PaletteMap { dither: 0, .. })));
    }
}
