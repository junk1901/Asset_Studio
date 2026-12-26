//! 여러 프레임을 시트 한 장으로 묶고 다시 나눈다.

use image::{ImageBuffer, ImageFormat, ImageReader, Rgba, RgbaImage, imageops};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{MapAccess, SeqAccess, Visitor},
};
use studio_core::{
    AppError, ErrorCode, Rect, Result, SheetFrame, SheetMeta, SheetPack, SheetSplit, SheetTag,
};

use crate::{
    decode::{Limits, budget},
    pixel::{check_size, crop, trim},
};

fn invalid(detail: impl ToString) -> AppError {
    AppError::new(ErrorCode::InvalidInput).with_detail(detail)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub name: String,
    pub image: RgbaImage,
    pub duration_ms: u32,
}

/// 프레임을 시트 한 장에 겹치지 않게 놓는다. 들어가지 않으면 줄이지 않고 실패를 알린다.
pub fn pack(
    frames: &[Frame],
    tags: &[SheetTag],
    options: &SheetPack,
) -> Result<(RgbaImage, SheetMeta)> {
    let edge = u64::from(options.margin) + u64::from(options.extrude);
    let space = u64::from(options.max_side).saturating_sub(edge * 2) as u32;
    let full = |detail: String| AppError::new(ErrorCode::LimitExceeded).with_detail(detail);
    let mut parts = Vec::with_capacity(frames.len());
    for frame in frames {
        let (w, h) = frame.image.dimensions();
        check_size(w, h)?;
        let whole = Rect { x: 0, y: 0, w, h };
        let source = if options.columns.is_some() {
            whole
        } else {
            // 완전히 빈 프레임도 순서와 시간을 지켜야 하므로 한 픽셀을 남긴다.
            trim(&frame.image).map_or(
                Rect {
                    w: 1,
                    h: 1,
                    ..whole
                },
                |t| t.1,
            )
        };
        if source.w > space || source.h > space {
            return Err(full(format!(
                "{}: {}×{}는 한 변이 {}픽셀인 시트에 들어가지 않습니다",
                frame.name, source.w, source.h, options.max_side
            )));
        }
        parts.push(source);
    }
    // 간격과 늘린 가장자리를 프레임 크기에 더해 놓으면 서로 닿지 않는다.
    let gap = options
        .spacing
        .saturating_add(options.extrude.saturating_mul(2))
        .min(space);
    let spots = match options.columns {
        Some(columns) => grid(&parts, columns, gap, space)?,
        None => shelves(&parts, gap, space),
    };
    let spots = spots.ok_or_else(|| {
        full(format!(
            "프레임 {}개가 한 변이 {}픽셀인 시트 한 장에 들어가지 않습니다. 나눠서 묶거나 최대 크기를 늘려 주세요",
            frames.len(),
            options.max_side
        ))
    })?;
    draw(frames, tags, &parts, &spots, options)
}

type Spot = (u32, u32);

/// 자리가 모자라면 `None`이다.
fn grid(parts: &[Rect], columns: u32, gap: u32, space: u32) -> Result<Option<Vec<Spot>>> {
    let cell = |side: fn(&Rect) -> u32| parts.iter().map(side).max().unwrap_or(1);
    let (w, h) = (cell(|r| r.w), cell(|r| r.h));
    let fits = |side: u32| ((u64::from(space) + u64::from(gap)) / u64::from(side + gap)) as u32;
    if columns == 0 || columns > fits(w) {
        return Err(invalid(format!(
            "열은 1~{}개까지 놓을 수 있습니다",
            fits(w)
        )));
    }
    let count = parts.len() as u32;
    let place = |i| (i % columns * (w + gap), i / columns * (h + gap));
    Ok((count.div_ceil(columns) <= fits(h)).then(|| (0..count).map(place).collect()))
}

