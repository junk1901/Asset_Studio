//! 레이어가 있는 그림 파일. ASE는 레이어를 합쳐 그리고, PSD는 파일에 든 합쳐진 그림을 읽는다.

use aseprite_loader::{
    binary::{blend_mode::BlendMode, chunks::layer::LayerType, chunks::tags::AnimationDirection},
    loader::{AsepriteFile, LayerSelection},
};
use image::RgbaImage;
use studio_core::{AppError, ErrorCode, Result, SheetTag};

use crate::{
    Limits,
    anim::shown_ms,
    atlas::Frame,
    decode::{Decoded, to_srgb},
};

fn broken(detail: impl ToString) -> AppError {
    AppError::new(ErrorCode::FileTruncated).with_detail(detail)
}

fn unsupported(detail: impl ToString) -> AppError {
    AppError::new(ErrorCode::FormatUnsupported).with_detail(detail)
}

fn check(pixels: u64, limits: &Limits) -> Result<()> {
    if pixels == 0 {
        return Err(broken("크기가 0입니다"));
    }
    if pixels > limits.max_pixels {
        return Err(AppError::new(ErrorCode::LimitExceeded)
            .with_detail(format!("{pixels}픽셀, 허용 {}픽셀", limits.max_pixels)));
    }
    Ok(())
}

struct Ase<'a> {
    file: AsepriteFile<'a>,
    /// 레이어마다, 그 레이어와 부모 그룹이 모두 보이는가.
    shown: Vec<bool>,
    opacity: Vec<u8>,
    ignored: Vec<String>,
}

impl<'a> Ase<'a> {
    fn open(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        let raw = aseprite_loader::binary::file::parse_file(bytes).map_err(broken)?;
        // 읽는 라이브러리가 타일맵 레이어를 빼서 뒤 레이어의 번호가 어긋난다.
        if raw
            .layers
            .iter()
            .any(|l| !matches!(l.layer_type, LayerType::Normal | LayerType::Group))
        {
            return Err(unsupported(
                "타일맵 레이어가 있습니다. Aseprite에서 PNG로 내보내 주세요",
            ));
        }
        let mut file = AsepriteFile::load(bytes).map_err(broken)?;
        let (w, h) = file.size();
        check(u64::from(w) * u64::from(h), limits)?;
        for image in &file.images {
            check(u64::from(image.width) * u64::from(image.height), limits)?;
        }
        let flags = file.file.header.flags;
        let (mut shown, mut ignored) = (Vec::<bool>::new(), vec![]);
        let mut parents: Vec<bool> = vec![];
        for (layer, chunk) in file.layers.iter_mut().zip(&raw.layers) {
            parents.truncate(chunk.child_level.into());
            // 0x40은 따라 그리려고 넣은 참고 그림이다.
            let own = layer.visible && chunk.flags.bits() & 0x40 == 0;
            let visible = own && parents.iter().all(|v| *v);
            parents.push(own);
            shown.push(visible);
            let group = layer.layer_type == LayerType::Group;
            if !visible {
                continue;
            }
            if let BlendMode::Unknown(mode) = layer.blend_mode {
                ignored.push(format!("{}: 알 수 없는 섞기 방식 {mode}", layer.name));
                layer.blend_mode = BlendMode::Normal;
            }
            // 헤더의 두 번째 값이 있을 때만 그룹의 섞기 설정이 뜻을 갖는다.
            if group
                && flags & 2 != 0
                && (layer.opacity < 255 || layer.blend_mode != BlendMode::Normal)
            {
                ignored.push(format!("{}: 그룹의 불투명도와 섞기 방식", layer.name));
            }
        }
        for tag in &file.tags {
            if !matches!(tag.direction, AnimationDirection::Forward) {
                ignored.push(format!("{}: 거꾸로 또는 왕복 재생", tag.name));
            }
        }
        let (pw, ph) = (file.file.header.pixel_width, file.file.header.pixel_height);
        if pw != 0 && ph != 0 && pw != ph {
            ignored.push(format!("{pw}:{ph} 픽셀 비율"));
        }
        if !file.slices().is_empty() {
            ignored.push(format!("슬라이스 {}개", file.slices().len()));
        }
        let opacity = file
            .layers
            .iter()
            .map(|l| if flags & 1 == 0 { 255 } else { l.opacity })
            .collect();
        Ok(Self {
            file,
            shown,
            opacity,
            ignored,
        })
    }

