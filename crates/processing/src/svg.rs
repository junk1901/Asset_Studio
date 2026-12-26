//! SVG를 픽셀로 그린다. 파일 밖의 것은 읽지 않고, 그리지 못한 것은 이름을 모아 알린다.

use std::sync::{Arc, Mutex, PoisonError};

use image::RgbaImage;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{ImageHrefResolver, ImageKind, Options, Resolvers, Tree, roxmltree},
};
use studio_core::{AppError, ErrorCode, Result};

use crate::{
    Limits,
    decode::{Decoded, decode, encode_png, guard},
};

/// ASE를 뺀 다른 그림 형식은 모두 `<`가 아닌 글자로 시작한다.
pub(crate) fn looks_like(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    bytes.trim_ascii_start().starts_with(b"<")
}

/// 따옴표를 뗀 주소가 이 파일 안을 가리키는가.
fn inside(address: &str) -> bool {
    let address = address.trim().trim_matches(['"', '\'']).trim();
    address.is_empty() || address.starts_with('#') || address.starts_with("data:")
}

/// CSS나 속성값에 적힌 바깥 주소.
fn css_links(text: &str) -> impl Iterator<Item = &str> {
    let urls = text
        .split("url(")
        .skip(1)
        .filter_map(|rest| rest.split(')').next());
    let imports = text
        .split("@import")
        .skip(1)
        .filter_map(|rest| rest.split(';').next())
        .filter(|rest| !rest.contains("url("));
    urls.chain(imports).filter(|a| !inside(a))
}

/// 그림에 나오지 않는 것들의 이름.
fn left_out(doc: &roxmltree::Document<'_>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |name: &str| {
        let name: String = name.trim().chars().take(80).collect();
        if !out.contains(&name) {
            out.push(name);
        }
    };
    for node in doc.descendants() {
        if node.pi().is_some_and(|pi| pi.target == "xml-stylesheet") {
            add("바깥 스타일");
        }
        let tag = node.tag_name().name();
        match tag {
            "text" => add("글자(윤곽선으로 바꿔 저장해 주세요)"),
            "script" => add("스크립트"),
            "foreignObject" => add("HTML"),
            "style" => css_links(node.text().unwrap_or_default()).for_each(&mut add),
            _ if tag.starts_with("animate") => add("움직임"),
            _ => {}
        }
        for a in node.attributes() {
            if a.name() == "href" && tag != "a" && !inside(a.value()) {
                add(a.value());
            }
            css_links(a.value()).for_each(&mut add);
        }
    }
    out
}

/// 그림과, 그리지 못한 것들.
fn open(bytes: &[u8], limits: &Limits) -> Result<(Tree, Vec<String>)> {
    let broken =
        |e: &dyn ToString| AppError::new(ErrorCode::FileTruncated).with_detail(e.to_string());
    let text = std::str::from_utf8(bytes).map_err(|_| {
        AppError::new(ErrorCode::FormatUnsupported).with_detail("UTF-8로 저장한 SVG만 읽습니다")
    })?;
    let rules = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, rules).map_err(|e| broken(&e))?;
    if doc.root_element().tag_name().name() != "svg" {
        return Err(AppError::new(ErrorCode::FormatUnsupported).with_detail("SVG가 아닌 XML"));
    }
    let mut ignored = left_out(&doc);
    let failed = Mutex::new(false);
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            // 안에 든 그림도 같은 상한으로 연다.
            resolve_data: Box::new(|_, data, _, _| {
                let png = decode(&data, limits).and_then(|d| encode_png(&d.image));
                if png.is_err() {
                    *failed.lock().unwrap_or_else(PoisonError::into_inner) = true;
                }
                Some(ImageKind::PNG(Arc::new(png.ok()?)))
            }),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = Tree::from_xmltree(&doc, &Options::default(), &resolvers).map_err(|e| broken(&e))?;
    drop(resolvers);
    if failed.into_inner().unwrap_or_else(PoisonError::into_inner) {
        ignored.push("안에 든 그림".to_owned());
    }
    Ok((tree, ignored))
}