/// 키가 큰 것부터 선반에 나란히 놓는다. 폭을 바꿔 가며 가장 작은 시트를 고른다.
fn shelves(parts: &[Rect], gap: u32, space: u32) -> Option<Vec<Spot>> {
    let mut order: Vec<_> = parts.iter().enumerate().collect();
    order.sort_by_key(|(i, r)| (std::cmp::Reverse((r.h, r.w)), *i));
    let area: u64 = parts
        .iter()
        .map(|r| u64::from(r.w + gap) * u64::from(r.h + gap))
        .sum();
    let widest = parts.iter().map(|r| r.w).max().unwrap_or(1);
    let side = (area as f64).sqrt();
    let widths = (4..=12).map(|i| ((side * f64::from(i) / 8.0) as u32).clamp(widest, space));
    widths
        .chain([space])
        .filter_map(|width| {
            let mut spots = vec![(0, 0); parts.len()];
            let (mut x, mut y, mut shelf) = (0, 0, 0);
            for (i, r) in &order {
                if x > 0 && x + r.w > width {
                    (x, y, shelf) = (0, y + shelf + gap, 0);
                }
                if y + r.h > space {
                    return None;
                }
                spots[*i] = (x, y);
                x += r.w + gap;
                shelf = shelf.max(r.h);
            }
            let (w, h) = extent(parts, &spots);
            // 긴 띠보다 정사각형에 가까운 쪽이 텍스처로 쓰기 좋다.
            let cost = u64::from(w) * u64::from(h) + u64::from(w.abs_diff(h));
            Some((cost, spots))
        })
        .min_by_key(|(cost, _)| *cost)
        .map(|(_, spots)| spots)
}

fn extent(parts: &[Rect], spots: &[Spot]) -> (u32, u32) {
    let ends = parts
        .iter()
        .zip(spots)
        .map(|(r, (x, y))| (x + r.w, y + r.h));
    ends.fold((0, 0), |(w, h), (x, y)| (w.max(x), h.max(y)))
}

fn draw(
    frames: &[Frame],
    tags: &[SheetTag],
    parts: &[Rect],
    spots: &[Spot],
    options: &SheetPack,
) -> Result<(RgbaImage, SheetMeta)> {
    let (w, h) = extent(parts, spots);
    let e = options.extrude;
    let edge = options.margin + e;
    check_size(w + edge * 2, h + edge * 2)?;
    let mut image = RgbaImage::new(w + edge * 2, h + edge * 2);
    let mut placed = Vec::with_capacity(frames.len());
    for ((frame, source), (x, y)) in frames.iter().zip(parts).zip(spots) {
        let rect = Rect {
            x: x + edge,
            y: y + edge,
            ..*source
        };
        let inside = |d: u32, len: u32| d.saturating_sub(e).min(len - 1);
        for dy in 0..rect.h + e * 2 {
            for dx in 0..rect.w + e * 2 {
                let from = (source.x + inside(dx, rect.w), source.y + inside(dy, rect.h));
                let pixel = *frame.image.get_pixel(from.0, from.1);
                image.put_pixel(rect.x + dx - e, rect.y + dy - e, pixel);
            }
        }
        placed.push(SheetFrame {
            name: frame.name.clone(),
            rect,
            source: *source,
            width: frame.image.width(),
            height: frame.image.height(),
            duration_ms: frame.duration_ms,
        });
    }
    let meta = SheetMeta {
        schema_version: 1,
        frames: placed,
        tags: tags.to_vec(),
    };
    meta.validate(image.width(), image.height())?;
    Ok((image, meta))
}

/// 프레임의 원본 PNG를 16비트 그대로 `meta`의 자리에 놓아 PNG로 만든다. 자르지 않은 시트에만 쓴다.
pub fn exact(pictures: &[&[u8]], meta: &SheetMeta) -> Result<Vec<u8>> {
    let edge = |f: fn(&Rect) -> u32| meta.frames.iter().map(|s| f(&s.rect)).max().unwrap_or(0);
    let (w, h) = (edge(|r| r.x + r.w), edge(|r| r.y + r.h));
    check_size(w, h)?;
    let mut sheet = Exact::new(w, h);
    for (png, frame) in pictures.iter().zip(&meta.frames) {
        let one = values(png)?;
        if one.dimensions() != (frame.rect.w, frame.rect.h) {
            return Err(invalid("프레임의 크기가 다릅니다"));
        }
        imageops::replace(&mut sheet, &one, frame.rect.x.into(), frame.rect.y.into());
    }
    encode_exact(&sheet)
}

/// 한 색이 16비트인 그림.
pub type Exact = ImageBuffer<Rgba<u16>, Vec<u16>>;

/// 16비트 그대로 PNG로 만든다.
pub fn encode_exact(image: &Exact) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(vec![]);
    image.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// 16비트로 읽는다.