    /// 아래에서 위로 한 장씩 겹친다. 라이브러리는 셀의 불투명도와 순서를 쓰지 않아 여기서 정한다.
    fn frame(&mut self, index: usize) -> Result<RgbaImage> {
        let (w, h) = self.file.size();
        let mut out = RgbaImage::new(w.into(), h.into());
        let mut cels: Vec<_> = self.file.file.frames[index]
            .cels
            .iter()
            .flatten()
            .map(|c| (usize::from(c.layer_index), i32::from(c.z_index), c.opacity))
            .filter(|(layer, ..)| self.shown[*layer])
            .collect();
        cels.sort_by_key(|(layer, z, _)| (*layer as i32 + z, *z));
        for (layer, _, opacity) in cels {
            let both = u32::from(self.opacity[layer]) * u32::from(opacity);
            self.file.layers[layer].opacity = ((both + 127) / 255) as u8;
            let only = (0..self.shown.len()).map(|i| i == layer).collect();
            self.file
                .render_frame(index, &mut out, &LayerSelection::Mask(only))
                .map_err(broken)?;
        }
        // 완전히 투명한 픽셀에 남은 색은 지운다.
        for p in out.pixels_mut().filter(|p| p.0[3] == 0) {
            p.0 = [0; 4];
        }
        Ok(out)
    }
}

/// 첫 프레임과, 파일에 무엇이 있는지.
pub(crate) fn ase(bytes: &[u8], limits: &Limits) -> Result<Decoded> {
    let mut ase = Ase::open(bytes, limits)?;
    if ase.file.frames.is_empty() {
        return Err(broken("프레임이 없습니다"));
    }
    let mut issues = vec![];
    if ase.file.frames.len() > 1 {
        issues.push(ErrorCode::AnimationIgnored.into());
    }
    if !ase.ignored.is_empty() {
        issues.push(AppError::new(ErrorCode::PartlySupported).with_detail(ase.ignored.join(", ")));
    }
    Ok(Decoded {
        image: ase.frame(0)?,
        source_color: format!("{:?}", ase.file.file.header.color_depth),
        has_icc: false,
        issues,
        parts: serde_json::json!({
            "frames": ase.file.frames.len(),
            "layers": ase.file.layers.iter().filter(|l| l.layer_type == LayerType::Normal).count(),
            "tags": ase.file.tags.len(),
        }),
    })
}

/// 모든 프레임과 태그. 프레임의 이름은 비어 있다.
pub(crate) fn ase_frames(bytes: &[u8], limits: &Limits) -> Result<(Vec<Frame>, Vec<SheetTag>)> {
    let mut ase = Ase::open(bytes, limits)?;
    let (w, h) = ase.file.size();
    let count = ase.file.frames.len();
    check(u64::from(w) * u64::from(h) * count as u64, limits)?;
    let frames = (0..count)
        .map(|i| {
            Ok(Frame {
                name: String::new(),
                duration_ms: shown_ms(ase.file.frames[i].duration.into()),
                image: ase.frame(i)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let last = (count as u32).saturating_sub(1);
    let tags = ase
        .file
        .tags
        .iter()
        .map(|t| SheetTag {
            name: t.name.clone(),
            from: u32::from(*t.range.start()).min(last),
            to: u32::from(*t.range.end()).min(last),
        })
        .filter(|t| t.from <= t.to)
        .collect();
    Ok((frames, tags))
}

/// 머리말의 표시는 두 바이트뿐이라 첫 프레임의 표시까지 본다.
pub(crate) fn is_ase(bytes: &[u8]) -> bool {
    bytes.get(4..6) == Some(b"\xE0\xA5") && bytes.get(132..134) == Some(b"\xFA\xF1")
}

/// ASE와 PSD 머리말에 적힌 크기.
pub(crate) fn header_size(head: &[u8]) -> Option<(u32, u32)> {
    if head.get(4..6) == Some(b"\xE0\xA5") {
        let side = |at: usize| Some(u32::from(u16::from_le_bytes(*head[at..].first_chunk()?)));
        return Some((side(8)?, side(10)?));
    }
    if head.starts_with(b"8BPS") {
        let side = |at: usize| Some(u32::from_be_bytes(*head.get(at..)?.first_chunk()?));
        return Some((side(18)?, side(14)?));
    }
    None
}

/// 앞에서부터 읽어 나가는 큰 끝 순서(big-endian) 바이트.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (now, rest) = self
            .0
            .split_at_checked(len)
            .ok_or_else(|| broken("PSD가 중간에 끊겼습니다"))?;
        self.0 = rest;
        Ok(now)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(
            self.take(2)?.try_into().unwrap_or_default(),
        ))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(
            self.take(4)?.try_into().unwrap_or_default(),
        ))
    }
    /// 길이가 앞에 적힌 구역.
    fn section(&mut self) -> Result<Reader<'a>> {
        let len = self.u32()? as usize;
        Ok(Reader(self.take(len)?))
    }
}

