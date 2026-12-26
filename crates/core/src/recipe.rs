use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AlphaMode, AnchorKind, AppError, Clip, Direction, ErrorCode, Result, ScaleMethod, StylePreset,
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
    DepthEstimate(DepthEstimate),
    NormalFromDepth(NormalFromDepth),
    ReferenceAlign(ReferenceAlign),
    OggEncode(OggEncode),
    VideoFrame(VideoFrame),
    ModelNormalize(ModelNormalize),
    ModelRender(ModelRender),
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
    /// 모델이 그림 한 장에서 짐작한 깊이. 가까울수록 크고, 실제 거리는 모른다.
    DepthEstimate { model: String, sha256: String }
    /// 짐작한 깊이의 기울기로 구한 면의 방향. `strength`는 대상의 긴 변에 견준 두께로 친 값이다.
    NormalFromDepth { strength: f64 }
    /// 묶음의 다른 그림과 키, 발 위치, 캔버스를 맞춘다. 원본의 점 `(x, y)`는 한 변이 `side`인 그림의
    /// `(left + x·scale, top + y·scale)`로 간다. `scale`이 1보다 크면 키운 것이다. `cut`이면 단색 배경을 지웠다.
    ReferenceAlign { side: u32, scale: f64, left: f64, top: f64, cut: bool }
    /// 소리를 OGG(Vorbis)로 바꾼다. `quality`는 0~10이고 클수록 좋고 크다. `version`은 그때 쓴 FFmpeg다.
    OggEncode { quality: u8, version: String }
    /// 영상에서 1초에 `fps`장으로 셀 때 `frame`번째(0부터) 그림. `version`은 그때 쓴 FFmpeg다.
    VideoFrame { fps: f64, frame: u32, version: String }
    /// 모델을 표준 좌표(m, +Y가 위, +Z가 앞, 바닥이 0)로 맞춘 GLB로 만든다. 파일의 1이 `scale`m이고,
    /// 세운 다음 위에서 보아 시계 반대 방향으로 `turn`도 돌린다. `center`면 바닥의 가운데를 원점으로 옮긴다.
    /// `blender`는 GLB로 바꿀 때 쓴 버전이고, 처음부터 GLB였으면 없다.
    ModelNormalize { scale: f64, up: UpAxis, turn: u16, center: bool, #[serde(default)] blender: Option<String> }
    /// 표준 좌표의 모델을 방향마다 직교 카메라로 그린다. 한 장은 `width`×`height`의 `supersample`배이고,
    /// 1m가 `pixels_per_meter`픽셀이며, 모델의 원점이 `anchor`에 온다(셋 다 배율을 곱하기 전의 값).
    /// 조명은 카메라를 따라 돌므로 어느 방향에서나 같은 쪽에서 비친다. `blender`는 그때 쓴 버전이다.
    ModelRender {
        directions: Vec<Direction>, elevation_deg: f64, pixels_per_meter: f64, width: u32, height: u32,
        anchor: [f64; 2], supersample: u32, light: String, engine: String, blender: Option<String>,
        /// 그린 동작. 없으면 멈춘 기본 자세다.
        #[serde(default)] clip: Option<RenderClip>,
        #[serde(default)] look: RenderLook,
        /// 깊이 그림에서 0(가장 먼 곳)과 1(가장 가까운 곳)이 원점보다 카메라에 얼마나 가까운지(m).
        #[serde(default)] depth_m: Option<[f64; 2]>,
    }
    /// 파일의 `index`번째 동작을 같은 간격의 `frames`장으로 나눈 것. `seconds`는 동작의 길이다.
    /// `looped`면 끝이 처음과 이어지는 동작이라 끝 자세를 빼고, 옮겨 가는 만큼을 되돌려 제자리에서 그린다.
    /// `moved_m`은 되돌린 거리(m)로, 모델의 왼쪽(+X)과 앞쪽(+Z)이다.
    RenderClip {
        index: u32, name: String, frames: u32, seconds: f64, looped: bool, moved_m: Option<[f64; 2]>,
    }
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
crate::types::str_enum!(
    /// 모델을 무엇으로 그릴지. `color`는 게임에 쓰는 그림이고 나머지는 참고 그림이다. `clay`는 회색 점토다.
    /// `depth`는 가까울수록 밝고, `normal`은 카메라에서 본 면의 방향(오른쪽 +X, 위 +Y, 앞 +Z)을 색으로 적는다.
    #[derive(Default)]
    RenderLook { #[default] Color = "color", Clay = "clay", Depth = "depth", Normal = "normal" }
);

crate::types::str_enum!(ColorSpace { Oklab = "oklab" });

impl RenderClip {
    /// 규격의 빠르기에 가장 가까운 장수로 나눈다.
    pub fn new(index: u32, clip: &Clip, looped: bool, fps: u32) -> Self {
        let seconds = f64::from(clip.duration_ms) / 1000.0;
        let steps = (seconds * f64::from(fps)).round() as u32;
        Self {
            index,
            name: clip.name.clone(),
            frames: if looped { steps.max(1) } else { steps + 1 },
            seconds,
            looped,
            moved_m: None,
        }
    }
}

impl ModelRender {
    /// 그릴 때의 초. 멈춘 자세는 0초 한 장이다.
    pub fn times_s(&self) -> Vec<f64> {
        let Some(c) = &self.clip else {
            return vec![0.0];
        };
        let steps = if c.looped { c.frames } else { c.frames - 1 }.max(1);
        (0..c.frames)
            .map(|i| c.seconds * f64::from(i) / f64::from(steps))
            .collect()
    }
}

const INPUT: &str = "$input";

/// 참고 그림 한 장의 긴 변(픽셀).
const REFERENCE_SIDE: u32 = 1024;

/// 캐릭터 모델에서 잰 면의 방향과 견주어 가장 가까웠던 값.
const NORMAL_STRENGTH: f64 = 0.15;

fn clean(p: &StylePreset) -> Op {
    Op::AlphaClean(AlphaClean {
        threshold: p.alpha.threshold,
        mode: p.alpha.mode,
    })
}

/// 규격에 팔레트가 있으면 색을 맞춘다.
fn palette(p: &StylePreset) -> Option<(&'static str, Op)> {
    let map = PaletteMap {
        space: ColorSpace::Oklab,
        palette_revision_id: p.palette_revision_id.clone()?,
        dither: 0,
    };
    Some(("palette", Op::PaletteMap(map)))
}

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

    /// 그림에서 짐작한 깊이나 면의 방향. 다른 `look`은 짐작할 수 없다.
    pub fn estimate(look: RenderLook, model: &str, sha256: &str) -> Result<Self> {
        let depth = Op::DepthEstimate(DepthEstimate {
            model: model.into(),
            sha256: sha256.into(),
        });
        let normal = Op::NormalFromDepth(NormalFromDepth {
            strength: NORMAL_STRENGTH,
        });
        let ops = match look {
            RenderLook::Depth => vec![("depth", depth)],
            RenderLook::Normal => vec![("depth", depth), ("normal", normal)],
            RenderLook::Color | RenderLook::Clay => {
                return Err(AppError::new(ErrorCode::InvalidInput)
                    .with_detail("그림에서는 깊이와 표면 방향만 뽑을 수 있습니다"));
            }
        };
        Ok(Self::chain(None, ops))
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
            ("alpha", clean(p)),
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
        ops.extend(palette(p));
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
        Self::chain(Some(preset_revision_id), ops)
    }

    /// 규격과 같은 각도와 자리에서 크게 그린 참고 그림. 도트로 줄이지 않는다.
    pub fn from_model_as(look: RenderLook, preset_revision_id: &str, p: &StylePreset) -> Self {
        let mut render = Self::model_render(p, None);
        render.look = look;
        render.supersample = (REFERENCE_SIDE / render.width.max(render.height)).max(1);
        Self::chain(
            Some(preset_revision_id),
            vec![("render", Op::ModelRender(render))],
        )
    }

    fn model_render(p: &StylePreset, clip: Option<RenderClip>) -> ModelRender {
        let dot = p.pixel_size;
        let (width, height) = (p.canvas.width / dot, p.canvas.height / dot);
        let per_dot = |v: f64| v / f64::from(dot);
        ModelRender {
            directions: p.directions.clone(),
            elevation_deg: p.camera.elevation_deg,
            pixels_per_meter: per_dot(p.camera.pixels_per_meter),
            width,
            height,
            anchor: [p.anchor.x, p.anchor.y].map(|v| per_dot(v.into())),
            supersample: 4,
            light: "top_left_soft".into(),
            engine: "eevee".into(),
            blender: None,
            clip,
            look: RenderLook::Color,
            depth_m: None,
        }
    }

    /// 모델을 규격의 방향마다 그려 도트로 줄이는 변환. 도트보다 네 배 크게 그린 다음 줄인다.
    pub fn from_model(preset_revision_id: &str, p: &StylePreset, clip: Option<RenderClip>) -> Self {
        let render = Self::model_render(p, clip);
        let (width, height, dot) = (render.width, render.height, p.pixel_size);
        let resize = |width, height, method| {
            Op::PixelResize(PixelResize {
                method,
                width,
                height,
                fit: Fit::Stretch,
                align: VerticalAlign::Center,
            })
        };
        let mut ops = vec![
            ("render", Op::ModelRender(render)),
            ("alpha", clean(p)),
            ("scale", resize(width, height, p.scale.method)),
        ];
        ops.extend(palette(p));
        if dot > 1 {
            let big = resize(p.canvas.width, p.canvas.height, p.scale.method);
            ops.push(("dots", big));
        }
        Self::chain(Some(preset_revision_id), ops)
    }

    /// 앞의 결과를 다음 처리에 차례로 넘긴다.
    fn chain(preset_revision_id: Option<&str>, ops: Vec<(&str, Op)>) -> Self {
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
            preset_revision_id: preset_revision_id.map(Into::into),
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

    /// 규격의 칸에 맞추지 않고 그림 전체를 도트로 바꾸는 레시피면 도트 하나의 크기. 칸에 맞출 때는
    /// 항상 둘레를 잘라 내므로 그 단계가 없는 것으로 안다.
    pub fn whole_dot(&self) -> Option<u32> {
        let (mut dots, mut width) = (None, 0);
        for n in &self.nodes {
            match &n.op {
                Op::CropTrim(_) | Op::ModelRender(_) => return None,
                Op::PixelResize(p) => {
                    dots = Some(width);
                    width = p.width;
                }
                Op::Pad(p) => width += p.left + p.right,
                _ => {}
            }
        }
        dots.map(|small: u32| width.checked_div(small).unwrap_or(1).max(1))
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
    fn a_whole_picture_knows_how_big_its_dots_are() {
        let resize = |width, height| {
            Op::PixelResize(PixelResize {
                method: ScaleMethod::Nearest,
                width,
                height,
                fit: Fit::Stretch,
                align: VerticalAlign::Center,
            })
        };
        let room = Pad {
            left: 1,
            top: 1,
            right: 1,
            bottom: 1,
        };
        let whole = |ops| Recipe::chain(Some("p"), ops).whole_dot();
        assert_eq!(whole(vec![("scale", resize(384, 256))]), Some(1));
        assert_eq!(
            whole(vec![
                ("scale", resize(94, 62)),
                ("room", Op::Pad(room)),
                ("dots", resize(384, 256)),
            ]),
            Some(4)
        );
        let fitted = Recipe::from_preset("p", &StylePreset::default());
        assert_eq!(fitted.whole_dot(), None, "규격의 칸에 맞춘 그림");
        assert_eq!(whole(vec![("alpha", clean(&StylePreset::default()))]), None);
    }

    #[test]
    fn a_model_is_drawn_in_dots_and_enlarged_last() {
        let mut spec = StylePreset {
            pixel_size: 2,
            palette_revision_id: Some("색".into()),
            ..Default::default()
        };
        let made = Recipe::from_model("p", &spec, None);
        made.validate().unwrap();
        let keys: Vec<_> = made.nodes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, ["render", "alpha", "scale", "palette", "dots"]);
        let Op::ModelRender(r) = &made.nodes[0].op else {
            panic!("먼저 그려야 한다");
        };
        assert_eq!((r.width, r.height, r.anchor), (64, 64, [32.0, 58.0]));
        assert_eq!((r.pixels_per_meter, r.elevation_deg), (32.0, 35.264));
        assert_eq!(r.directions, spec.directions);

        spec.pixel_size = 1;
        spec.palette_revision_id = None;
        assert_eq!(Recipe::from_model("p", &spec, None).nodes.len(), 3);
        assert_eq!(r.times_s(), [0.0]);
    }

    #[test]
    fn a_motion_is_split_evenly_at_the_speed_of_the_preset() {
        let times = |duration_ms, looped, fps| {
            let clip = Clip {
                name: "walk".into(),
                duration_ms,
            };
            let clip = RenderClip::new(0, &clip, looped, fps);
            let made = Recipe::from_model("p", &StylePreset::default(), Some(clip));
            let Op::ModelRender(r) = &made.nodes[0].op else {
                panic!("먼저 그려야 한다");
            };
            r.times_s()
        };
        // 되풀이하면 끝 자세가 처음과 같으므로 뺀다.
        assert_eq!(times(1000, true, 4), [0.0, 0.25, 0.5, 0.75]);
        assert_eq!(times(1000, false, 4), [0.0, 0.25, 0.5, 0.75, 1.0]);
        // 나누어떨어지지 않아도 마지막 간격만 짧아지지 않는다.
        let uneven = times(1200, true, 12);
        assert_eq!(uneven.len(), 14);
        assert!((uneven[13] - 1.2 * 13.0 / 14.0).abs() < 1e-9);
        // 한 순간뿐인 동작은 한 장이다.
        assert_eq!(
            (times(0, true, 12), times(0, false, 12)),
            (vec![0.0], vec![0.0])
        );
        assert_eq!(times(10, true, 12), [0.0]);

        // 예전에 그린 시트의 기록에는 동작이 없다.
        let mut old =
            serde_json::to_value(Recipe::from_model("p", &StylePreset::default(), None)).unwrap();
        let params = old["nodes"][0]["params"].as_object_mut().unwrap();
        params.remove("clip").unwrap();
        serde_json::from_value::<Recipe>(old).unwrap();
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
