//! 결과물이 프리셋 규격에 맞는지 검사한다.

use std::collections::HashSet;

use image::RgbaImage;
use serde_json::{Value, json};
use studio_core::{AlphaMode, Finding, Severity, StylePreset};

fn finding(rule: &str, severity: Severity, message: &str, evidence: Value) -> Finding {
    Finding {
        rule_id: rule.into(),
        rule_version: 1,
        severity,
        message: message.into(),
        evidence,
    }
}

/// `bad`에 해당하는 픽셀 수와 첫 위치.
fn count(im: &RgbaImage, bad: impl Fn(u32, u32, [u8; 4]) -> bool) -> Option<(usize, [u32; 2])> {
    let mut hits = im.enumerate_pixels().filter(|(x, y, p)| bad(*x, *y, p.0));
    let (x, y, _) = hits.next()?;
    Some((1 + hits.count(), [x, y]))
}

pub fn check_image(
    im: &RgbaImage,
    preset: &StylePreset,
    palette: Option<&[[u8; 3]]>,
) -> Vec<Finding> {
    let mut found = vec![];
    let (want, actual) = ((preset.canvas.width, preset.canvas.height), im.dimensions());
    if want != actual {
        found.push(finding(
            "size.canvas",
            Severity::Error,
            "그림 크기가 프로젝트 규격과 다릅니다",
            json!({ "expected": want, "actual": actual }),
        ));
    }
    if im.pixels().all(|p| p.0[3] == 0) {
        found.push(finding(
            "image.empty",
            Severity::Error,
            "보이는 픽셀이 없습니다",
            json!({}),
        ));
        return found;
    }
    if preset.alpha.mode == AlphaMode::Binary
        && let Some((n, first)) = count(im, |_, _, p| !matches!(p[3], 0 | 255))
    {
        found.push(finding(
            "alpha.partial",
            Severity::Error,
            "반투명 픽셀이 있습니다",
            json!({ "count": n, "first": first }),
        ));
    }
    if let Some((n, first)) = count(im, |_, _, p| p[3] == 0 && p != [0; 4]) {
        found.push(finding(
            "alpha.hidden_color",
            Severity::Warn,
            "투명한 픽셀에 색이 남아 있습니다",
            json!({ "count": n, "first": first }),
        ));
    }
    if let Some(palette) = palette {
        let allowed: HashSet<_> = palette.iter().copied().collect();
        if let Some((n, first)) = count(im, |_, _, p| {
            p[3] > 0 && !allowed.contains(&[p[0], p[1], p[2]])
        }) {
            let [r, g, b, _] = im.get_pixel(first[0], first[1]).0;
            found.push(finding(
                "palette.outside",
                Severity::Error,
                "팔레트에 없는 색이 있습니다",
                json!({ "count": n, "first": first, "color": format!("#{r:02x}{g:02x}{b:02x}") }),
            ));
        }
    }
    let dot = preset.pixel_size;
    if dot > 1
        && want == actual
        && let Some((n, first)) = count(im, |x, y, p| im.get_pixel(x - x % dot, y - y % dot).0 != p)
    {
        found.push(finding(
            "grid.pixel_size",
            Severity::Error,
            "도트 격자에 맞지 않는 픽셀이 있습니다",
            json!({ "count": n, "first": [first[0] - first[0] % dot, first[1] - first[1] % dot] }),
        ));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use studio_core::Severity;

    fn small() -> StylePreset {
        let mut p = StylePreset::default();
        (p.canvas.width, p.canvas.height, p.anchor.x, p.anchor.y) = (4, 4, 2, 4);
        p.validate().unwrap();
        p
    }

    fn good() -> RgbaImage {
        RgbaImage::from_fn(4, 4, |x, _| {
            if x == 0 {
                Rgba([0; 4])
            } else {
                Rgba([255, 0, 0, 255])
            }
        })
    }

    const RED: &[[u8; 3]] = &[[255, 0, 0]];

    fn rules(im: &RgbaImage, p: &StylePreset) -> Vec<(String, Severity)> {
        check_image(im, p, Some(RED))
            .into_iter()
            .map(|f| (f.rule_id, f.severity))
            .collect()
    }

    #[test]
    fn good_image_has_no_findings() {
        assert!(rules(&good(), &small()).is_empty());
    }

    #[test]
    fn tc_m20_01_each_violation_has_rule_and_position() {
        let cases: [(&str, Severity, RgbaImage, serde_json::Value); 5] = [
            (
                "size.canvas",
                Severity::Error,
                RgbaImage::from_pixel(5, 4, Rgba([255, 0, 0, 255])),
                json!({"expected": [4, 4], "actual": [5, 4]}),
            ),
            (
                "image.empty",
                Severity::Error,
                RgbaImage::new(4, 4),
                json!({}),
            ),
            (
                "alpha.partial",
                Severity::Error,
                with(2, 1, [255, 0, 0, 99]),
                json!({"count": 1, "first": [2, 1]}),
            ),
            (
                "palette.outside",
                Severity::Error,
                with(3, 2, [9, 9, 9, 255]),
                json!({"count": 1, "first": [3, 2], "color": "#090909"}),
            ),
            (
                "alpha.hidden_color",
                Severity::Warn,
                with(0, 3, [1, 0, 0, 0]),
                json!({"count": 1, "first": [0, 3]}),
            ),
        ];
        for (rule, severity, im, evidence) in cases {
            let found = check_image(&im, &small(), Some(RED));
            assert_eq!(found.len(), 1, "{rule}: {found:?}");
            assert_eq!(
                (found[0].rule_id.as_str(), found[0].severity),
                (rule, severity)
            );
            assert_eq!(found[0].evidence, evidence, "{rule}");
        }
    }

    fn with(x: u32, y: u32, color: [u8; 4]) -> RgbaImage {
        let mut im = good();
        im.put_pixel(x, y, Rgba(color));
        im
    }

    #[test]
    fn dots_must_fill_their_grid_cell() {
        let mut p = small();
        p.pixel_size = 2;
        let blocks = RgbaImage::from_fn(4, 4, |x, _| {
            if x < 2 {
                Rgba([0; 4])
            } else {
                Rgba([255, 0, 0, 255])
            }
        });
        assert!(rules(&blocks, &p).is_empty());
        let found = check_image(&good(), &p, Some(RED));
        assert_eq!(
            (found[0].rule_id.as_str(), &found[0].evidence["first"]),
            ("grid.pixel_size", &json!([0, 0]))
        );
    }

    #[test]
    fn partial_alpha_is_allowed_when_preset_keeps_it() {
        let mut p = small();
        p.alpha.mode = AlphaMode::Keep;
        assert!(rules(&with(2, 1, [255, 0, 0, 99]), &p).is_empty());
    }
}