pub fn values(png: &[u8]) -> Result<Exact> {
    let mut reader = ImageReader::with_format(std::io::Cursor::new(png), ImageFormat::Png);
    reader.limits(budget(&Limits::default()));
    Ok(reader.decode()?.into_rgba16())
}

/// 시트에서 원래 프레임을 되살린다. 잘라 낸 여백도 복원한다.
pub fn unpack(sheet: &RgbaImage, meta: &SheetMeta) -> Result<Vec<Frame>> {
    meta.validate(sheet.width(), sheet.height())?;
    let restore = |f: &SheetFrame| {
        check_size(f.width, f.height)?;
        let part = crop(sheet, f.rect)?;
        let mut image = RgbaImage::from_pixel(f.width, f.height, Rgba([0; 4]));
        imageops::replace(&mut image, &part, f.source.x.into(), f.source.y.into());
        Ok(Frame {
            name: f.name.clone(),
            image,
            duration_ms: f.duration_ms,
        })
    };
    meta.frames.iter().map(restore).collect()
}

/// 격자형 시트의 프레임 자리를 정한다. 칸이 남거나 모자라면 잘못 자른 것이므로 거부한다.
pub fn split((w, h): (u32, u32), s: &SheetSplit) -> Result<SheetMeta> {
    let count = |side: u32, cell: u32| {
        let inner = side
            .checked_sub(s.margin.checked_mul(2)?)?
            .checked_add(s.spacing)?;
        let step = cell.checked_add(s.spacing)?;
        (cell > 0 && inner >= step && inner.is_multiple_of(step)).then(|| inner / step)
    };
    let (Some(columns), Some(lines)) = (count(w, s.width), count(h, s.height)) else {
        return Err(invalid(format!(
            "{w}×{h} 시트는 {}×{} 칸으로 나누어떨어지지 않습니다",
            s.width, s.height
        )));
    };
    if !s.rows.is_empty() && s.rows.len() != lines as usize {
        return Err(invalid(format!(
            "시트는 {lines}줄인데 이름은 {}개입니다",
            s.rows.len()
        )));
    }
    let (mut frames, mut tags) = (vec![], vec![]);
    for line in 0..lines {
        let row = s.rows.get(line as usize);
        let used = row.and_then(|r| r.frames).unwrap_or(columns);
        if used == 0 || used > columns {
            return Err(invalid(format!("한 줄에는 1~{columns}프레임이 있습니다")));
        }
        let name = row.map(|r| match r.direction {
            Some(d) => format!("{}_{}", r.action, d.as_str()),
            None => r.action.clone(),
        });
        let from = frames.len() as u32;
        for column in 0..used {
            frames.push(SheetFrame {
                name: match &name {
                    Some(name) => format!("{name}_{column:02}"),
                    None => format!("{:03}", frames.len()),
                },
                rect: Rect {
                    x: s.margin + column * (s.width + s.spacing),
                    y: s.margin + line * (s.height + s.spacing),
                    w: s.width,
                    h: s.height,
                },
                source: Rect {
                    x: 0,
                    y: 0,
                    w: s.width,
                    h: s.height,
                },
                width: s.width,
                height: s.height,
                duration_ms: s.duration_ms,
            });
        }
        if let Some(name) = name {
            tags.push(SheetTag {
                name,
                from,
                to: from + used - 1,
            });
        }
    }
    Ok(SheetMeta {
        schema_version: 1,
        frames,
        tags,
    })
}

/// Aseprite가 `--format json-array`로 내보내는 시트 정보. 읽을 때는 모르는 항목을 무시한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AseSheet {
    #[serde(deserialize_with = "list_or_map")]
    pub frames: Vec<AseFrame>,
    pub meta: AseMeta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AseFrame {
    #[serde(default)]
    pub filename: String,
    pub frame: Rect,
    #[serde(default)]
    pub rotated: bool,
    #[serde(default)]
    pub trimmed: bool,
    pub sprite_source_size: Rect,
    pub source_size: AseSize,
    /// TexturePacker가 만든 파일에는 시간이 없다.
    #[serde(default = "tenth")]
    pub duration: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AseSize {
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AseMeta {
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub format: String,
    pub size: AseSize,
    #[serde(default)]
    pub scale: String,
    #[serde(default)]
    pub frame_tags: Vec<AseTag>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AseTag {
    pub name: String,
    pub from: u32,
    pub to: u32,
    #[serde(default = "forward")]
    pub direction: String,
}

fn forward() -> String {
    "forward".into()
}

fn tenth() -> u32 {
    100
}

/// 프레임은 목록이거나, 이름을 키로 쓰는 표다(`json-hash`, Aseprite의 기본값). 적힌 순서를 지킨다.
fn list_or_map<'de, D: Deserializer<'de>>(from: D) -> std::result::Result<Vec<AseFrame>, D::Error> {
    struct Frames;
    impl<'de> Visitor<'de> for Frames {
        type Value = Vec<AseFrame>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("프레임 목록")
        }

        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut list: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut out = vec![];
            while let Some(frame) = list.next_element()? {
                out.push(frame);
            }
            Ok(out)
        }

        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut out = vec![];
            while let Some((filename, frame)) = map.next_entry::<String, AseFrame>()? {
                out.push(AseFrame { filename, ..frame });
            }
            Ok(out)
        }
    }
    from.deserialize_any(Frames)
}

