use std::collections::HashMap;

use image::RgbaImage;
use rayon::prelude::*;
use studio_core::{
    AppError, Cancel, ErrorCode, Recipe, Rect, Result,
    palette::Color,
    recipe::{Fit, Node, Op, PixelResize},
};

use crate::{finish, pixel, snap::pixel_snap};

/// 레시피를 순서대로 실행한다. 같은 입력이면 항상 같은 결과가 나온다.
pub fn run_recipe(
    recipe: &Recipe,
    input: &RgbaImage,
    palettes: &HashMap<String, Vec<Color>>,
    cancel: &Cancel,
) -> Result<RgbaImage> {
    let mut made = run_frames(recipe, vec![input.clone()], palettes, cancel)?;
    Ok(made.remove(0))
}

/// 한 동작의 프레임을 모두 같은 방식으로 처리한다. 프레임마다 다르게 자르면 그림이 떨리므로 모든
/// 프레임이 들어가는 자리로 함께 자른다.
pub fn run_frames(
    recipe: &Recipe,
    mut frames: Vec<RgbaImage>,
    palettes: &HashMap<String, Vec<Color>>,
    cancel: &Cancel,
) -> Result<Vec<RgbaImage>> {
    recipe.validate()?;
    for (i, node) in recipe.nodes.iter().enumerate() {
        cancel.check()?;
        let mut op = node.op.clone();
        let mut together = None;
        match &mut op {
            Op::CropTrim(_) if frames.len() > 1 => together = shared_bounds(&frames)?,
            Op::Stabilize(p) => {
                same_size(&frames)?;
                finish::stabilize(&mut frames, p.tolerance);
                continue;
            }
            // 프레임마다 다른 색을 고르면 선이 깜빡인다.
            Op::Outline(p) if p.color.is_none() => p.color = finish::darkest(&frames),
            _ => {}
        }
        let colors = palette_after(&recipe.nodes[i + 1..], palettes);
        frames = frames
            .par_iter()
            .map(|im| {
                cancel.check()?;
                match (&op, together) {
                    (_, Some(rect)) => pixel::crop(im, rect),
                    (Op::PixelResize(p), None) => scale(p, im, colors),
                    _ => run_op(&op, im, palettes),
                }
            })
            .collect::<Result<_>>()?;
    }
    Ok(frames)
}

/// 뒤에서 맞출 팔레트. 색을 섞어 찍을 때는 섞기 전의 색이 필요하므로 알려 주지 않는다.
fn palette_after<'a>(nodes: &[Node], palettes: &'a HashMap<String, Vec<Color>>) -> &'a [Color] {
    let map = nodes.iter().find_map(|n| match &n.op {
        Op::PaletteMap(p) => Some(p),
        _ => None,
    });
    map.filter(|p| p.dither == 0)
        .and_then(|p| palettes.get(&p.palette_revision_id))
        .map_or(&[], Vec::as_slice)
}

fn scale(p: &PixelResize, im: &RgbaImage, palette: &[Color]) -> Result<RgbaImage> {
    let fits = im.width() <= p.width && im.height() <= p.height;
    match p.fit {
        Fit::Stretch => pixel::resize(im, p.width, p.height, p.method, palette),
        Fit::Original if fits => pixel::place(im, p.width, p.height, p.align),
        Fit::Contain | Fit::Original => {
            pixel::resize_contain(im, p.width, p.height, p.align, p.method, palette)
        }
    }
}

fn same_size(frames: &[RgbaImage]) -> Result<()> {
    if frames
        .iter()
        .any(|f| f.dimensions() != frames[0].dimensions())
    {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("프레임의 크기가 서로 달라 함께 변환할 수 없습니다"));
    }
    Ok(())
}

