use std::sync::LazyLock;

use image::{Rgba, RgbaImage, imageops};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use studio_core::{
    AlphaMode, AppError, DiffStats, ErrorCode, Rect, Result, ScaleMethod, VerticalAlign,
    palette::Color,
};

use crate::{Limits, contrast::resize_contrast, mode::resize_mode, superpixel::resize_superpixel};

fn invalid(detail: impl ToString) -> AppError {
    AppError::new(ErrorCode::InvalidInput).with_detail(detail)
}

pub(crate) fn check_size(w: u32, h: u32) -> Result<()> {
    let limits = Limits::default();
    if w == 0
        || h == 0
        || w > limits.max_side
        || h > limits.max_side
        || u64::from(w) * u64::from(h) > limits.max_pixels
    {
        return Err(invalid(format!("이미지 크기 {w}×{h}")));
    }
    Ok(())
}

/// 가장 가까운 픽셀을 그대로 가져온다. 새로운 색이 생기지 않는다.
pub fn resize_nearest(im: &RgbaImage, w: u32, h: u32) -> Result<RgbaImage> {
    check_size(w, h)?;
    check_size(im.width(), im.height())?;
    Ok(imageops::resize(im, w, h, imageops::FilterType::Nearest))
}

/// `method`로 줄인다. 어느 한쪽이라도 커지면 늘 가장 가까운 픽셀을 쓴다. `palette`는 줄인 뒤에 맞출
/// 색이고, 정해지지 않았으면 비워 둔다.
pub fn resize(
    im: &RgbaImage,
    w: u32,
    h: u32,
    method: ScaleMethod,
    palette: &[Color],
) -> Result<RgbaImage> {
    let (iw, ih) = im.dimensions();
    let smaller = w <= iw && h <= ih && (w, h) != (iw, ih);
    match method {
        ScaleMethod::Mode if smaller => resize_mode(im, w, h),
        ScaleMethod::Superpixel if smaller => resize_superpixel(im, w, h, palette),
        ScaleMethod::Contrast if smaller => resize_contrast(im, w, h),
        _ => resize_nearest(im, w, h),
    }
}

/// 비율을 유지해 `w`×`h` 안에 넣고 남는 곳은 투명하게 둔다.
pub fn resize_contain(
    im: &RgbaImage,
    w: u32,
    h: u32,
    align: VerticalAlign,
    method: ScaleMethod,
    palette: &[Color],
) -> Result<RgbaImage> {
    check_size(w, h)?;
    check_size(im.width(), im.height())?;
    let (iw, ih) = (u64::from(im.width()), u64::from(im.height()));
    // 부동소수 대신 정수로 반올림해 어디서나 같은 크기가 나온다.
    let scaled = |side: u64, num: u64, den: u64| ((side * num * 2 + den) / (den * 2)).max(1) as u32;
    let (nw, nh) = if iw * u64::from(h) >= ih * u64::from(w) {
        (w, scaled(ih, u64::from(w), iw))
    } else {
        (scaled(iw, u64::from(h), ih), h)
    };
    place(&resize(im, nw, nh, method, palette)?, w, h, align)
}

/// 크기를 바꾸지 않고 `w`×`h` 안에 놓는다.
pub fn place(im: &RgbaImage, w: u32, h: u32, align: VerticalAlign) -> Result<RgbaImage> {
    check_size(w, h)?;
    let (Some(x), Some(y)) = (w.checked_sub(im.width()), h.checked_sub(im.height())) else {
        return Err(invalid(format!("{w}×{h}에 들어가지 않습니다")));
    };
    let x = x / 2;
    let mut out = RgbaImage::new(w, h);
    let y = if align == VerticalAlign::Bottom {
        y
    } else {
        y / 2
    };
    imageops::replace(&mut out, im, i64::from(x), i64::from(y));
    Ok(out)
}

/// 알파가 `threshold` 미만이거나 0인 픽셀을 완전히 비운다. 비운 픽셀의 색은 0으로 통일한다.
pub fn clean_alpha(im: &RgbaImage, threshold: u8, mode: AlphaMode) -> RgbaImage {
    let mut out = im.clone();
    for Rgba(p) in out.pixels_mut() {
        if p[3] == 0 || p[3] < threshold {
            *p = [0; 4];
        } else if mode == AlphaMode::Binary {
            p[3] = 255;
        }
    }
    out
}

