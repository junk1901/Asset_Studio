use std::{
    fs::File,
    io::{BufRead, BufReader, Cursor, Read, Seek},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

use image::{
    AnimationDecoder, DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageError,
    ImageReader, RgbaImage,
    codecs::{
        gif::GifDecoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
use studio_core::{AppError, ErrorCode, Result};

use crate::{layered, svg};

/// 파일을 열 때의 상한. 바꿀 수는 있어도 끌 수는 없다.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_side: u32,
    pub max_pixels: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 4 << 30,
            max_side: 32_768,
            max_pixels: 1 << 28,
        }
    }
}

/// 작업용 이미지. sRGB 8비트이고 알파를 곱하지 않은 RGBA다.
#[derive(Debug)]
pub struct Decoded {
    pub image: RgbaImage,
    pub source_color: String,
    pub has_icc: bool,
    /// 읽기는 했지만 사용자가 알아야 하는 점.
    pub issues: Vec<AppError>,
    /// 형식마다 다른 정보. 프레임, 레이어, 태그의 수처럼 `meta_json`에 함께 적는다.
    pub parts: serde_json::Value,
}

/// 이미지 하나를 처리할 때 동시에 갖는 사본 수. 16비트 원본은 픽셀당 8바이트라 둘로 센다.
const COPIES: u64 = 4;

/// `width`×`height` 이미지를 처리하는 데 드는 메모리의 어림값(바이트).
pub fn image_memory((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height) * 4 * COPIES
}

/// 파일의 머리말만 읽어 이미지 크기를 알아낸다. 이미지가 아니거나 너무 커서 거부할 파일이면 `None`이다.
pub fn dimensions(path: &Path, limits: &Limits) -> Option<(u32, u32)> {
    dimensions_in(BufReader::new(File::open(path).ok()?), limits)
}

pub fn dimensions_in(mut from: impl BufRead + Seek, limits: &Limits) -> Option<(u32, u32)> {
    let size = guard(ErrorCode::DecoderPanic, || {
        let mut head = vec![];
        from.by_ref().take(64).read_to_end(&mut head)?;
        if let Some(size) = layered::header_size(&head) {
            return Ok(size);
        }
        if svg::looks_like(&head) {
            from.read_to_end(&mut head)?;
            return svg::natural_size(&head, limits);
        }
        from.rewind()?;
        ImageReader::new(from)
            .with_guessed_format()?
            .into_dimensions()
            .map_err(image_error)
    });
    size.ok()
        .filter(|(w, h)| u64::from(*w) * u64::from(*h) <= limits.max_pixels)
}

/// 그림 파일을 작업용 이미지로 바꾼다. 색 프로필과 회전 정보를 적용한다.
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Decoded> {
    if bytes.is_empty() {
        return Err(ErrorCode::FileEmpty.into());
    }
    guard(ErrorCode::DecoderPanic, || {
        // ASE는 파일 크기로 시작해 첫 글자가 `<`일 수 있다. SVG보다 먼저 본다.
        if layered::is_ase(bytes) {
            layered::ase(bytes, limits)
        } else if svg::looks_like(bytes) {
            svg::svg(bytes, limits)
        } else if bytes.starts_with(b"8BPS") {
            layered::psd(bytes, limits)
        } else {
            decode_inner(bytes, limits)
        }
    })
}

pub(crate) fn budget(limits: &Limits) -> image::Limits {
    let mut budget = image::Limits::default();
    budget.max_image_width = Some(limits.max_side);
    budget.max_image_height = Some(limits.max_side);
    // 16비트 RGBA가 가장 크다. 디코더의 임시 버퍼까지 고려해 두 배를 준다.
    budget.max_alloc = Some(limits.max_pixels.saturating_mul(16));
    budget
}