/// 어느 프레임에서든 보이는 픽셀을 모두 담는 자리.
fn shared_bounds(frames: &[RgbaImage]) -> Result<Option<Rect>> {
    same_size(frames)?;
    let all = frames.iter().filter_map(|f| pixel::trim(f).map(|t| t.1));
    Ok(all.reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect {
            x,
            y,
            w: (a.x + a.w).max(b.x + b.w) - x,
            h: (a.y + a.h).max(b.y + b.h) - y,
        }
    }))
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
        Op::PixelResize(p) => scale(p, im, &[])?,
        Op::Pad(p) => pixel::pad(im, p.left, p.top, p.right, p.bottom)?,
        Op::PaletteMap(p) => {
            let palette = palettes.get(&p.palette_revision_id).ok_or_else(|| {
                AppError::new(ErrorCode::NotFound).with_detail(&p.palette_revision_id)
            })?;
            if p.dither > 0 {
                finish::dither(im, palette, p.dither)?
            } else {
                pixel::palette_map(im, palette)?
            }
        }
        // 한 장에는 비교할 앞 프레임이 없다.
        Op::Stabilize(_) => im.clone(),
        Op::Despeckle(_) => finish::despeckle(im),
        Op::Outline(p) => match p.color.or_else(|| finish::darkest([im])) {
            Some(color) => finish::outline(im, color),
            None => im.clone(),
        },
        Op::SheetPack(_)
        | Op::SheetSplit(_)
        | Op::SheetUnfold(_)
        | Op::SheetAseprite(_)
        | Op::SvgRaster(_)
        | Op::BackgroundRemove(_)
        | Op::DepthEstimate(_)
        | Op::NormalFromDepth(_)
        | Op::ReferenceAlign(_)
        | Op::OggEncode(_)
        | Op::VideoFrame(_)
        | Op::ModelNormalize(_)
        | Op::ModelRender(_) => {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(
                "시트, 배경 제거, 깊이, 소리, 영상, 3D 모델은 다른 처리와 함께 할 수 없습니다",
            ));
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
    fn other_methods_are_used_only_when_shrinking() {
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
        for method in [
            ScaleMethod::Mode,
            ScaleMethod::Superpixel,
            ScaleMethod::Contrast,
        ] {
            let made = run(method, 1);
            assert!(made != run(ScaleMethod::Nearest, 1));
            // 도트를 키우는 마지막 단계는 픽셀을 그대로 반복한다.
            let dots = run(method, 4);
            assert!(
                dots.enumerate_pixels()
                    .all(|(x, y, p)| p == dots.get_pixel(x / 4 * 4, y / 4 * 4))
            );
        }
    }

    #[test]
    fn superpixel_knows_the_palette_that_follows() {
        let im = RgbaImage::from_fn(200, 200, |x, y| {
            Rgba([(x + y) as u8 / 2, (y / 2) as u8, 120, 255])
        });
        let palette = vec![[20, 10, 120], [90, 90, 120], [180, 40, 130]];
        let mut preset = StylePreset {
            palette_revision_id: Some("색".into()),
            ..Default::default()
        };
        preset.scale.method = ScaleMethod::Superpixel;
        let mut recipe = Recipe::from_preset("p", &preset);
        let palettes = HashMap::from([("색".to_owned(), palette.clone())]);
        // 팔레트에 맞추기 바로 앞의 그림을 본다.
        let scaled = |recipe: &Recipe| {
            let at = recipe.nodes.iter().position(|n| n.key == "scale").unwrap();
            palette_after(&recipe.nodes[at + 1..], &palettes).to_vec()
        };
        assert_eq!(scaled(&recipe), palette);
        let out = run_recipe(&recipe, &im, &palettes, &Cancel::default()).unwrap();
        assert!(out.pixels().any(|p| p.0[3] > 0));
        for n in &mut recipe.nodes {
            if let Op::PaletteMap(p) = &mut n.op {
                p.dither = 50;
            }
        }
        assert!(
            scaled(&recipe).is_empty(),
            "섞어 찍으려면 원래 색이 필요하다"
        );
    }

    #[test]
    fn frames_are_cropped_together() {
        // 오른쪽으로 걸어가는 점. 따로 자르면 모두 같은 자리에 놓인다.
        let walk = |at: u32| {
            RgbaImage::from_fn(64, 64, |x, y| {
                if x / 8 == at && y / 8 == 4 {
                    Rgba([200, 30, 30, 255])
                } else {
                    Rgba([0; 4])
                }
            })
        };
        let recipe = Recipe::from_preset("p", &StylePreset::default());
        let run = |frames| run_frames(&recipe, frames, &HashMap::new(), &Cancel::default());
        let made = run((0..4).map(walk).collect()).unwrap();
        let left: Vec<_> = made.iter().map(|f| pixel::trim(f).unwrap().1.x).collect();
        assert!(left.is_sorted() && left[0] < left[3], "{left:?}");
        assert!(made.iter().all(|f| f.dimensions() == (128, 128)));
        assert!(run(vec![walk(0), RgbaImage::new(9, 9)]).is_err());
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