pub fn crop(im: &RgbaImage, r: Rect) -> Result<RgbaImage> {
    if !r.fits(im.width(), im.height()) {
        return Err(invalid(format!(
            "자를 영역 {r:?}가 {}×{}를 벗어납니다",
            im.width(),
            im.height()
        )));
    }
    Ok(imageops::crop_imm(im, r.x, r.y, r.w, r.h).to_image())
}

/// 투명한 가장자리를 잘라 낸다. 돌려준 위치로 원래 캔버스를 복원할 수 있다. 전부 투명하면 `None`.
pub fn trim(im: &RgbaImage) -> Option<(RgbaImage, Rect)> {
    let [x, y, w, h] = bounds(
        im.enumerate_pixels()
            .filter(|(.., p)| p.0[3] > 0)
            .map(|(x, y, _)| (x, y)),
    )?;
    Some((
        imageops::crop_imm(im, x, y, w, h).to_image(),
        Rect { x, y, w, h },
    ))
}

fn bounds(points: impl Iterator<Item = (u32, u32)>) -> Option<[u32; 4]> {
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for (x, y) in points {
        let (x0, y0, x1, y1) = b.unwrap_or((x, y, x, y));
        b = Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y)));
    }
    b.map(|(x0, y0, x1, y1)| [x0, y0, x1 - x0 + 1, y1 - y0 + 1])
}

/// 둘레에 투명한 여백을 더한다.
pub fn pad(im: &RgbaImage, left: u32, top: u32, right: u32, bottom: u32) -> Result<RgbaImage> {
    let total = |a: u32, b: u32, c: u32| a.checked_add(b)?.checked_add(c);
    let (Some(w), Some(h)) = (
        total(im.width(), left, right),
        total(im.height(), top, bottom),
    ) else {
        return Err(invalid("여백이 너무 큽니다"));
    };
    check_size(w, h)?;
    let mut out = RgbaImage::new(w, h);
    imageops::replace(&mut out, im, i64::from(left), i64::from(top));
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    FlipX,
    FlipY,
    Rotate90,
    Rotate180,
    Rotate270,
}

pub fn transform(im: &RgbaImage, turn: Turn) -> RgbaImage {
    match turn {
        Turn::FlipX => imageops::flip_horizontal(im),
        Turn::FlipY => imageops::flip_vertical(im),
        Turn::Rotate90 => imageops::rotate90(im),
        Turn::Rotate180 => imageops::rotate180(im),
        Turn::Rotate270 => imageops::rotate270(im),
    }
}

static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let c = i as f64 / 255.0;
        (if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }) as f32
    })
});