fn decode_inner(bytes: &[u8], limits: &Limits) -> Result<Decoded> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(budget(limits));
    let is_jpeg = reader.format() == Some(image::ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().map_err(image_error)?;

    let (w, h) = decoder.dimensions();
    if w > limits.max_side || h > limits.max_side || u64::from(w) * u64::from(h) > limits.max_pixels
    {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
            "{w}×{h}픽셀, 허용: 한 변 {}·총 {}픽셀",
            limits.max_side, limits.max_pixels
        )));
    }
    if is_jpeg && !jpeg_is_complete(bytes) {
        return Err(AppError::new(ErrorCode::FileTruncated).with_detail("JPEG 끝 표시가 없습니다"));
    }

    let mut issues = vec![];
    let color = decoder.original_color_type();
    if u32::from(color.bits_per_pixel()) / u32::from(color.channel_count()) > 8 {
        issues.push(AppError::new(ErrorCode::ColorDepthReduced).with_detail(format!("{color:?}")));
    }
    if is_animated(bytes) {
        issues.push(ErrorCode::AnimationIgnored.into());
    }
    let icc = decoder.icc_profile().unwrap_or(None);
    let orientation = decoder.orientation().map_err(image_error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    image.apply_orientation(orientation);
    let mut image = image.into_rgba8();
    if let Some(icc) = &icc
        && let Err(reason) = to_srgb(&mut image, icc)
    {
        issues.push(AppError::new(ErrorCode::ColorProfileIgnored).with_detail(reason));
    }
    Ok(Decoded {
        image,
        source_color: format!("{color:?}"),
        has_icc: icc.is_some(),
        issues,
        parts: serde_json::json!({}),
    })
}

pub(crate) fn to_srgb(image: &mut RgbaImage, icc: &[u8]) -> Result<(), String> {
    let source = ColorProfile::new_from_slice(icc).map_err(|e| e.to_string())?;
    if source.color_space != DataColorSpace::Rgb {
        return Err(format!("{:?} 프로필", source.color_space));
    }
    let transform = source
        .create_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            Layout::Rgba,
            TransformOptions::default(),
        )
        .map_err(|e| e.to_string())?;

    // 이미 sRGB면 건드리지 않는다. 반올림 오차 1도 도트 이미지의 색 수를 바꾼다.
    let grid: Vec<u8> = (0..=8_u32)
        .flat_map(|r| (0..=8_u32).flat_map(move |g| (0..=8_u32).map(move |b| [r, g, b])))
        .flat_map(|c| [level(c[0]), level(c[1]), level(c[2]), 255])
        .collect();
    let mut mapped = vec![0; grid.len()];
    transform
        .transform(&grid, &mut mapped)
        .map_err(|e| e.to_string())?;
    if grid.iter().zip(&mapped).all(|(a, b)| a.abs_diff(*b) <= 1) {
        return Ok(());
    }

    let stride = image.width() as usize * 4;
    let mut row = vec![0; stride];
    for line in image.chunks_exact_mut(stride.max(1)) {
        transform
            .transform(line, &mut row)
            .map_err(|e| e.to_string())?;
        line.copy_from_slice(&row);
    }
    Ok(())
}

fn level(step: u32) -> u8 {
    (step * 255 / 8) as u8
}

/// 마지막 스캔 뒤에 끝 표시(EOI)가 있는지 본다. 압축 데이터 안의 `FF`는 항상 `FF 00`으로
/// 적히므로 두 표시를 데이터와 혼동하지 않는다.
fn jpeg_is_complete(bytes: &[u8]) -> bool {
    let last = |marker: u8| bytes.windows(2).rposition(|w| w == [0xFF, marker]);
    matches!((last(0xDA), last(0xD9)), (Some(scan), Some(end)) if end > scan)
}

pub(crate) fn is_animated(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"GIF8") {
        // 프레임 수가 머리말에 없어 두 번째 프레임이 있는지 직접 읽어 본다.
        return GifDecoder::new(Cursor::new(bytes))
            .is_ok_and(|d| d.into_frames().take(2).filter(Result::is_ok).count() == 2);
    }
    if bytes.starts_with(b"\x89PNG") {
        // acTL은 반드시 첫 IDAT보다 앞에 온다.
        let mut at = 8;
        while let Some(head) = bytes.get(at..at + 8) {
            match &head[4..] {
                b"acTL" => return true,
                b"IDAT" => return false,
                _ => {}
            }
            let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
            at = at.saturating_add(len).saturating_add(12);
        }
        return false;
    }
    bytes.get(8..16) == Some(b"WEBPVP8X") && bytes.get(20).is_some_and(|flags| flags & 2 != 0)
}

pub(crate) fn image_error(e: ImageError) -> AppError {
    let code = match &e {
        ImageError::Limits(_) => ErrorCode::LimitExceeded,
        ImageError::Unsupported(_) => ErrorCode::FormatUnsupported,
        _ => ErrorCode::FileTruncated,
    };
    AppError::new(code).with_detail(e)
}

