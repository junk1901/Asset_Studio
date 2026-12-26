use studio_core::{AppError, ErrorCode, MediaKind, SupportGrade, palette};

use crate::{
    Limits,
    decode::{Decoded, decode, is_animated},
    svg,
};

/// 형식 판정에 필요한 앞부분 길이.
pub const HEADER_BYTES: usize = 64;

/// 파일을 살펴본 결과. `error`가 있으면 보관만 할 수 있다.
#[derive(Debug)]
pub struct Probe {
    pub format: String,
    pub kind: MediaKind,
    pub grade: SupportGrade,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub meta: serde_json::Value,
    pub warnings: Vec<AppError>,
    pub error: Option<AppError>,
}

/// 앞부분 바이트로 형식을 정한다. 확장자는 믿지 않는다.
fn signature(b: &[u8]) -> Option<(&'static str, MediaKind)> {
    use MediaKind::{Audio, Document, Image, Model, Other, Video};
    let at = |offset: usize, magic: &[u8]| b.get(offset..).is_some_and(|b| b.starts_with(magic));
    Some(match b {
        _ if at(0, b"\x89PNG\r\n\x1a\n") => ("png", Image),
        _ if at(0, b"\xFF\xD8\xFF") => ("jpg", Image),
        _ if at(0, b"RIFF") && at(8, b"WEBP") => ("webp", Image),
        _ if at(0, b"BM") => ("bmp", Image),
        _ if at(0, b"GIF8") => ("gif", Image),
        _ if at(0, b"II*\0") || at(0, b"MM\0*") => ("tiff", Image),
        _ if at(0, b"8BPS") => ("psd", Image),
        _ if at(4, b"\xE0\xA5") => ("aseprite", Image),
        _ if at(0, b"DDS ") => ("dds", Image),
        _ if at(0, b"\xABKTX 20\xBB") => ("ktx2", Image),
        _ if at(0, b"\x76\x2F\x31\x01") => ("exr", Image),
        _ if at(0, b"glTF") => ("glb", Model),
        _ if at(0, b"Kaydara FBX Binary") || at(0, b"; FBX ") => ("fbx", Model),
        _ if at(0, b"BLENDER") => ("blend", Model),
        _ if at(0, b"RIFF") && at(8, b"WAVE") => ("wav", Audio),
        _ if at(0, b"OggS") => ("ogg", Audio),
        _ if at(0, b"fLaC") => ("flac", Audio),
        _ if at(0, b"ID3") || mp3_frame(b) => ("mp3", Audio),
        _ if at(4, b"ftypM4A") || at(4, b"ftypM4B") => ("m4a", Audio),
        _ if at(4, b"ftyp") => ("mp4", Video),
        _ if at(0, b"\x1A\x45\xDF\xA3") => ("webm", Video),
        _ if at(0, b"%PDF") => ("pdf", Document),
        _ if at(0, b"PK\x03\x04") => ("zip", Other),
        _ if at(0, b"MZ") => ("exe", Other),
        _ => return None,
    })
}

/// 태그 없이 바로 시작하는 MP3의 첫 조각. 쓰지 않는 값이 들어 있으면 우연히 비슷한 다른 파일이다.
fn mp3_frame(b: &[u8]) -> bool {
    let [0xFF, kind, rate, ..] = *b else {
        return false;
    };
    let layer_three = kind & 0xE6 == 0xE2 && kind & 0x18 != 0x08;
    layer_three && !matches!(rate >> 4, 0 | 15) && rate & 0x0C != 0x0C
}