/// 긴 변이 `side`픽셀일 때의 크기. `side`가 없으면 파일에 적힌 크기다.
fn target(tree: &Tree, side: Option<u32>) -> (u32, u32) {
    let size = tree.size();
    let long = size.width().max(size.height());
    let scale = side.map_or(1.0, |s| s as f32 / long);
    let px = |v: f32| ((v * scale).round() as u32).max(1);
    (px(size.width()), px(size.height()))
}

fn draw(tree: &Tree, side: Option<u32>, limits: &Limits) -> Result<RgbaImage> {
    let (w, h) = target(tree, side);
    let too_big = || AppError::new(ErrorCode::LimitExceeded).with_detail(format!("{w}×{h}픽셀"));
    if w > limits.max_side || h > limits.max_side || u64::from(w) * u64::from(h) > limits.max_pixels
    {
        return Err(too_big());
    }
    let mut map = Pixmap::new(w, h).ok_or_else(too_big)?;
    let size = tree.size();
    let fit = Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    resvg::render(tree, fit, &mut map.as_mut());
    let mut out = RgbaImage::new(w, h);
    for (to, from) in out.pixels_mut().zip(map.pixels()) {
        let c = from.demultiply();
        to.0 = [c.red(), c.green(), c.blue(), c.alpha()];
    }
    Ok(out)
}

pub(crate) fn natural_size(bytes: &[u8], limits: &Limits) -> Result<(u32, u32)> {
    Ok(target(&open(bytes, limits)?.0, None))
}

/// 파일에 적힌 크기로 그린다.
pub(crate) fn svg(bytes: &[u8], limits: &Limits) -> Result<Decoded> {
    let (tree, ignored) = open(bytes, limits)?;
    let issues = if ignored.is_empty() {
        vec![]
    } else {
        vec![AppError::new(ErrorCode::PartlySupported).with_detail(ignored.join(", "))]
    };
    Ok(Decoded {
        image: draw(&tree, None, limits)?,
        source_color: "벡터".to_owned(),
        has_icc: false,
        issues,
        parts: serde_json::json!({}),
    })
}

