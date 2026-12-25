use std::collections::HashMap;

use image::RgbaImage;
use studio_core::{
    AppError, Cancel, ErrorCode, Recipe, Result,
    palette::Color,
    recipe::{Fit, Op},
};

use crate::pixel;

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
        Op::CropTrim(_) => {
            pixel::trim(im)
                .ok_or_else(|| {
                    AppError::new(ErrorCode::InvalidInput)
                        .with_detail("보이는 픽셀이 없습니다. 투명도 임계값을 낮춰 보세요")
                })?
                .0
        }
        Op::PixelResize(p) => match p.fit {
            Fit::Contain => pixel::resize_contain(im, p.width, p.height, p.align)?,
            Fit::Stretch => pixel::resize_nearest(im, p.width, p.height)?,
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
    use studio_core::StylePreset;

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