/// SVG, glTF, OBJ는 글이라 시그니처가 없다. 확장자가 맞고 내용이 그럴듯하면 파서가 확인한다. MP4 상자에 소리만
/// 담은 파일은 이름표가 영상과 같을 수 있어 확장자를 함께 본다.
fn find(bytes: &[u8], name: &str) -> Option<(&'static str, MediaKind)> {
    let ext = extension(name);
    let named = |e| ext.as_deref() == Some(e);
    match signature(bytes) {
        Some(("mp4", _)) if named("m4a") => Some(("m4a", MediaKind::Audio)),
        None if named("svg") && svg::looks_like(bytes) => Some(("svg", MediaKind::Image)),
        None if named("gltf") && bytes.trim_ascii_start().starts_with(b"{") => {
            Some(("gltf", MediaKind::Model))
        }
        // 컴파일러가 만드는 .obj는 0이 섞인 이진 파일이다.
        None if named("obj") && !bytes.is_empty() && !bytes.contains(&0) => {
            Some(("obj", MediaKind::Model))
        }
        found => found,
    }
}

fn extension(name: &str) -> Option<String> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    (!ext.is_empty() && ext.len() <= 10 && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then_some(ext)
}

/// 확장자의 다른 표기를 signature가 쓰는 이름으로 맞춘다.
pub fn canonical(ext: &str) -> &str {
    match ext {
        "vrm" => "glb",
        "jpeg" | "jpe" | "jfif" => "jpg",
        "tif" => "tiff",
        "ase" => "aseprite",
        "dib" => "bmp",
        "apng" => "png",
        "m4b" => "m4a",
        "mov" | "m4v" => "mp4",
        "mkv" => "webm",
        "dll" | "scr" => "exe",
        "psb" => "psd",
        "oga" | "opus" => "ogg",
        other => other,
    }
}

const DECODABLE: [&str; 8] = ["png", "jpg", "webp", "bmp", "gif", "aseprite", "psd", "svg"];

/// 화면이 원본 그대로 보여 주거나 들려줄 수 있는 형식의 MIME 이름. SVG는 바깥 파일을 가리킬 수 있어 뺀다.
pub fn mime(format: &str) -> Option<&'static str> {
    Some(match format {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => return None,
    })
}

/// 내용으로 정한 형식. 모르는 내용이면 확장자를 쓴다.
pub fn format(bytes: &[u8], name: &str) -> String {
    match (find(bytes, name), extension(name)) {
        (Some((format, _)), _) => format.to_owned(),
        (None, Some(ext)) => canonical(&ext).to_owned(),
        (None, None) => "bin".to_owned(),
    }
}

/// 앞부분만 보고 파일 전체를 읽어야 하는지 알려 준다. 큰 영상이나 모델을 통째로 읽지 않기 위해서다.
pub fn needs_full_read(header: &[u8], name: &str) -> bool {
    match find(header, name) {
        Some((format, _)) => DECODABLE.contains(&format),
        None => palette_format(name).is_some(),
    }
}

/// 팔레트는 텍스트라 시그니처가 없다. 확장자로 고르고 내용은 파서가 확인한다.
fn palette_format(name: &str) -> Option<palette::Format> {
    palette::Format::from_name(&extension(name)?)
}