/// panic을 `code` 오류로 바꿔 그 항목만 실패하게 한다.
pub fn guard<T>(code: ErrorCode, f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|cause| {
        let text = cause
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| cause.downcast_ref::<&str>().copied())
            .unwrap_or("원인을 알 수 없음");
        Err(AppError::new(code).with_detail(text))
    })
}

/// 결과를 PNG로 저장한다. 같은 이미지는 항상 같은 바이트가 되도록 압축 설정을 고정한다.
pub fn encode_png(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = vec![];
    PngEncoder::new_with_quality(&mut out, CompressionType::Default, FilterType::Adaptive)
        .write_image(
            image,
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use image::{
        DynamicImage, ExtendedColorType, ImageEncoder, Rgba,
        codecs::{jpeg::JpegEncoder, png::PngEncoder},
    };

    pub(crate) fn png(im: &RgbaImage) -> Vec<u8> {
        encode_png(im).unwrap()
    }

    fn codes(d: &Decoded) -> Vec<ErrorCode> {
        d.issues.iter().map(|i| i.code).collect()
    }

    /// 방향 태그 하나만 있는 EXIF.
    fn exif(orientation: u8) -> Vec<u8> {
        let mut v = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        v.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
        v
    }

    #[test]
    fn keeps_rgb_under_transparent_pixels() {
        let im = RgbaImage::from_fn(4, 4, |x, y| {
            Rgba([x as u8 * 9, y as u8 * 7, 200, (x * 85) as u8])
        });
        let d = decode(&png(&im), &Limits::default()).unwrap();
        assert_eq!(d.image, im);
        assert!(codes(&d).is_empty());
    }

    #[test]
    fn tc_m05_04_display_p3_becomes_srgb() {
        // 기준값은 P3→sRGB 행렬을 별도 Python 스크립트로 계산했다.
        let cases = [
            ([200, 100, 50, 255], [215, 93, 31, 255]),
            ([90, 140, 120, 128], [73, 142, 119, 128]),
            ([128, 128, 128, 0], [128, 128, 128, 0]),
            ([30, 60, 200, 255], [17, 61, 208, 255]),
        ];
        let mut bytes = vec![];
        let mut enc = PngEncoder::new(&mut bytes);
        enc.set_icc_profile(ColorProfile::new_display_p3().encode().unwrap())
            .unwrap();
        let raw: Vec<u8> = cases.iter().flat_map(|c| c.0).collect();
        enc.write_image(&raw, 4, 1, ExtendedColorType::Rgba8)
            .unwrap();
        let d = decode(&bytes, &Limits::default()).unwrap();
        for (px, (_, want)) in d.image.pixels().zip(cases) {
            for (a, b) in px.0.iter().zip(want) {
                assert!(a.abs_diff(b) <= 1, "{px:?} != {want:?}");
            }
        }
    }

    /// sRGB 프로필이 붙은 도트 이미지의 색이 변환 오차로 1씩 바뀌면 안 된다.
    #[test]
    fn srgb_profile_changes_nothing() {
        let im = RgbaImage::from_fn(256, 64, |x, y| {
            Rgba([x as u8, (y * 4) as u8, (x ^ y) as u8, 255])
        });
        let mut bytes = vec![];
        let mut enc = PngEncoder::new(&mut bytes);
        enc.set_icc_profile(ColorProfile::new_srgb().encode().unwrap())
            .unwrap();
        enc.write_image(&im, 256, 64, ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(decode(&bytes, &Limits::default()).unwrap().image, im);
    }

    #[test]
    fn broken_profile_warns_and_keeps_pixels() {
        let im = RgbaImage::from_pixel(2, 2, Rgba([1, 2, 3, 255]));
        let mut bytes = vec![];
        let mut enc = PngEncoder::new(&mut bytes);
        enc.set_icc_profile(vec![7; 200]).unwrap();
        enc.write_image(&im, 2, 2, ExtendedColorType::Rgba8)
            .unwrap();
        let d = decode(&bytes, &Limits::default()).unwrap();
        assert_eq!(d.image, im);
        assert_eq!(codes(&d), [ErrorCode::ColorProfileIgnored]);
    }

    #[test]
    fn tc_m05_04_exif_rotation_is_applied() {
        // 가로 3 × 세로 2. 방향 6은 시계 방향 90도다.
        let im = RgbaImage::from_fn(3, 2, |x, y| {
            Rgba([(x * 100) as u8, (y * 200) as u8, 0, 255])
        });
        let mut bytes = vec![];
        let mut enc = PngEncoder::new(&mut bytes);
        enc.set_exif_metadata(exif(6)).unwrap();
        enc.write_image(&im, 3, 2, ExtendedColorType::Rgba8)
            .unwrap();
        let d = decode(&bytes, &Limits::default()).unwrap();
        assert_eq!(d.image, image::imageops::rotate90(&im));

        let mut jpg = vec![];
        let mut enc = JpegEncoder::new(&mut jpg);
        enc.set_exif_metadata(exif(6)).unwrap();
        enc.write_image(&[120; 3 * 2 * 3], 3, 2, ExtendedColorType::Rgb8)
            .unwrap();
        assert_eq!(
            decode(&jpg, &Limits::default()).unwrap().image.dimensions(),
            (2, 3)
        );
    }

    #[test]
    fn sixteen_bit_is_reduced_with_warning() {
        let im = DynamicImage::ImageRgba16(image::ImageBuffer::from_pixel(
            2,
            2,
            Rgba([65535, 0, 32896, 65535]),
        ));
        let mut bytes = std::io::Cursor::new(vec![]);
        im.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let d = decode(bytes.get_ref(), &Limits::default()).unwrap();
        assert_eq!(d.image.get_pixel(0, 0).0, [255, 0, 128, 255]);
        assert_eq!(codes(&d), [ErrorCode::ColorDepthReduced]);
    }

    #[test]
    fn tc_m02_04_truncated_files() {
        let im = RgbaImage::from_fn(64, 64, |x, y| Rgba([(x * y) as u8, x as u8, y as u8, 255]));
        let full = png(&im);
        let e = decode(&full[..full.len() / 2], &Limits::default()).unwrap_err();
        assert_eq!(e.code, ErrorCode::FileTruncated);
        assert_eq!(
            decode(&[], &Limits::default()).unwrap_err().code,
            ErrorCode::FileEmpty
        );

        // JPEG 디코더는 끊긴 파일도 회색으로 채워 통과시키므로 따로 확인한다.
        let mut jpg = vec![];
        let rgb = DynamicImage::ImageRgba8(im).to_rgb8();
        JpegEncoder::new(&mut jpg).encode_image(&rgb).unwrap();
        decode(&jpg, &Limits::default()).unwrap();
        let e = decode(&jpg[..jpg.len() / 2], &Limits::default()).unwrap_err();
        assert_eq!(e.code, ErrorCode::FileTruncated);
    }

    #[test]
    fn tc_m02_04_oversized_header_is_rejected_before_allocation() {
        let mut bytes = png(&RgbaImage::new(1, 1));
        bytes[16..20].copy_from_slice(&100_000_u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&100_000_u32.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(
            decode(&bytes, &Limits::default()).unwrap_err().code,
            ErrorCode::LimitExceeded
        );

        // 한 변은 허용 범위지만 총 픽셀 수가 넘는 경우.
        let small = Limits {
            max_pixels: 99,
            ..Limits::default()
        };
        let e = decode(&png(&RgbaImage::new(10, 10)), &small).unwrap_err();
        assert_eq!(e.code, ErrorCode::LimitExceeded);
    }

    fn crc32(data: &[u8]) -> u32 {
        !data.iter().fold(!0, |mut c, b| {
            c ^= u32::from(*b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            c
        })
    }

    #[test]
    fn decoder_panic_becomes_error() {
        let e = guard(ErrorCode::DecoderPanic, || -> Result<()> {
            panic!("디코더 결함")
        })
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::DecoderPanic);
        assert!(e.detail.unwrap().contains("디코더 결함"));
    }

    #[test]
    fn detects_animation_markers() {
        let still = png(&RgbaImage::new(1, 1));
        assert!(!is_animated(&still));
        let mut apng = still.clone();
        apng.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\0\0\0\0");
        assert!(is_animated(&apng));
        assert!(is_animated(
            b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0\0\0\0\0\0\0"
        ));
        assert!(!is_animated(
            b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x10\0\0\0\0\0\0\0\0\0"
        ));
    }
}
