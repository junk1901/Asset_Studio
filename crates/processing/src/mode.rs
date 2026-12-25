//! 칸마다 가장 많은 색을 골라 줄인다. 가는 선이 점으로 흩어지지 않고 새로운 색이 생기지 않는다.

use std::ops::Range;

use image::{Rgba, RgbaImage};
use studio_core::Result;

use crate::pixel::{check_size, oklab};

/// 한 칸에서 가로세로로 살펴볼 픽셀 수. 칸이 커도 계산이 늘지 않는다.
const SIDE: usize = 8;
/// 같은 색으로 칠한 부분으로 볼 OKLab 거리. 명암이 있는 부분도 한 무리로 센다.
const NEAR: f32 = 0.1;

/// 칸마다 비슷한 색이 가장 많은 색을 골라 `w`×`h`로 줄인다. 원본보다 커지는 데에는 쓰지 않는다.
pub fn resize_mode(im: &RgbaImage, w: u32, h: u32) -> Result<RgbaImage> {
    check_size(w, h)?;
    check_size(im.width(), im.height())?;
    let range = |i: u32, n: u32, side: u32| {
        let at = |i: u32| (u64::from(i) * u64::from(side) / u64::from(n)) as u32;
        at(i)..at(i + 1).max(at(i) + 1)
    };
    let mut out = RgbaImage::new(w, h);
    for (x, y, p) in out.enumerate_pixels_mut() {
        *p = pick(im, range(x, w, im.width()), range(y, h, im.height()));
    }
    Ok(out)
}

/// 칸을 대표하는 색. 절반 넘게 비었으면 비운다.
fn pick(im: &RgbaImage, xs: Range<u32>, ys: Range<u32>) -> Rgba<u8> {
    let look = |step_x: usize, step_y: usize| {
        let (xs, rows) = (xs.clone(), ys.clone().step_by(step_y));
        rows.flat_map(move |y| xs.clone().step_by(step_x).map(move |x| im.get_pixel(x, y)))
            .filter(|p| p.0[3] > 0)
    };
    let all = xs.len() * ys.len();
    if look(1, 1).count() * 2 < all {
        return Rgba([0; 4]);
    }
    let mut seen: Vec<_> = look(xs.len().div_ceil(SIDE), ys.len().div_ceil(SIDE)).collect();
    if seen.is_empty() {
        seen = look(1, 1).take(SIDE * SIDE).collect();
    }
    let lab: Vec<_> = seen
        .iter()
        .map(|p| oklab([p.0[0], p.0[1], p.0[2]]))
        .collect();
    let mut best = (seen[0], 0.0);
    for (p, a) in seen.iter().zip(&lab) {
        // 가까운 색일수록 크게 세어 무리의 가운데 색이 뽑힌다.
        let votes: f32 = lab
            .iter()
            .map(|b| {
                let d: f32 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
                (1.0 - d.sqrt() / NEAR).max(0.0)
            })
            .sum();
        if votes > best.1 {
            best = (*p, votes);
        }
    }
    *best.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::resize_nearest;

    const LINE: [u8; 4] = [40, 20, 30, 255];

    /// 조금씩 다른 살색. 같은 색이 거의 되풀이되지 않는다.
    fn skin(x: u32, y: u32) -> [u8; 4] {
        [
            250 + (x % 5) as u8,
            226 + (y % 6) as u8,
            210 + ((x * 3 + y) % 7) as u8,
            255,
        ]
    }

    #[test]
    fn tc_m06_07_thin_lines_do_not_leave_dots() {
        // 한 칸은 8×8. 선이 칸의 3/8을 덮는다. 살색은 픽셀마다 달라도 한 무리로 센다.
        let im = RgbaImage::from_fn(64, 64, |x, y| {
            Rgba(if (3..6).contains(&(x % 8)) {
                LINE
            } else {
                skin(x, y)
            })
        });
        let dots = |im: &RgbaImage| im.pixels().filter(|p| p.0 == LINE).count();
        assert!(
            dots(&resize_nearest(&im, 8, 8).unwrap()) > 0,
            "비교할 가치가 있어야 한다"
        );
        let out = resize_mode(&im, 8, 8).unwrap();
        assert_eq!(dots(&out), 0);
        // 칸의 절반을 넘게 덮으면 선이 남는다.
        let thick = RgbaImage::from_fn(64, 64, |x, y| {
            Rgba(if x % 8 < 5 { LINE } else { skin(x, y) })
        });
        assert_eq!(dots(&resize_mode(&thick, 8, 8).unwrap()), 64);
    }

    #[test]
    fn tc_m06_07_shaded_part_is_counted_as_one() {
        // 칸의 5/8은 조금씩 밝아지는 눈동자, 나머지는 한 가지 흰색이다.
        let im = RgbaImage::from_fn(64, 64, |x, y| {
            let (x, y) = ((x % 8) as u8, (y % 8) as u8);
            Rgba(if x < 5 {
                [
                    90 + x * 6 + y * 4,
                    40 + x * 4 + y * 3,
                    60 + x * 4 + y * 3,
                    255,
                ]
            } else {
                [245, 245, 245, 255]
            })
        });
        let out = resize_mode(&im, 8, 8).unwrap();
        assert!(
            out.pixels().all(|p| p.0[0] < 160),
            "{:?}",
            out.get_pixel(0, 0)
        );
        // 원본에 있던 색만 쓴다.
        assert!(out.pixels().all(|p| im.pixels().any(|q| p == q)));
    }

    #[test]
    fn tc_m06_07_empty_half_and_hidden_colors() {
        let sprite = |hidden: u8| {
            RgbaImage::from_fn(64, 64, |x, y| match x {
                0..28 => Rgba(skin(x, y)),
                _ => Rgba([hidden, 255 - hidden, 0, 0]),
            })
        };
        let out = resize_mode(&sprite(255), 8, 8).unwrap();
        assert!(
            out == resize_mode(&sprite(0), 8, 8).unwrap(),
            "숨은 색은 쓰지 않는다"
        );
        for (x, _, p) in out.enumerate_pixels() {
            // 네 번째 칸은 절반만 보인다. 절반이면 남긴다.
            assert_eq!(p.0[3], if x < 4 { 255 } else { 0 });
            assert!(p.0[3] == 255 || p.0 == [0; 4]);
        }
        let empty = resize_mode(&RgbaImage::new(64, 64), 8, 8).unwrap();
        assert!(empty.pixels().all(|p| p.0 == [0; 4]));
    }

    #[test]
    fn large_cells_and_uneven_sizes_work() {
        // 보이는 픽셀이 드문드문 있어도 색을 찾는다.
        let im = RgbaImage::from_fn(1000, 700, |x, y| {
            Rgba(if (x + y) % 2 == 1 { skin(x, y) } else { [0; 4] })
        });
        let p = resize_mode(&im, 1, 1).unwrap().get_pixel(0, 0).0;
        assert!(p[3] == 255 && p[0] >= 250, "{p:?}");
        for (w, h) in [(7, 30), (999, 700), (50, 1)] {
            assert_eq!(resize_mode(&im, w, h).unwrap().dimensions(), (w, h));
        }
        assert!(resize_mode(&im, 20_000, 20_000).is_err());
    }
}