/// 파일 내용을 검사한다. 형식이 이미지가 아니면 `bytes`는 앞부분만 있어도 된다.
pub fn probe(bytes: &[u8], name: &str, limits: &Limits) -> Probe {
    let ext = extension(name);
    let found = find(bytes, name);
    let format = format(bytes, name);
    let mut p = Probe {
        kind: found.map_or(MediaKind::Other, |(_, kind)| kind),
        grade: SupportGrade::Store,
        width: None,
        height: None,
        meta: serde_json::json!({ "schema_version": 1 }),
        warnings: vec![],
        error: None,
        format,
    };
    if let (Some((format, _)), Some(ext)) = (found, &ext)
        && canonical(ext) != format
    {
        p.warnings.push(
            AppError::new(ErrorCode::SignatureMismatch).with_detail(format!(".{ext} → {format}")),
        );
    }
    if p.format == "exe" {
        p.warnings.push(ErrorCode::ExecutableFile.into());
    }
    if bytes.is_empty() {
        p.error = Some(ErrorCode::FileEmpty.into());
        return p;
    }
    if found.is_none()
        && let Some(format) = palette_format(name)
    {
        match palette::parse(bytes, format) {
            Ok(colors) => {
                p.kind = MediaKind::Palette;
                p.grade = SupportGrade::Transform;
                p.meta = serde_json::json!({ "schema_version": 1, "colors": colors.len() });
            }
            Err(e) => p.error = Some(e),
        }
        return p;
    }
    if !found.is_some_and(|(format, _)| DECODABLE.contains(&format)) {
        p.error = Some(AppError::new(ErrorCode::FormatUnsupported).with_detail(&p.format));
        return p;
    }
    match decode(bytes, limits) {
        Ok(Decoded {
            image,
            source_color,
            has_icc,
            issues,
            parts,
        }) => {
            p.grade = SupportGrade::Transform;
            p.width = Some(image.width());
            p.height = Some(image.height());
            p.meta = serde_json::json!({
                "schema_version": 1,
                "source_color": source_color,
                "icc_profile": has_icc,
                // 프레임으로 펼칠 수 있는가. 움직이는 WebP는 첫 장면만 쓴다.
                "animated": matches!(p.format.as_str(), "gif" | "png") && is_animated(bytes)
                    || parts["frames"].as_u64().is_some_and(|n| n > 1),
                "has_transparency": image.pixels().any(|px| px.0[3] < 255),
            });
            if let (Some(meta), serde_json::Value::Object(parts)) = (p.meta.as_object_mut(), parts)
            {
                meta.extend(parts);
            }
            p.warnings.extend(issues);
        }
        Err(e) => p.error = Some(e),
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::tests::png;
    use image::RgbaImage;

    fn warnings(p: &Probe) -> Vec<ErrorCode> {
        p.warnings.iter().map(|w| w.code).collect()
    }

    #[test]
    fn every_decodable_format_can_be_shown() {
        let drawn: Vec<_> = DECODABLE.iter().filter(|f| mime(f).is_none()).collect();
        assert_eq!(drawn, [&"aseprite", &"psd", &"svg"], "PNG로 바꿔 보여 준다");
    }

    #[test]
    fn tc_m02_01_png_named_jpg() {
        let p = probe(&png(&RgbaImage::new(3, 5)), "원화.JPG", &Limits::default());
        assert_eq!(
            (p.format.as_str(), p.kind, p.grade),
            ("png", MediaKind::Image, SupportGrade::Transform)
        );
        assert_eq!((p.width, p.height), (Some(3), Some(5)));
        assert_eq!(warnings(&p), [ErrorCode::SignatureMismatch]);
        assert!(p.error.is_none());
    }

    #[test]
    fn jpeg_extension_aliases_match() {
        let mut jpg = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut jpg)
            .encode(&[9; 12], 2, 2, image::ExtendedColorType::Rgb8)
            .unwrap();
        for name in ["a.jpg", "a.jpeg", "a.JPE", "a.jfif"] {
            assert!(
                probe(&jpg, name, &Limits::default()).warnings.is_empty(),
                "{name}"
            );
        }
    }

    #[test]
    fn tc_m02_04_each_broken_file_has_its_own_code() {
        let full = png(&RgbaImage::new(40, 40));
        let cases: [(&[u8], &str, ErrorCode); 4] = [
            (
                &full[..full.len() - 20],
                "절단.png",
                ErrorCode::FileTruncated,
            ),
            (b"", "빈.png", ErrorCode::FileEmpty),
            (b"8BPS\0\x01rest", "그림.psd", ErrorCode::FileTruncated),
            (b"what is this", "메모.xyz", ErrorCode::FormatUnsupported),
        ];
        for (bytes, name, code) in cases {
            let p = probe(bytes, name, &Limits::default());
            assert_eq!(p.error.unwrap().code, code, "{name}");
            assert_eq!(p.grade, SupportGrade::Store, "{name}");
        }
    }

    #[test]
    fn tc_m16_03_sounds_are_told_apart_by_content() {
        let tone =
            |name: &str| std::fs::read(format!("../../tests/fixtures/audio/{name}")).unwrap();
        let found = |bytes: &[u8], name: &str| {
            let p = probe(
                &bytes[..bytes.len().min(HEADER_BYTES)],
                name,
                &Limits::default(),
            );
            (p.format.clone(), p.kind, warnings(&p).len())
        };
        let audio = |format: &str| (format.to_owned(), MediaKind::Audio, 0);
        for name in ["tone.wav", "tone.mp3", "tone.m4a"] {
            assert_eq!(found(&tone(name), name), audio(&name[5..]));
        }
        // 태그가 없는 MP3는 소리 조각의 머리로 알아본다.
        let bare = [0xFF, 0xFB, 0x90, 0x64, 0, 0, 0, 0];
        assert_eq!(found(&bare, "소리.mp3"), audio("mp3"));
        for (bad, why) in [
            ([0xFF, 0xFE, b'a', 0], "UTF-16 글"),
            ([0xFF, 0xFB, 0xF0, 0], "없는 비트레이트"),
            ([0xFF, 0xF1, 0x50, 0x80], "AAC"),
        ] {
            assert_ne!(found(&bad, "소리.xyz").1, MediaKind::Audio, "{why}");
        }
        // 어떤 프로그램은 소리만 든 파일에도 영상과 같은 이름표를 붙인다.
        let plain = b"\0\0\0\x20ftypisom\0\0\x02\0";
        assert_eq!(found(plain, "소리.m4a"), audio("m4a"));
        assert_eq!(found(plain, "영상.mp4").0, "mp4");
    }

    #[test]
    fn known_but_unsupported_formats_are_named() {
        let name = |b: &[u8], n: &str| probe(b, n, &Limits::default()).format;
        assert_eq!(name(b"glTF\x02\0\0\0", "모델.glb"), "glb");
        let vrm = probe(b"glTF\x02\0\0\0", "아바타.vrm", &Limits::default());
        assert_eq!((vrm.format.as_str(), warnings(&vrm)), ("glb", vec![]));
        assert_eq!(name(b"RIFF\0\0\0\0WAVEfmt ", "소리.wav"), "wav");
        assert_eq!(name(b"; FBX 7.4.0 project file", "모델.bin"), "fbx");
        assert_eq!(name(b"plain", "이름없음"), "bin");
        assert_eq!(name(b"plain", "a.이상한 확장자"), "bin");
    }

    #[test]
    fn text_models_are_told_apart_from_other_files() {
        let kind = |b: &[u8], n: &str| probe(b, n, &Limits::default()).kind;
        assert_eq!(kind(b" {\"asset\":{}}", "a.gltf"), MediaKind::Model);
        assert_eq!(kind(b"# cube\nv 0 0 0\n", "a.OBJ"), MediaKind::Model);
        assert_eq!(kind(b"\x64\x86\x02\0", "main.obj"), MediaKind::Other);
        assert_eq!(kind(b"{}", "a.json"), MediaKind::Other);
        assert_eq!(kind(b"hello", "a.gltf"), MediaKind::Other);
    }

    #[test]
    fn palettes_are_recognised_by_content() {
        let p = probe(b"ff0000\n00ff00\n", "야구.hex", &Limits::default());
        assert_eq!(
            (p.kind, p.grade),
            (MediaKind::Palette, SupportGrade::Transform)
        );
        assert_eq!(p.meta["colors"], 2);
        let p = probe(b"not a palette", "야구.hex", &Limits::default());
        assert_eq!(p.error.unwrap().code, ErrorCode::PaletteInvalid);
        assert!(needs_full_read(b"ff0000", "야구.hex") && !needs_full_read(b"glTF", "a.hex"));
    }

    #[test]
    fn executables_are_flagged() {
        let p = probe(b"MZ\x90\0", "그림.png", &Limits::default());
        assert_eq!(p.format, "exe");
        assert!(warnings(&p).contains(&ErrorCode::ExecutableFile));
        assert!(p.error.is_some());
    }
}