/// 시트 옆에 있는 JSON에서 프레임 정보를 읽는다. 시트 정보가 아닌 JSON이면 `None`이다.
pub fn read_sheet(json: &[u8], (w, h): (u32, u32)) -> Option<Result<SheetMeta>> {
    let value: serde_json::Value = serde_json::from_slice(json).ok()?;
    value.get("frames").and(value.get("meta"))?;
    let read = || {
        let meta = serde_json::from_slice::<AseSheet>(json)
            .map_err(|e| invalid(e.to_string()))?
            .into_meta()?;
        meta.validate(w, h)?;
        Ok(meta)
    };
    Some(read())
}

impl AseSheet {
    pub fn new(meta: &SheetMeta, image: &str, (w, h): (u32, u32)) -> Self {
        let frames = meta.frames.iter().map(|f| AseFrame {
            filename: f.name.clone(),
            frame: f.rect,
            rotated: false,
            trimmed: (f.source.w, f.source.h) != (f.width, f.height),
            sprite_source_size: f.source,
            source_size: AseSize {
                w: f.width,
                h: f.height,
            },
            duration: f.duration_ms,
        });
        let tags = meta.tags.iter().map(|t| AseTag {
            name: t.name.clone(),
            from: t.from,
            to: t.to,
            direction: forward(),
        });
        Self {
            frames: frames.collect(),
            meta: AseMeta {
                app: "ATLAS STUDIO".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                image: image.into(),
                format: "RGBA8888".into(),
                size: AseSize { w, h },
                scale: "1".into(),
                frame_tags: tags.collect(),
            },
        }
    }