/// 레이어 수와, 합쳐진 그림의 네 번째 채널이 투명도인가. 아니면 따로 저장한 선택 영역이다.
fn psd_layers(mut section: Reader<'_>) -> Result<(usize, bool)> {
    if section.0.is_empty() {
        return Ok((0, false));
    }
    let info = section.section()?;
    if !info.0.is_empty() {
        return count_layers(info);
    }
    // 채널당 16비트면 레이어를 뒤쪽의 다른 구역에 적는다.
    section.section()?;
    let mut found = (0, false);
    while section.0.len() >= 12 {
        let key = &section.take(8)?[4..];
        let body = section.section()?;
        let pad = body.0.len().next_multiple_of(4) - body.0.len();
        section.take(pad.min(section.0.len()))?;
        match key {
            b"Lr16" => {
                let (layers, transparent) = count_layers(body)?;
                found = (layers, found.1 || transparent);
            }
            b"Mtrn" | b"Mt16" => found.1 = true,
            _ => {}
        }
    }
    Ok(found)
}

fn count_layers(mut info: Reader<'_>) -> Result<(usize, bool)> {
    let count = info.u16()? as i16;
    let mut layers = 0;
    for _ in 0..count.unsigned_abs() {
        info.take(16)?;
        let channels = usize::from(info.u16()?);
        info.take(channels * 6 + 12)?;
        let extra = info.section()?;
        // `lsct`가 있는 기록은 그룹의 시작과 끝이다.
        layers += usize::from(!extra.0.windows(8).any(|w| w == b"8BIMlsct"));
    }
    Ok((layers, count < 0))
}

/// 색 프로필과, 합쳐진 그림이 정말 들어 있는가.
fn psd_resources(mut section: Reader<'_>) -> Result<(Option<&[u8]>, bool)> {
    let (mut icc, mut merged) = (None, true);
    while section.0.len() >= 12 {
        section.take(4)?;
        let id = section.u16()?;
        let name = usize::from(section.take(1)?[0]);
        section.take(name | 1)?;
        let body = section.section()?.0;
        section.take((body.len() & 1).min(section.0.len()))?;
        match id {
            1039 => icc = Some(body),
            1057 => merged = body.get(4) != Some(&0),
            _ => {}
        }
    }
    Ok((icc, merged))
}

/// 한 줄을 PackBits로 푼다.
fn unpack_row(mut packed: &[u8], row: &mut [u8]) -> Result<()> {
    let short = || broken("압축된 줄의 길이가 맞지 않습니다");
    let mut at = 0;
    while at < row.len() {
        let (head, rest) = packed.split_first().ok_or_else(short)?;
        packed = rest;
        let n = *head as i8;
        if n == -128 {
            continue;
        }
        let len = usize::from(n.unsigned_abs()) + 1;
        let to = row.get_mut(at..at + len).ok_or_else(short)?;
        if n >= 0 {
            let (from, rest) = packed.split_at_checked(len).ok_or_else(short)?;
            to.copy_from_slice(from);
            packed = rest;
        } else {
            let (value, rest) = packed.split_first().ok_or_else(short)?;
            to.fill(*value);
            packed = rest;
        }
        at += len;
    }
    Ok(())
}