/// sRGB를 OKLab으로 바꾼다. 계수는 Björn Ottosson의 공개 정의를 따른다.
#[allow(clippy::excessive_precision)]
pub fn oklab([r, g, b]: [u8; 3]) -> [f32; 3] {
    let (r, g, b) = (LINEAR[r as usize], LINEAR[g as usize], LINEAR[b as usize]);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

pub(crate) fn nearest_in(color: [f32; 3], palette: &[[f32; 3]]) -> usize {
    let mut best = (0, f32::INFINITY);
    for (i, p) in palette.iter().enumerate() {
        let d: f32 = color.iter().zip(p).map(|(a, b)| (a - b) * (a - b)).sum();
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}

/// 가장 비슷한 팔레트 색의 번호. 거리가 같으면 앞 번호를 고른다.
pub fn nearest_index(color: [u8; 3], palette: &[[u8; 3]]) -> usize {
    let lab: Vec<_> = palette.iter().map(|c| oklab(*c)).collect();
    nearest_in(oklab(color), &lab)
}

pub(crate) fn check_palette(palette: &[[u8; 3]]) -> Result<()> {
    if palette.is_empty() || palette.len() > 256 {
        return Err(AppError::new(ErrorCode::PaletteInvalid)
            .with_detail(format!("색 {}개, 허용 1~256개", palette.len())));
    }
    Ok(())
}

/// 모든 색을 팔레트 색으로 바꾼다. 투명도는 유지하고 완전히 투명한 픽셀은 비운다.
pub fn palette_map(im: &RgbaImage, palette: &[[u8; 3]]) -> Result<RgbaImage> {
    check_palette(palette)?;
    let lab: Vec<_> = palette.iter().map(|c| oklab(*c)).collect();
    let mut out = im.clone();
    // 픽셀마다 독립이라 스레드 수가 결과에 영향을 주지 않는다.
    out.as_mut().par_chunks_mut(4 * 4096).for_each(|chunk| {
        let mut last = ([0; 3], palette[nearest_in(oklab([0; 3]), &lab)]);
        for p in chunk.as_chunks_mut::<4>().0 {
            if p[3] == 0 {
                p.fill(0);
                continue;
            }
            let color = [p[0], p[1], p[2]];
            if color != last.0 {
                last = (color, palette[nearest_in(oklab(color), &lab)]);
            }
            p[..3].copy_from_slice(&last.1);
        }
    });
    Ok(out)
}

/// 차이 그림에서 다른 픽셀에 칠하는 색. 스프라이트의 투명 표시로 쓰던 색이라 그림에 드물다.
const MARK: Rgba<u8> = Rgba([255, 0, 255, 255]);

/// 두 이미지의 다른 픽셀을 세고, 그 자리만 칠한 그림을 함께 돌려준다. 크기가 다르면 작은 쪽을
/// 큰 쪽 크기로 늘려 비교한다.
pub fn diff(a: &RgbaImage, b: &RgbaImage) -> (DiffStats, RgbaImage) {
    let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
    let fit = |im: &RgbaImage| imageops::resize(im, w, h, imageops::FilterType::Nearest);
    let scaled = a.dimensions() != b.dimensions();
    if scaled {
        let (stats, mask) = diff(&fit(a), &fit(b));
        return (DiffStats { scaled, ..stats }, mask);
    }
    let mut mask = RgbaImage::new(w, h);
    let mut max = 0;
    let mut changed = 0;
    let area = bounds(
        a.enumerate_pixels()
            .zip(b.pixels())
            .filter_map(|((x, y, p), q)| {
                let d =
                    p.0.iter()
                        .zip(q.0)
                        .map(|(m, n)| m.abs_diff(n))
                        .max()
                        .unwrap_or(0);
                max = max.max(d);
                (d > 0).then(|| {
                    changed += 1;
                    mask.put_pixel(x, y, MARK);
                    (x, y)
                })
            }),
    );
    let stats = DiffStats {
        changed,
        total: u64::from(w) * u64::from(h),
        max_channel_diff: max,
        bounds: area,
        scaled,
    };
    (stats, mask)
}

/// 목록에 보여 줄 작은 그림. 이미 작으면 그대로 둔다. 결과물에는 쓰지 않는다.
pub fn shrink_to_fit(im: &RgbaImage, side: u32) -> RgbaImage {
    let (w, h) = im.dimensions();
    if w.max(h) <= side {
        return im.clone();
    }
    let fit = |n: u32| ((u64::from(n) * u64::from(side) / u64::from(w.max(h))) as u32).max(1);
    image::imageops::thumbnail(im, fit(w), fit(h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn noise(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let n = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761);
            Rgba(n.to_le_bytes())
        })
    }

    fn colors(im: &RgbaImage) -> HashSet<[u8; 4]> {
        im.pixels().map(|p| p.0).collect()
    }

    #[test]
    fn tc_m05_01_nearest_adds_no_color() {
        let im = noise(97, 61);
        let allowed = colors(&im);
        for (w, h) in [(194, 122), (48, 30), (128, 128), (1, 1), (300, 7)] {
            let out = resize_nearest(&im, w, h).unwrap();
            assert_eq!(out.dimensions(), (w, h));
            assert!(colors(&out).is_subset(&allowed), "{w}×{h}");
        }
    }

    #[test]
    fn integer_upscale_repeats_pixels() {
        let im = noise(5, 4);
        let out = resize_nearest(&im, 15, 12).unwrap();
        assert!(
            out.enumerate_pixels()
                .all(|(x, y, p)| p == im.get_pixel(x / 3, y / 3))
        );
    }

    #[test]
    fn resize_rejects_zero_and_huge() {
        for (w, h) in [(0, 5), (5, 0), (40_000, 1), (32_768, 32_768)] {
            assert_eq!(
                resize_nearest(&noise(2, 2), w, h).unwrap_err().code,
                ErrorCode::InvalidInput
            );
        }
    }

    #[test]
    fn contain_keeps_aspect_and_pads_transparent() {
        let im = RgbaImage::from_pixel(10, 20, Rgba([9, 8, 7, 255]));
        let out = resize_contain(
            &im,
            16,
            16,
            VerticalAlign::Bottom,
            ScaleMethod::Nearest,
            &[],
        )
        .unwrap();
        assert_eq!(out.dimensions(), (16, 16));
        let filled: Vec<_> = out
            .enumerate_pixels()
            .filter(|(.., p)| p.0[3] > 0)
            .map(|(x, y, _)| (x, y))
            .collect();
        assert_eq!(filled.len(), 8 * 16);
        assert_eq!((filled[0], filled[filled.len() - 1]), ((4, 0), (11, 15)));

        let wide = RgbaImage::from_pixel(20, 10, Rgba([9, 8, 7, 255]));
        let top = |a| {
            let out = resize_contain(&wide, 16, 16, a, ScaleMethod::Nearest, &[]).unwrap();
            out.enumerate_pixels().find(|(.., p)| p.0[3] > 0).unwrap().1
        };
        assert_eq!(
            (top(VerticalAlign::Center), top(VerticalAlign::Bottom)),
            (4, 8)
        );
        // 아주 가는 그림도 최소 1픽셀은 남는다.
        assert!(
            resize_contain(
                &noise(1000, 1),
                16,
                16,
                VerticalAlign::Center,
                ScaleMethod::Nearest,
                &[]
            )
            .is_ok()
        );
    }

    #[test]
    fn tc_m05_02_alpha_rules() {
        let row = |px: [[u8; 4]; 4]| RgbaImage::from_fn(4, 1, |x, _| Rgba(px[x as usize]));
        let im = row([[9, 8, 7, 0], [9, 8, 7, 127], [9, 8, 7, 128], [9, 8, 7, 255]]);
        let binary = clean_alpha(&im, 128, AlphaMode::Binary);
        assert_eq!(
            binary,
            row([[0; 4], [0; 4], [9, 8, 7, 255], [9, 8, 7, 255]])
        );
        let keep = clean_alpha(&im, 128, AlphaMode::Keep);
        assert_eq!(keep, row([[0; 4], [0; 4], [9, 8, 7, 128], [9, 8, 7, 255]]));
        // 임계값 0이어도 완전히 투명한 픽셀은 불투명해지지 않는다.
        assert_eq!(
            clean_alpha(&im, 0, AlphaMode::Binary).get_pixel(0, 0).0,
            [0; 4]
        );
    }

    #[test]
    fn tc_m05_03_trim_can_be_undone() {
        let mut im = RgbaImage::new(20, 10);
        im.put_pixel(3, 2, Rgba([1, 2, 3, 255]));
        im.put_pixel(11, 7, Rgba([4, 5, 6, 1]));
        let (small, rect) = trim(&im).unwrap();
        assert_eq!(
            rect,
            Rect {
                x: 3,
                y: 2,
                w: 9,
                h: 6
            }
        );
        assert_eq!(small.dimensions(), (9, 6));
        let back = pad(&small, rect.x, rect.y, 20 - 3 - 9, 10 - 2 - 6).unwrap();
        assert_eq!(back, im);
        assert!(trim(&RgbaImage::new(4, 4)).is_none());
    }

    #[test]
    fn tc_m05_03_crop_flip_rotate_are_lossless() {
        let im = noise(7, 5);
        assert_eq!(
            crop(
                &im,
                Rect {
                    x: 0,
                    y: 0,
                    w: 7,
                    h: 5
                }
            )
            .unwrap(),
            im
        );
        assert_eq!(
            crop(
                &im,
                Rect {
                    x: 2,
                    y: 1,
                    w: 1,
                    h: 1
                }
            )
            .unwrap()
            .get_pixel(0, 0),
            im.get_pixel(2, 1)
        );
        for bad in [
            Rect {
                x: 6,
                y: 0,
                w: 2,
                h: 1,
            },
            Rect {
                x: 0,
                y: 0,
                w: 0,
                h: 1,
            },
            Rect {
                x: u32::MAX,
                y: 0,
                w: 2,
                h: 1,
            },
        ] {
            assert_eq!(crop(&im, bad).unwrap_err().code, ErrorCode::InvalidInput);
        }
        let turn = |im: &RgbaImage, t| transform(im, t);
        let mut r = im.clone();
        for _ in 0..4 {
            r = turn(&r, Turn::Rotate90);
        }
        assert_eq!(r, im);
        assert_eq!(turn(&turn(&im, Turn::Rotate90), Turn::Rotate270), im);
        assert_eq!(turn(&turn(&im, Turn::FlipX), Turn::FlipX), im);
        assert_eq!(
            turn(&turn(&im, Turn::FlipX), Turn::FlipY),
            turn(&im, Turn::Rotate180)
        );
    }

    #[test]
    fn tc_m06_01_maps_to_palette_with_stable_ties() {
        let palette = [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [255, 0, 0],
            [40, 90, 200],
        ];
        let out = palette_map(&noise(64, 64), &palette).unwrap();
        for p in out.pixels() {
            assert!(p.0[3] == 0 && p.0 == [0; 4] || palette.contains(&[p.0[0], p.0[1], p.0[2]]));
        }
        assert_eq!(
            nearest_index([250, 5, 5], &palette),
            2,
            "같은 색이 둘이면 앞 번호"
        );
        assert_eq!(nearest_index([40, 90, 200], &palette), 4);
        // RGB 거리로는 검정이 가깝지만 눈에는 파랑이다. OKLab은 파랑을 고른다.
        assert_eq!(nearest_index([16, 38, 88], &[[0, 0, 0], [40, 90, 200]]), 1);
    }

    #[test]
    fn palette_map_keeps_alpha_and_validates_size() {
        let im = RgbaImage::from_pixel(1, 1, Rgba([250, 250, 250, 77]));
        assert_eq!(
            palette_map(&im, &[[255; 3]]).unwrap().get_pixel(0, 0).0,
            [255, 255, 255, 77]
        );
        assert_eq!(
            palette_map(&im, &[]).unwrap_err().code,
            ErrorCode::PaletteInvalid
        );
        assert_eq!(
            palette_map(&im, &vec![[0; 3]; 257]).unwrap_err().code,
            ErrorCode::PaletteInvalid
        );
    }

    /// OKLab 기준값은 https://bottosson.github.io/posts/oklab/ 의 정의로 계산했다.
    #[test]
    fn oklab_reference_values() {
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
        assert!(near(oklab([255, 255, 255]), [1.0, 0.0, 0.0]));
        assert!(near(oklab([0, 0, 0]), [0.0, 0.0, 0.0]));
        assert!(near(oklab([255, 0, 0]), [0.62796, 0.22486, 0.12585]));
        assert!(near(oklab([0, 0, 255]), [0.45201, -0.03246, -0.31153]));
    }

    #[test]
    fn tc_m06_02_same_result_for_any_thread_count() {
        let im = noise(300, 200);
        let palette: Vec<[u8; 3]> = noise(48, 1)
            .pixels()
            .map(|p| [p.0[0], p.0[1], p.0[2]])
            .collect();
        let run = || {
            let a = clean_alpha(&im, 128, AlphaMode::Binary);
            let b = resize_contain(
                &a,
                128,
                128,
                VerticalAlign::Center,
                ScaleMethod::Nearest,
                &[],
            )
            .unwrap();
            crate::encode_png(&palette_map(&b, &palette).unwrap()).unwrap()
        };
        let want = run();
        for threads in [1, 4, 8] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            for _ in 0..34 {
                assert_eq!(pool.install(run), want, "스레드 {threads}개");
            }
        }
    }

    #[test]
    fn diff_counts_changed_pixels() {
        let a = RgbaImage::new(10, 10);
        assert_eq!(diff(&a, &a).0.changed, 0);
        let mut b = a.clone();
        b.put_pixel(2, 3, Rgba([0, 0, 0, 5]));
        b.put_pixel(7, 4, Rgba([0, 9, 0, 0]));
        let (d, mask) = diff(&a, &b);
        let marked: Vec<_> = mask
            .enumerate_pixels()
            .filter(|(_, _, p)| p.0[3] > 0)
            .map(|(x, y, _)| (x, y))
            .collect();
        assert_eq!(marked, [(2, 3), (7, 4)], "세어 준 픽셀만 표시한다");
        assert_eq!(
            (d.changed, d.total, d.max_channel_diff, d.scaled),
            (2, 100, 9, false)
        );
        assert_eq!(d.bounds, Some([2, 3, 6, 2]));
        // 크기가 다르면 작은 쪽을 큰 쪽에 맞춘 뒤 비교한다.
        let (d, mask) = diff(&RgbaImage::new(5, 5), &b);
        assert_eq!(mask.dimensions(), (10, 10));
        assert_eq!((d.changed, d.scaled), (2, true));
    }
}