    pub fn into_meta(self) -> Result<SheetMeta> {
        if let Some(f) = self.frames.iter().find(|f| f.rotated) {
            return Err(invalid(format!(
                "{}: 돌려 놓은 프레임은 읽을 수 없습니다",
                f.filename
            )));
        }
        let frame = |f: AseFrame| SheetFrame {
            name: f.filename,
            rect: f.frame,
            source: f.sprite_source_size,
            width: f.source_size.w,
            height: f.source_size.h,
            duration_ms: f.duration,
        };
        let tag = |t: AseTag| SheetTag {
            name: t.name,
            from: t.from,
            to: t.to,
        };
        let meta = SheetMeta {
            schema_version: 1,
            frames: self.frames.into_iter().map(frame).collect(),
            tags: self.meta.frame_tags.into_iter().map(tag).collect(),
        };
        meta.validate(self.meta.size.w, self.meta.size.h)?;
        Ok(meta)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rayon::prelude::*;
    use studio_core::{Direction, SheetRow};

    /// 시드로 정해지는 난수(xorshift).
    pub(crate) struct Dice(pub u32);

    impl Dice {
        pub(crate) fn roll(&mut self, below: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 % below
        }
    }

    fn frames(dice: &mut Dice, count: u32, same_size: bool) -> Vec<Frame> {
        let size = |dice: &mut Dice| (1 + dice.roll(24), 1 + dice.roll(24));
        let shared = size(dice);
        (0..count)
            .map(|i| {
                let (w, h) = if same_size { shared } else { size(dice) };
                // 가끔은 완전히 빈 프레임이다.
                let empty = dice.roll(8) == 0;
                let image = RgbaImage::from_fn(w, h, |_, _| {
                    if empty || dice.roll(3) == 0 {
                        Rgba([0; 4])
                    } else {
                        Rgba([dice.roll(256) as u8, dice.roll(256) as u8, 7, 255])
                    }
                });
                Frame {
                    name: format!("{i:03}"),
                    image,
                    duration_ms: 1 + dice.roll(200),
                }
            })
            .collect()
    }

    fn touches(a: &Rect, b: &Rect, gap: u32) -> bool {
        a.x < b.x + b.w + gap
            && b.x < a.x + a.w + gap
            && a.y < b.y + b.h + gap
            && b.y < a.y + a.h + gap
    }

    const TIGHT: SheetPack = SheetPack {
        columns: None,
        margin: 0,
        spacing: 0,
        extrude: 0,
        max_side: 4096,
        duration_ms: 0,
    };

    #[test]
    fn tc_m12_01_thousand_random_sets_never_overlap_and_restore() {
        let refused: u32 = (1..=1000u32)
            .into_par_iter()
            .map(|seed| {
                let mut dice = Dice(seed.wrapping_mul(2_654_435_761));
                let count = 1 + dice.roll(30);
                let input = frames(&mut dice, count, false);
                let options = SheetPack {
                    columns: (dice.roll(2) == 0).then(|| 1 + dice.roll(4)),
                    margin: dice.roll(4),
                    spacing: dice.roll(4),
                    extrude: dice.roll(3),
                    max_side: 150 + dice.roll(400),
                    duration_ms: 0,
                };
                let (sheet, meta) = match pack(&input, &[], &options) {
                    Ok(made) => made,
                    // 자리가 모자라면 줄이거나 겹치지 않고 알린다.
                    Err(e) => {
                        assert_eq!(e.code, ErrorCode::LimitExceeded, "{seed}");
                        return 1;
                    }
                };
                let (w, h) = sheet.dimensions();
                assert!(w <= options.max_side && h <= options.max_side, "{seed}");
                let edge = options.margin + options.extrude;
                let gap = options.spacing + options.extrude * 2;
                for (i, f) in meta.frames.iter().enumerate() {
                    assert!(
                        f.rect.x >= edge && f.rect.x + f.rect.w + edge <= w,
                        "{seed}"
                    );
                    assert!(
                        f.rect.y >= edge && f.rect.y + f.rect.h + edge <= h,
                        "{seed}"
                    );
                    let others = &meta.frames[i + 1..];
                    assert!(
                        others.iter().all(|o| !touches(&f.rect, &o.rect, gap)),
                        "{seed}"
                    );
                }
                assert!(
                    unpack(&sheet, &meta).unwrap() == input,
                    "{seed}: 되살린 프레임이 다르다"
                );
                0
            })
            .sum();
        assert!(refused < 200, "{refused}세트나 확인하지 못했다");
    }

    #[test]
    fn packed_sheet_wastes_little_space() {
        let input = frames(&mut Dice(5), 200, false);
        let (sheet, meta) = pack(&input, &[], &TIGHT).unwrap();
        let used: u32 = meta.frames.iter().map(|f| f.rect.w * f.rect.h).sum();
        let (w, h) = sheet.dimensions();
        assert!(
            f64::from(used) / f64::from(w * h) > 0.75,
            "{used} / {w}×{h}"
        );
        assert!(w.max(h) < w.min(h) * 2, "{w}×{h}");
    }

    fn one(name: &str, image: RgbaImage) -> [Frame; 1] {
        let name = name.into();
        [Frame {
            name,
            image,
            duration_ms: 100,
        }]
    }

    #[test]
    fn extrude_repeats_the_edge_color() {
        let image = RgbaImage::from_fn(2, 1, |x, _| Rgba([x as u8 * 100, 5, 5, 255]));
        let options = SheetPack {
            margin: 1,
            extrude: 1,
            ..TIGHT
        };
        let (sheet, _) = pack(&one("a", image), &[], &options).unwrap();
        let red: Vec<_> = sheet.pixels().map(|p| (p.0[0], p.0[3])).collect();
        let row = [(0, 0), (0, 255), (0, 255), (100, 255), (100, 255), (0, 0)];
        assert_eq!(red[6..], [&row[..], &row, &row, &[(0, 0); 6]].concat());
    }

    #[test]
    fn frames_that_do_not_fit_are_refused_not_shrunk() {
        let input = one("큰 그림", RgbaImage::from_pixel(100, 10, Rgba([1; 4])));
        let many: Vec<_> = (0..12).flat_map(|_| input.clone()).collect();
        let code = |frames: &[Frame], columns, max_side| {
            let options = SheetPack {
                columns,
                max_side,
                ..TIGHT
            };
            pack(frames, &[], &options).map(drop).unwrap_err().code
        };
        assert_eq!(code(&input, None, 99), ErrorCode::LimitExceeded);
        assert_eq!(code(&many, None, 110), ErrorCode::LimitExceeded);
        assert_eq!(code(&many, Some(1), 110), ErrorCode::LimitExceeded);
        assert_eq!(code(&input, Some(2), 150), ErrorCode::InvalidInput);
        assert_eq!(code(&input, Some(0), 150), ErrorCode::InvalidInput);
        assert_eq!(code(&[], None, 150), ErrorCode::InvalidInput);
        let wild = SheetPack {
            margin: u32::MAX,
            spacing: u32::MAX,
            extrude: u32::MAX,
            ..TIGHT
        };
        assert!(pack(&input, &[], &wild).is_err());
    }

    #[test]
    fn tc_m12_02_split_sheet_can_be_joined_again() {
        for (margin, spacing) in [(0, 0), (2, 0), (0, 3), (5, 1)] {
            let input = frames(&mut Dice(77), 12, true);
            let options = SheetPack {
                columns: Some(4),
                margin,
                spacing,
                ..TIGHT
            };
            let (sheet, _) = pack(&input, &[], &options).unwrap();
            let (width, height) = input[0].image.dimensions();
            let row = |action: &str, direction, frames| SheetRow {
                action: action.into(),
                direction,
                frames,
            };
            let rows = vec![
                row("walk", Some(Direction::S), None),
                row("walk", Some(Direction::NE), Some(3)),
                row("idle", None, None),
            ];
            let mut s = SheetSplit {
                width,
                height,
                margin,
                spacing,
                duration_ms: 80,
                rows,
            };
            let meta = split(sheet.dimensions(), &s).unwrap();
            let names: Vec<_> = meta.frames.iter().map(|f| f.name.as_str()).collect();
            assert_eq!(
                names[..5],
                [
                    "walk_S_00",
                    "walk_S_01",
                    "walk_S_02",
                    "walk_S_03",
                    "walk_NE_00"
                ]
            );
            let ranges: Vec<_> = meta
                .tags
                .iter()
                .map(|t| (t.name.as_str(), t.from, t.to))
                .collect();
            assert_eq!(
                ranges,
                [("walk_S", 0, 3), ("walk_NE", 4, 6), ("idle", 7, 10)]
            );

            s.rows.clear();
            let meta = split(sheet.dimensions(), &s).unwrap();
            let parts = unpack(&sheet, &meta).unwrap();
            assert_eq!((parts.len(), meta.tags.len()), (12, 0));
            let again = pack(&parts, &[], &options).unwrap().0;
            assert!(again == sheet, "여백 {margin}, 간격 {spacing}");
        }
    }

    #[test]
    fn wrong_cell_size_is_refused() {
        let spec = |width, height, margin| SheetSplit {
            width,
            height,
            margin,
            spacing: 0,
            duration_ms: 100,
            rows: vec![],
        };
        for bad in [
            spec(15, 16, 0),
            spec(0, 16, 0),
            spec(16, 16, 1),
            spec(16, 16, 40),
            spec(16, 16, u32::MAX),
        ] {
            let e = split((64, 32), &bad).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput, "{bad:?}");
        }
        let mut s = spec(16, 16, 0);
        s.rows = vec![SheetRow {
            action: "a".into(),
            direction: None,
            frames: None,
        }];
        assert!(split((64, 32), &s).is_err(), "두 줄인데 이름이 하나다");
    }