/// 파일에 함께 저장된, 레이어를 합친 그림을 읽는다.
pub(crate) fn psd(bytes: &[u8], limits: &Limits) -> Result<Decoded> {
    let mut r = Reader(bytes);
    r.take(4)?;
    if r.u16()? != 1 {
        return Err(unsupported("PSB(큰 문서 형식)"));
    }
    r.take(6)?;
    let channels = usize::from(r.u16()?);
    let (h, w) = (r.u32()?, r.u32()?);
    let (depth, mode) = (r.u16()?, r.u16()?);
    if w > limits.max_side || h > limits.max_side {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!("{w}×{h}픽셀")));
    }
    check(u64::from(w) * u64::from(h), limits)?;
    let colors = match mode {
        1 => 1,
        3 => 3,
        0 => return Err(unsupported("흑백 2색 PSD")),
        2 => return Err(unsupported("인덱스 색 PSD")),
        4 => return Err(unsupported("CMYK PSD. RGB로 바꿔 저장해 주세요")),
        _ => return Err(unsupported(format!("PSD 색 모드 {mode}"))),
    };
    let wide = match depth {
        8 => 1,
        16 => 2,
        _ => return Err(unsupported(format!("채널당 {depth}비트 PSD"))),
    };
    if channels < colors {
        return Err(broken(format!("채널 {channels}개")));
    }
    r.section()?;
    let (icc, merged) = psd_resources(r.section()?)?;
    if !merged {
        return Err(unsupported(
            "합쳐진 그림이 없습니다. Photoshop에서 '호환성 최대화'를 켜고 다시 저장해 주세요",
        ));
    }
    let (layers, transparent) = psd_layers(r.section()?)?;
    let has_alpha = transparent && channels > colors;
    let used = colors + usize::from(has_alpha);

    let (width, height) = (w as usize, h as usize);
    let stride = width * wide;
    let mut image = RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    let packed = r.u16()?;
    let mut lengths = match packed {
        0 => None,
        1 => Some(Reader(r.take(channels * height * 2)?)),
        _ => return Err(unsupported(format!("PSD 압축 방식 {packed}"))),
    };
    let mut line = vec![0; stride];
    for channel in 0..used {
        for y in 0..height {
            let row = match &mut lengths {
                Some(lengths) => {
                    let len = lengths.u16()?.into();
                    unpack_row(r.take(len)?, &mut line)?;
                    line.as_slice()
                }
                None => r.take(stride)?,
            };
            let pixels = image.as_mut()[y * width * 4..][..width * 4]
                .as_chunks_mut::<4>()
                .0;
            // 16비트는 앞 바이트가 큰 자리다.
            for (p, v) in pixels.iter_mut().zip(row.iter().step_by(wide)) {
                match (channel, colors) {
                    (0, 1) => p[..3].fill(*v),
                    (c, n) if c == n => p[3] = *v,
                    (c, _) => p[c] = *v,
                }
            }
        }
    }
    // 합쳐진 그림의 반투명한 색은 흰 바탕에 겹친 값이라 되돌린다.
    if has_alpha {
        for p in image.pixels_mut() {
            let a = i32::from(p.0[3]);
            for c in &mut p.0[..3] {
                *c = match a {
                    0 => 0,
                    _ => ((i32::from(*c) - 255 + a) * 255 / a).clamp(0, 255) as u8,
                };
            }
        }
    }
    let mut issues = vec![];
    if wide == 2 {
        issues.push(AppError::new(ErrorCode::ColorDepthReduced).with_detail("채널당 16비트"));
    }
    if let Some(icc) = icc
        && let Err(reason) = to_srgb(&mut image, icc)
    {
        issues.push(AppError::new(ErrorCode::ColorProfileIgnored).with_detail(reason));
    }
    Ok(Decoded {
        image,
        source_color: format!("{} {depth}비트", if colors == 1 { "회색" } else { "RGB" }),
        has_icc: icc.is_some(),
        issues,
        parts: serde_json::json!({ "layers": layers }),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Rgba, anim, decode, probe};

    fn chunk(kind: u16, body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32 + 6).to_le_bytes().to_vec();
        out.extend(kind.to_le_bytes());
        out.extend(body);
        out
    }

    fn text(s: &str) -> Vec<u8> {
        let mut out = (s.len() as u16).to_le_bytes().to_vec();
        out.extend(s.as_bytes());
        out
    }

    fn layer(name: &str, flags: u16, kind: u16, level: u16, blend: u16, opacity: u8) -> Vec<u8> {
        let mut b = vec![];
        for v in [flags, kind, level, 0, 0, blend] {
            b.extend(v.to_le_bytes());
        }
        b.extend([opacity, 0, 0, 0]);
        b.extend(text(name));
        chunk(0x2004, &b)
    }

    /// 압축하지 않은 셀.
    fn cel(layer: u16, (x, y): (i16, i16), opacity: u8, z: i16, side: u16, c: [u8; 4]) -> Vec<u8> {
        let mut b = layer.to_le_bytes().to_vec();
        b.extend(x.to_le_bytes());
        b.extend(y.to_le_bytes());
        b.push(opacity);
        b.extend(0u16.to_le_bytes());
        b.extend(z.to_le_bytes());
        b.extend([0; 5]);
        b.extend(side.to_le_bytes());
        b.extend(side.to_le_bytes());
        b.extend(c.repeat(usize::from(side) * usize::from(side)));
        chunk(0x2005, &b)
    }

    /// 4×4 캔버스에 청크를 프레임마다 넣은 파일.
    fn ase_file(frames: &[(u16, Vec<Vec<u8>>)]) -> Vec<u8> {
        let mut body = vec![];
        for (duration, chunks) in frames {
            let bytes = chunks.concat();
            body.extend((bytes.len() as u32 + 16).to_le_bytes());
            body.extend(0xF1FA_u16.to_le_bytes());
            body.extend((chunks.len() as u16).to_le_bytes());
            body.extend(duration.to_le_bytes());
            body.extend([0; 2]);
            body.extend((chunks.len() as u32).to_le_bytes());
            body.extend(bytes);
        }
        let mut head = (body.len() as u32 + 128).to_le_bytes().to_vec();
        for v in [0xA5E0, frames.len() as u16, 4, 4, 32] {
            head.extend(v.to_le_bytes());
        }
        head.extend(3u32.to_le_bytes());
        head.resize(128, 0);
        head.extend(body);
        head
    }

    const RED: [u8; 4] = [200, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 200, 255];

    /// 레이어 4개(하나는 숨긴 그룹 안), 프레임 2개, 태그 2개.
    pub(crate) fn sample_ase() -> Vec<u8> {
        let mut tags = 2u16.to_le_bytes().to_vec();
        tags.extend([0; 8]);
        for (from, to, direction, name) in [(0u16, 0u16, 0u8, "idle"), (0, 1, 2, "walk")] {
            tags.extend(from.to_le_bytes());
            tags.extend(to.to_le_bytes());
            tags.push(direction);
            tags.extend([0; 12]);
            tags.extend(text(name));
        }
        ase_file(&[
            (
                120,
                vec![
                    layer("바탕", 1, 0, 0, 0, 255),
                    layer("숨김", 0, 1, 0, 0, 255),
                    layer("안쪽", 1, 0, 1, 0, 255),
                    layer("위", 1, 0, 0, 0, 255),
                    chunk(0x2018, &tags),
                    cel(0, (0, 0), 255, 0, 4, RED),
                    cel(2, (0, 0), 255, 0, 4, [9, 9, 9, 255]),
                    cel(3, (-1, -1), 128, 0, 2, BLUE),
                ],
            ),
            (
                0,
                vec![
                    cel(0, (1, 1), 255, 0, 2, RED),
                    // 순서를 두 칸 이상 내려 바탕보다 아래에 그린다.
                    cel(3, (0, 0), 255, -4, 4, BLUE),
                ],
            ),
        ])
    }

    #[test]
    fn tc_m02_08_ase_layers_frames_and_tags_match() {
        let limits = Limits::default();
        let bytes = sample_ase();
        let p = probe(&bytes, "walk.aseprite", &limits);
        assert_eq!(p.error, None);
        assert_eq!((p.width, p.height), (Some(4), Some(4)));
        let counts = ["frames", "layers", "tags"].map(|k| p.meta[k].as_u64());
        assert_eq!(counts, [Some(2), Some(3), Some(2)]);
        assert_eq!(p.meta["animated"], true);
        let codes: Vec<_> = p.warnings.iter().map(|w| w.code).collect();
        assert_eq!(
            codes,
            [ErrorCode::AnimationIgnored, ErrorCode::PartlySupported]
        );
        let ignored = p.warnings[1].detail.as_deref().unwrap();
        assert!(ignored.contains("walk: 거꾸로 또는 왕복"), "{ignored}");

        let (frames, tags) = anim::frames(&bytes, &limits).unwrap();
        let times: Vec<_> = frames.iter().map(|f| f.duration_ms).collect();
        assert_eq!(times, [120, 100]);
        let tags: Vec<_> = tags
            .iter()
            .map(|t| (t.name.as_str(), t.from, t.to))
            .collect();
        assert_eq!(tags, [("idle", 0, 0), ("walk", 0, 1)]);
        // 셀의 불투명도 50%로 겹치고, 캔버스 밖은 잘리고, 숨긴 그룹의 그림은 나오지 않는다.
        let first = &frames[0].image;
        let mixed = first.get_pixel(0, 0).0;
        assert!(
            (95..=105).contains(&mixed[0]) && (95..=105).contains(&mixed[2]),
            "{mixed:?}"
        );
        assert_eq!(first.get_pixel(1, 1).0, RED);
        // z 순서가 레이어 순서를 이긴다.
        let second = RgbaImage::from_fn(4, 4, |x, y| {
            Rgba(if (1..3).contains(&x) && (1..3).contains(&y) {
                RED
            } else {
                BLUE
            })
        });
        assert_eq!(frames[1].image, second);
    }

    #[test]
    fn broken_or_unsupported_layers_are_reported() {
        let limits = Limits::default();
        let bytes = sample_ase();
        assert!(decode(&bytes[..bytes.len() / 2], &limits).is_err());
        let small = Limits {
            max_pixels: 20,
            ..limits
        };
        assert!(decode(&bytes, &small).is_ok(), "첫 장면만 읽는다");
        let e = anim::frames(&bytes, &small).unwrap_err();
        assert_eq!(e.code, ErrorCode::LimitExceeded);
        let mut tilemap = layer("맵", 1, 2, 0, 0, 255);
        tilemap.extend([0; 4]);
        tilemap[0] += 4;
        let e = decode(&ase_file(&[(100, vec![tilemap])]), &limits).unwrap_err();
        assert_eq!(e.code, ErrorCode::FormatUnsupported);
        let odd = layer("특이", 1, 0, 0, 99, 255);
        let made = decode(
            &ase_file(&[(100, vec![odd, cel(0, (0, 0), 255, 0, 4, RED)])]),
            &limits,
        );
        let made = made.unwrap();
        assert_eq!(made.issues[0].code, ErrorCode::PartlySupported);
        assert_eq!(made.image.get_pixel(3, 3).0, RED);
    }

    /// 2×1 RGBA. 왼쪽은 불투명한 빨강, 오른쪽은 흰 바탕에 겹친 50% 파랑이다.
    pub(crate) fn sample_psd(depth: u16, mode: u16, packed: bool, count: i16) -> Vec<u8> {
        psd_with(&[], depth, mode, packed, count)
    }

    fn resource(id: u16, body: &[u8]) -> Vec<u8> {
        let mut out = b"8BIM".to_vec();
        out.extend(id.to_be_bytes());
        out.extend([0; 2]);
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out.resize(out.len().next_multiple_of(2), 0);
        out
    }

    fn psd_with(resources: &[u8], depth: u16, mode: u16, packed: bool, count: i16) -> Vec<u8> {
        let mut out = b"8BPS\0\x01\0\0\0\0\0\0\0\x04".to_vec();
        out.extend(1u32.to_be_bytes());
        out.extend(2u32.to_be_bytes());
        out.extend(depth.to_be_bytes());
        out.extend(mode.to_be_bytes());
        out.extend([0; 4]);
        out.extend((resources.len() as u32).to_be_bytes());
        out.extend(resources);
        let mut info = count.to_be_bytes().to_vec();
        for i in 0..count.unsigned_abs() {
            info.extend([0; 16]);
            info.extend([0, 1]);
            info.extend([0; 6]);
            info.extend(b"8BIMnorm\xFF\0\0\0");
            // 마지막 기록은 그룹이다.
            let extra: &[u8] = if i + 1 == count.unsigned_abs() {
                b"8BIMlsct\0\0\0\x04\0\0\0\x01"
            } else {
                b"\0\0\0\0"
            };
            info.extend((extra.len() as u32).to_be_bytes());
            info.extend(extra);
        }
        out.extend((info.len() as u32 + 4).to_be_bytes());
        out.extend((info.len() as u32).to_be_bytes());
        out.extend(info);
        let planes = [[200, 127], [0, 127], [0, 255], [255, 128]];
        let wide = usize::from(depth / 8);
        let rows = planes.map(|p| p.iter().flat_map(|v| vec![*v; wide]).collect::<Vec<u8>>());
        if packed {
            out.extend([0, 1]);
            for row in &rows {
                out.extend((row.len() as u16 + 1).to_be_bytes());
            }
            for row in &rows {
                out.push(row.len() as u8 - 1);
                out.extend(row);
            }
        } else {
            out.extend([0, 0]);
            out.extend(rows.concat());
        }
        out
    }

    /// 레이어 구역을 포토샵이 16비트에서 쓰는 자리로 옮긴다.
    fn in_late_section(bytes: Vec<u8>) -> Vec<u8> {
        let at = 34;
        let len = u32::from_be_bytes(*bytes[at..].first_chunk().unwrap()) as usize;
        let info = &bytes[at + 8..at + 4 + len];
        let mut late = [0; 8].to_vec();
        late.extend(b"8BIMabcd\0\0\0\x01x\0\0\0");
        late.extend(b"8BIMLr16");
        late.extend((info.len() as u32).to_be_bytes());
        late.extend(info);
        late.resize(late.len().next_multiple_of(4), 0);
        let mut out = bytes[..at].to_vec();
        out.extend((late.len() as u32).to_be_bytes());
        out.extend(late);
        out.extend(&bytes[at + 4 + len..]);
        out
    }

    #[test]
    fn tc_m02_08_psd_composite_and_layer_count_match() {
        let limits = Limits::default();
        for (depth, packed) in [(8, false), (8, true), (16, true)] {
            let bytes = sample_psd(depth, 3, packed, -3);
            let bytes = if depth == 16 {
                in_late_section(bytes)
            } else {
                bytes
            };
            let p = probe(&bytes, "a.psd", &limits);
            assert_eq!(p.error, None);
            assert_eq!((p.width, p.height), (Some(2), Some(1)));
            assert_eq!(p.meta["layers"], 2, "그룹은 세지 않는다");
            let reduced = p
                .warnings
                .iter()
                .any(|w| w.code == ErrorCode::ColorDepthReduced);
            assert_eq!(reduced, depth == 16);
            let image = decode(&bytes, &limits).unwrap().image;
            assert_eq!(image.get_pixel(0, 0).0, RED);
            assert_eq!(image.get_pixel(1, 0).0, [0, 0, 255, 128]);
        }
        // 레이어 수가 양수면 네 번째 채널은 투명도가 아니라 따로 저장한 선택 영역이다.
        let image = decode(&sample_psd(8, 3, false, 1), &limits).unwrap().image;
        assert_eq!(image.get_pixel(1, 0).0, [127, 127, 255, 255]);
        let e = decode(&sample_psd(8, 4, false, 1), &limits).unwrap_err();
        assert!(e.detail.unwrap().contains("CMYK"));
        let empty = resource(1057, &[0, 0, 0, 1, 0]);
        let e = decode(&psd_with(&empty, 8, 3, false, 1), &limits).unwrap_err();
        assert!(e.detail.unwrap().contains("호환성 최대화"));
        let icc = resource(
            1039,
            &moxcms::ColorProfile::new_display_p3().encode().unwrap(),
        );
        let d = decode(&psd_with(&icc, 8, 3, false, -1), &limits).unwrap();
        assert!(d.has_icc && d.issues.is_empty());
        assert!(
            d.image.get_pixel(0, 0).0[0] > 210,
            "넓은 색 영역에서 sRGB로 바꾼다"
        );
        let bytes = sample_psd(8, 3, true, -3);
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end], &limits).is_err(), "{end}");
        }
    }

    #[test]
    fn packbits_repeats_and_copies() {
        let mut row = [0; 7];
        unpack_row(&[0xFE, 5, 0x80, 1, 6, 7, 0xFF, 9], &mut row).unwrap();
        assert_eq!(row, [5, 5, 5, 6, 7, 9, 9]);
        assert!(unpack_row(&[0xFE, 5], &mut row).is_err());
        assert!(unpack_row(&[0x81, 5], &mut row).is_err(), "줄보다 길다");
    }

    #[test]
    fn tc_m02_08_ase_is_read_whatever_its_size_is() {
        // 첫 바이트는 파일 크기다. `<`이거나 빈칸 다음의 `<`이면 SVG처럼 보인다.
        for size in [&b"<"[..], b" <", b"\n\t<"] {
            let mut bytes = sample_ase();
            bytes[..size.len()].copy_from_slice(size);
            let p = probe(&bytes, "walk.aseprite", &Limits::default());
            assert_eq!((p.error, p.width), (None, Some(4)), "{size:?}");
        }
    }
}