/// 긴 변이 `side`픽셀인 그림으로 그린다.
pub fn rasterize(bytes: &[u8], side: u32, limits: &Limits) -> Result<RgbaImage> {
    guard(ErrorCode::DecoderPanic, || {
        if !looks_like(bytes) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail("SVG가 아닙니다"));
        }
        draw(&open(bytes, limits)?.0, Some(side), limits)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rgba, decode::tests::png, probe, probe::needs_full_read};

    const BLUE: Rgba<u8> = Rgba([0, 0, 255, 255]);

    fn wrap(inner: &str) -> String {
        format!(
            r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="8" height="4"><rect width="4" height="4" fill="#00f"/>{inner}</svg>"##
        )
    }

    fn warned(svg: &str) -> Vec<String> {
        let p = probe(svg.as_bytes(), "a.svg", &Limits::default());
        assert_eq!(p.error, None, "{svg}");
        p.warnings
            .iter()
            .map(|w| {
                assert_eq!(w.code, ErrorCode::PartlySupported);
                w.detail.clone().unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn tc_m02_08_svg_is_drawn_at_its_own_or_a_chosen_size() {
        let limits = Limits::default();
        let svg = wrap("");
        assert!(needs_full_read(&svg.as_bytes()[..64], "로고.svg"));
        let p = probe(svg.as_bytes(), "로고.svg", &limits);
        assert_eq!(
            (p.format.as_str(), p.width, p.height),
            ("svg", Some(8), Some(4))
        );
        assert_eq!((p.warnings.len(), p.error), (0, None));
        assert_eq!(p.meta["has_transparency"], true);

        let image = rasterize(svg.as_bytes(), 100, &limits).unwrap();
        assert_eq!(image.dimensions(), (100, 50));
        assert_eq!(*image.get_pixel(49, 25), BLUE);
        assert_eq!(image.get_pixel(50, 25).0, [0; 4]);
        let e = rasterize(svg.as_bytes(), 40_000, &limits).unwrap_err();
        assert_eq!(e.code, ErrorCode::LimitExceeded);
        assert!(rasterize(&png(&image), 100, &limits).is_err());
    }

    #[test]
    fn tc_m05_05_outside_files_are_never_read() {
        // 정말 있는 그림을 가리켜도 읽지 않는다.
        let folder = std::env::temp_dir().join(format!("svg-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let real = folder.join("비밀.png");
        std::fs::write(
            &real,
            png(&RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255]))),
        )
        .unwrap();
        let real = real.to_string_lossy().replace('\\', "/");
        let blank = decode(wrap("").as_bytes(), &Limits::default())
            .unwrap()
            .image;
        for address in [
            &*real,
            &format!("file:///{real}"),
            "http://127.0.0.1:9/a.png",
            "a.png",
        ] {
            for name in ["href", "xlink:href"] {
                let svg = wrap(&format!(
                    r#"<image {name}="{address}" x="4" width="4" height="4"/>"#
                ));
                assert_eq!(warned(&svg).len(), 1);
                assert!(warned(&svg)[0].contains(address), "{address}");
                let image = decode(svg.as_bytes(), &Limits::default()).unwrap().image;
                assert_eq!(image, blank, "{address}");
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
        for (inner, want) in [
            (
                "<style>@import 'http://a.b/c.css'; .a{}</style>",
                "a.b/c.css",
            ),
            (
                r#"<rect style="fill:url(http://a.b/c.svg#d)" width="1" height="1"/>"#,
                "a.b/c.svg",
            ),
            (r#"<use href="other.svg#x"/>"#, "other.svg"),
            ("<script>alert(1)</script>", "스크립트"),
            ("<text>안녕</text>", "글자"),
        ] {
            assert!(warned(&wrap(inner))[0].contains(want), "{inner}");
        }
        assert!(warned(&wrap(r#"<a href="http://a.b"><path d="M0 0h1v1z"/></a>"#)).is_empty());
    }

    #[test]
    fn pictures_inside_the_file_are_drawn() {
        let svg = |bytes: &[u8]| {
            let data: String = bytes.iter().map(|b| format!("%{b:02X}")).collect();
            wrap(&format!(
                r#"<image href="data:image/png,{data}" x="4" width="4" height="4"/>"#
            ))
        };
        let green = Rgba([0, 200, 0, 255]);
        let dot = svg(&png(&RgbaImage::from_pixel(4, 4, green)));
        assert!(warned(&dot).is_empty());
        let image = decode(dot.as_bytes(), &Limits::default()).unwrap().image;
        assert_eq!(*image.get_pixel(6, 2), green);
        assert!(warned(&svg(b"AAAA"))[0].contains("안에 든 그림"));
    }

    #[test]
    fn other_xml_and_broken_files_are_refused() {
        for (text, code) in [
            ("<html><body/></html>", ErrorCode::FormatUnsupported),
            (
                "<svg xmlns='http://www.w3.org/2000/svg'><rect",
                ErrorCode::FileTruncated,
            ),
        ] {
            let p = probe(text.as_bytes(), "a.svg", &Limits::default());
            assert_eq!(p.error.unwrap().code, code);
        }
        // 이름 안에 이름을 거듭 넣어 부풀리는 파일
        let mut dtd = String::from("<!DOCTYPE svg [<!ENTITY a0 \"aaaaaaaaaa\">");
        for i in 1..20 {
            let body = format!("&a{};", i - 1).repeat(10);
            dtd += &format!("<!ENTITY a{i} \"{body}\">");
        }
        let bomb =
            format!("{dtd}]><svg xmlns='http://www.w3.org/2000/svg'><desc>&a19;</desc></svg>");
        assert!(decode(bomb.as_bytes(), &Limits::default()).is_err());
    }
}