    #[test]
    fn neighbour_json_from_common_tools_is_read() {
        let frame = r#"{"frame":{"x":0,"y":0,"w":8,"h":8},"rotated":false,"trimmed":false,
            "spriteSourceSize":{"x":0,"y":0,"w":8,"h":8},"sourceSize":{"w":8,"h":8}}"#;
        let json = format!(
            r#"{{"frames":{{"run 2":{frame},"run 10":{frame}}},"meta":{{"size":{{"w":16,"h":8}}}}}}"#
        );
        let meta = read_sheet(json.as_bytes(), (16, 8)).unwrap().unwrap();
        let names: Vec<_> = meta.frames.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["run 2", "run 10"], "적힌 순서");
        assert_eq!(meta.frames[0].duration_ms, 100);
        assert!(
            read_sheet(json.as_bytes(), (4, 8)).unwrap().is_err(),
            "그림보다 크다"
        );
        assert!(read_sheet(b"{\"prompt\":\"a cat\"}", (4, 8)).is_none());
    }

    #[test]
    fn tc_m12_03_json_matches_the_layout() {
        let input = frames(&mut Dice(3), 40, false);
        let tag = |name: &str, from, to| SheetTag {
            name: name.into(),
            from,
            to,
        };
        let tags = [tag("walk", 0, 19), tag("run", 20, 39)];
        let (sheet, meta) = pack(
            &input,
            &tags,
            &SheetPack {
                spacing: 1,
                ..TIGHT
            },
        )
        .unwrap();
        let ase = AseSheet::new(&meta, "a.png", sheet.dimensions());
        let json = serde_json::to_value(&ase).unwrap();
        assert_eq!(
            (&json["meta"]["image"], &json["meta"]["size"]["w"]),
            (&"a.png".into(), &sheet.width().into())
        );
        let list = json["frames"].as_array().unwrap();
        assert_eq!(list.len(), 40);
        for ((f, j), i) in meta.frames.iter().zip(list).zip(&input) {
            // Aseprite가 쓰는 이름 그대로다.
            let r = f.rect;
            assert_eq!(
                j["frame"],
                serde_json::json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
            );
            assert_eq!(j["spriteSourceSize"]["x"], f.source.x);
            assert_eq!(j["sourceSize"]["h"], i.image.height());
            assert_eq!(
                (&j["filename"], &j["duration"]),
                (&i.name.clone().into(), &i.duration_ms.into())
            );
            assert_eq!(j["rotated"], false);
        }
        assert_eq!(
            json["meta"]["frameTags"][1],
            serde_json::json!({"name": "run", "from": 20, "to": 39, "direction": "forward"})
        );
        assert_eq!(ase.into_meta().unwrap(), meta);
        assert!(pack(&input, &[tag("없음", 0, 40)], &TIGHT).is_err());
    }

    /// Aseprite 1.3이 내보내는 모양. 모르는 항목(layers, slices, color)은 무시한다.
    #[test]
    fn json_from_aseprite_can_be_read() {
        let json = r##"{ "frames": [
            { "filename": "hero 0.aseprite", "frame": { "x": 0, "y": 0, "w": 2, "h": 1 }, "rotated": false,
              "trimmed": true, "spriteSourceSize": { "x": 1, "y": 2, "w": 2, "h": 1 },
              "sourceSize": { "w": 4, "h": 4 }, "duration": 100 } ],
          "meta": { "app": "https://www.aseprite.org/", "version": "1.3.2-x64", "image": "hero.png",
            "format": "RGBA8888", "size": { "w": 2, "h": 1 }, "scale": "1",
            "frameTags": [ { "name": "idle", "from": 0, "to": 0, "direction": "pingpong", "color": "#000000ff" } ],
            "layers": [ { "name": "Layer 1", "opacity": 255, "blendMode": "normal" } ], "slices": [] } }"##;
        let read = |json: &str| serde_json::from_str::<AseSheet>(json).unwrap().into_meta();
        let meta = read(json).unwrap();
        assert_eq!((meta.tags[0].name.as_str(), meta.tags[0].to), ("idle", 0));
        let image = RgbaImage::from_pixel(2, 1, Rgba([9, 9, 9, 255]));
        let frames = unpack(&image, &meta).unwrap();
        assert_eq!(frames[0].image.dimensions(), (4, 4));
        assert_eq!(frames[0].image.get_pixel(1, 2).0, [9, 9, 9, 255]);
        assert_eq!(frames[0].image.get_pixel(0, 0).0, [0; 4]);
        for (from, to) in [
            (r#""frame": { "x": 0"#, r#""frame": { "x": 4294967295"#),
            (r#""sourceSize": { "w": 4"#, r#""sourceSize": { "w": 1"#),
            (r#""rotated": false"#, r#""rotated": true"#),
            (r#""to": 0"#, r#""to": 1"#),
        ] {
            assert!(json.contains(from));
            assert!(read(&json.replace(from, to)).is_err(), "{to}");
        }
    }
}
