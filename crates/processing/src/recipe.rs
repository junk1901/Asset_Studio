use std::collections::HashMap;

use image::RgbaImage;
use studio_core::{
    AppError, Cancel, ErrorCode, Recipe, Result,
    palette::Color,
    recipe::{Fit, Op},
};

use crate::{pixel, snap::pixel_snap};

/// 레시피를 순서대로 실행한다. 같은 입력이면 항상 같은 결과가 나온다.
pub fn run_recipe(
    recipe: &Recipe,
    input: &RgbaImage,
    palettes: &HashMap<String, Vec<Color>>,
    cancel: &Cancel,
) -> Result<RgbaImage> {
    recipe.validate()?;
    let mut im = input.clone();
    for node in &recipe.nodes {
        cancel.check()?;
        im = run_op(&node.op, &im, palettes)?;
    }
    Ok(im)
}

/// 처리 하나를 실행한다.
pub fn run_op(
    op: &Op,
    im: &RgbaImage,
    palettes: &HashMap<String, Vec<Color>>,
) -> Result<RgbaImage> {
    Ok(match op {
        Op::AlphaClean(p) => pixel::clean_alpha(im, p.threshold, p.mode),
        Op::PixelSnap(p) => pixel_snap(im, p.cell)?,
        Op::CropTrim(_) => {
            pixel::trim(im)
                .ok_or_else(|| {
                    AppError::new(ErrorCode::InvalidInput)
                        .with_detail("보이는 픽셀이 없습니다. 투명도 임계값을 낮춰 보세요")
                })?
                .0
        }
        Op::PixelResize(p) => match p.fit {
            Fit::Contain => pixel::resize_contain(im, p.width, p.height, p.align, p.method)?,
            Fit::Stretch => pixel::resize(im, p.width, p.height, p.method)?,
            Fit::Original if im.width() <= p.width && im.height() <= p.height => {
                pixel::place(im, p.width, p.height, p.align)?
            }
            Fit::Original => pixel::resize_contain(im, p.width, p.height, p.align, p.method)?,
        },
        Op::Pad(p) => pixel::pad(im, p.left, p.top, p.right, p.bottom)?,
        Op::PaletteMap(p) => {
            let palette = palettes.get(&p.palette_revision_id).ok_or_else(|| {
                AppError::new(ErrorCode::NotFound).with_detail(&p.palette_revision_id)
            })?;
            pixel::palette_map(im, palette)?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::check_image;
    use image::Rgba;
    use studio_core::{ScaleMethod, StylePreset, recipe::PixelSnap};

    /// 기본 레시피의 결과는 그 프리셋의 검사를 통과해야 한다.
    #[test]
    fn preset_recipe_output_passes_its_own_checks() {
        let input = RgbaImage::from_fn(300, 500, |x, y| {
            let inside = (x as i32 - 150).pow(2) / 4 + (y as i32 - 250).pow(2) / 16 < 2500;
            Rgba([
                (x % 256) as u8,
                (y % 256) as u8,
                90,
                if inside { 200 } else { 60 },
            ])
        });
        let colors = vec![[0, 0, 0], [200, 30, 40], [240, 240, 230], [40, 60, 160]];
        let palettes = HashMap::from([("pal".to_owned(), colors.clone())]);
        for (dot, anchor) in [(1, (64, 116)), (4, (64, 116)), (2, (40, 128)), (1, (0, 0))] {
            let mut p = StylePreset {
                palette_revision_id: Some("pal".into()),
                pixel_size: dot,
                ..Default::default()
            };
            (p.anchor.x, p.anchor.y) = anchor;
            p.validate().unwrap();
            let out = run_recipe(
                &Recipe::from_preset("p", &p),
                &input,
                &palettes,
                &Cancel::default(),
            )
            .unwrap();
            assert_eq!(check_image(&out, &p, Some(&colors)), [], "{dot} {anchor:?}");
            if anchor.1 == 116 {
                let bottom = out
                    .enumerate_pixels()
                    .filter(|(.., p)| p.0[3] > 0)
                    .map(|(_, y, _)| y)
                    .max();
                assert_eq!(bottom, Some(115), "발이 기준점 바로 위에 있어야 한다");
            }
        }
    }

    /// 가짜 도트를 실제 크기로 되돌린 뒤에는 다시 늘리거나 줄이지 않는다.
    #[test]
    fn snapped_pixels_are_placed_without_scaling() {
        let small = RgbaImage::from_fn(20, 30, |x, y| {
            let n = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761);
            Rgba([(n >> 8) as u8, (n >> 16) as u8, (n >> 24) as u8, 255])
        });
        let big = pixel::resize_nearest(&small, 160, 240).unwrap();
        let mut recipe = Recipe::from_preset("p", &StylePreset::default());
        recipe.nodes[0].op = Op::PixelSnap(PixelSnap { cell: None });
        for n in &mut recipe.nodes {
            if let Op::PixelResize(p) = &mut n.op {
                p.fit = Fit::Original;
            }
        }
        let run =
            |im: &RgbaImage| run_recipe(&recipe, im, &HashMap::new(), &Cancel::default()).unwrap();
        let out = run(&big);
        assert_eq!(out.dimensions(), (128, 128));
        assert!(pixel::trim(&out).unwrap().0 == small);
        // 칸이 규격보다 많으면 비율을 지켜 줄인다.
        let wide = RgbaImage::from_fn(200, 100, |x, y| *small.get_pixel(x % 20, y % 30));
        let big = pixel::resize_nearest(&wide, 800, 400).unwrap();
        assert_eq!(pixel::trim(&run(&big)).unwrap().0.dimensions(), (128, 64));
    }

    #[test]
    fn contrast_is_used_only_when_shrinking() {
        let im = RgbaImage::from_fn(200, 200, |x, y| {
            Rgba([if x % 9 < 2 { 10 } else { 220 }, (y / 2) as u8, 120, 255])
        });
        let run = |method, dot| {
            let mut preset = StylePreset {
                pixel_size: dot,
                ..Default::default()
            };
            preset.scale.method = method;
            let recipe = Recipe::from_preset("p", &preset);
            run_recipe(&recipe, &im, &HashMap::new(), &Cancel::default()).unwrap()
        };
        let made = run(ScaleMethod::Contrast, 1);
        assert!(made != run(ScaleMethod::Nearest, 1));
        // 도트를 키우는 마지막 단계는 픽셀을 그대로 반복한다.
        let dots = run(ScaleMethod::Contrast, 4);
        assert!(
            dots.enumerate_pixels()
                .all(|(x, y, p)| p == dots.get_pixel(x / 4 * 4, y / 4 * 4))
        );
    }

    #[test]
    fn cancel_and_invisible_input() {
        let recipe = Recipe::from_preset("p", &StylePreset::default());
        let none = HashMap::new();
        let cancel = Cancel::default();
        let e = run_recipe(&recipe, &RgbaImage::new(4, 4), &none, &cancel).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        cancel.cancel();
        let e = run_recipe(&recipe, &RgbaImage::new(4, 4), &none, &cancel).unwrap_err();
        assert_eq!(e.code, ErrorCode::Cancelled);
    }
}
