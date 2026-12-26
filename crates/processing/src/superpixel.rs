//! 칸의 모양을 그림에 맞춰 바꾸며 줄인다. 눈과 입처럼 작지만 이어진 부분이 살아남는다.
//!
//! Gerstner 외, "Pixelated Image Abstraction"(NPAR 2012)의 방법을 따라 새로 썼다. 팔레트는 만들지
//! 않고 받은 것을 그대로 쓴다.

use std::array::from_fn;

use image::{Rgba, RgbaImage};
use rayon::prelude::*;
use studio_core::{Result, palette::Color};

use crate::pixel::{check_size, nearest_in, oklab};

/// 되풀이하는 횟수. 40번과 결과가 거의 같다.
const ROUNDS: usize = 10;
/// 색보다 자리를 얼마나 중요하게 볼지. 크면 칸이 네모에 가깝고, 가는 입이 옆의 살색에 묻힌다.
const COMPACT: f32 = 20.0;
/// 이웃한 칸을 비슷한 색으로 볼 거리.
const SMOOTH: f32 = 6.0;
/// 이웃한 칸의 가운데 쪽으로 당기는 정도.
const PULL: f32 = 0.4;
/// 어느 칸에도 들지 않는 픽셀.
const NONE: u32 = u32::MAX;

/// OKLab을 논문이 쓰는 CIELAB과 비슷한 크기로 늘린 색.
type Lab = [f32; 3];

fn lab(color: Color) -> Lab {
    let [l, a, b] = oklab(color);
    [l * 100.0, a * 250.0, b * 250.0]
}

/// 픽셀마다 색과 칸을 적어 두는 데 드는 메모리.
pub fn superpixel_memory((w, h): (u32, u32)) -> u64 {
    u64::from(w) * u64::from(h) * size_of::<(Lab, u32)>() as u64
}

/// 결과의 픽셀 하나가 될 칸.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// 절반 이상 보이는 칸만 남긴다.
    visible: bool,
    color: Lab,
    x: f32,
    y: f32,
}

/// 색이 비슷한 이웃 픽셀을 칸마다 모아 `w`×`h`로 줄인다. `palette`가 있으면 그 색만 쓰고, 없으면 칸의
/// 평균색을 쓴다. 남긴 칸은 모두 불투명하다. 원본보다 커지는 데에는 쓰지 않는다.
pub fn resize_superpixel(im: &RgbaImage, w: u32, h: u32, palette: &[Color]) -> Result<RgbaImage> {
    check_size(w, h)?;
    check_size(im.width(), im.height())?;
    let palette_lab: Vec<Lab> = palette.iter().map(|c| lab(*c)).collect();
    let (iw, w, h) = (im.width() as usize, w as usize, h as usize);
    let step = [im.width() as f32 / w as f32, im.height() as f32 / h as f32];
    let near = COMPACT / (step[0] * step[1]).sqrt();
    let home = |i: usize| {
        let (x, y) = ((i % iw) as u64, (i / iw) as u64);
        let x = x * w as u64 / u64::from(im.width());
        let y = y * h as u64 / u64::from(im.height());
        (x as usize, y as usize)
    };

    let middle = |i: usize| {
        let at = |i: usize, step: f32| (i as f32 + 0.5) * step;
        (at(i % w, step[0]), at(i / w, step[1]))
    };
    let mut cells: Vec<Cell> = (0..w * h)
        .map(|i| {
            let (x, y) = middle(i);
            Cell {
                x,
                y,
                ..Cell::default()
            }
        })
        .collect();
    let mut seen = vec![(0u32, 0u32); w * h];
    for (i, p) in im.pixels().enumerate() {
        let (x, y) = home(i);
        let (all, shown) = &mut seen[y * w + x];
        *all += 1;
        *shown += u32::from(p.0[3] > 0);
    }
    for (cell, (all, shown)) in cells.iter_mut().zip(seen) {
        cell.visible = shown * 2 >= all;
    }

    let mut pixels: Vec<(Lab, u32)> = im
        .pixels()
        .enumerate()
        .map(|(i, Rgba([r, g, b, a]))| {
            let (x, y) = home(i);
            let at = y * w + x;
            let inside = *a > 0 && cells[at].visible;
            (lab([*r, *g, *b]), if inside { at as u32 } else { NONE })
        })
        .collect();
    let mut made = Vec::new();
    for round in 0..ROUNDS {
        gather(&mut cells, &pixels, iw);
        pull(&mut cells, w, middle);
        made = smooth(&cells, w);
        if !palette.is_empty() {
            for color in &mut made {
                *color = palette_lab[nearest_in(*color, &palette_lab)];
            }
        }
        if round + 1 == ROUNDS {
            break;
        }
        // 픽셀마다 독립이라 스레드 수가 결과에 영향을 주지 않는다.
        pixels
            .par_iter_mut()
            .enumerate()
            .for_each(|(i, (color, at))| {
                if im.as_raw()[i * 4 + 3] == 0 {
                    return;
                }
                let (x, y) = ((i % iw) as f32 + 0.5, (i / iw) as f32 + 0.5);
                let mut best = (NONE, f32::INFINITY);
                for c in around(home(i), w, h) {
                    if cells[c].visible {
                        let far = (x - cells[c].x).hypot(y - cells[c].y);
                        let d = squared(color, &made[c]).sqrt() + near * far;
                        if d < best.1 {
                            best = (c as u32, d);
                        }
                    }
                }
                *at = best.0;
            });
    }

    let mut out = RgbaImage::new(w as u32, h as u32);
    if palette.is_empty() {
        let mut sums = vec![([0u64; 3], 0u64); w * h];
        // 이웃한 칸이 픽셀을 모두 가져가 빈 칸은 제자리에 있던 픽셀로 칠한다.
        let mut own = sums.clone();
        for (i, (p, (_, at))) in im.pixels().zip(&pixels).enumerate() {
            let (x, y) = home(i);
            let shown = (p.0[3] > 0).then(|| &mut own[y * w + x]);
            for (sum, count) in sums.get_mut(*at as usize).into_iter().chain(shown) {
                *sum = from_fn(|c| sum[c] + u64::from(p.0[c]));
                *count += 1;
            }
        }
        for (i, p) in out.pixels_mut().enumerate() {
            let (sum, count) = if sums[i].1 > 0 { sums[i] } else { own[i] };
            if cells[i].visible && count > 0 {
                let [r, g, b] = sum.map(|v| ((v + count / 2) / count) as u8);
                *p = Rgba([r, g, b, 255]);
            }
        }
    } else {
        for ((p, cell), color) in out.pixels_mut().zip(&cells).zip(&made) {
            if cell.visible {
                let [r, g, b] = palette[nearest_in(*color, &palette_lab)];
                *p = Rgba([r, g, b, 255]);
            }
        }
    }
    Ok(out)
}

fn squared(a: &Lab, b: &Lab) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}

/// 칸과 그 둘레의 여덟 칸.
fn around((x, y): (usize, usize), w: usize, h: usize) -> impl Iterator<Item = usize> {
    let rows = y.saturating_sub(1)..=(y + 1).min(h - 1);
    rows.flat_map(move |y| (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |x| y * w + x))
}

/// 칸에 든 픽셀의 평균으로 색과 자리를 옮긴다. 빈 칸은 그대로 둔다.
fn gather(cells: &mut [Cell], pixels: &[(Lab, u32)], width: usize) {
    let mut sums = vec![([0f64; 5], 0u32); cells.len()];
    for (i, (color, at)) in pixels.iter().enumerate() {
        if let Some((sum, count)) = sums.get_mut(*at as usize) {
            let at = [(i % width) as f64 + 0.5, (i / width) as f64 + 0.5];
            for (sum, v) in sum
                .iter_mut()
                .zip(color.iter().map(|v| f64::from(*v)).chain(at))
            {
                *sum += v;
            }
            *count += 1;
        }
    }
    for (cell, (sum, count)) in cells.iter_mut().zip(sums) {
        if count > 0 {
            let [l, a, b, x, y] = sum.map(|v| (v / f64::from(count)) as f32);
            (cell.color, cell.x, cell.y) = ([l, a, b], x, y);
        }
    }
}

/// 이웃한 칸과 비슷하게 움직이도록 자리를 고른다. 결과에서 이웃한 픽셀이 그림에서도 이웃하게 한다.
fn pull(cells: &mut [Cell], w: usize, middle: impl Fn(usize) -> (f32, f32)) {
    let h = cells.len() / w;
    let moved: Vec<_> = cells
        .iter()
        .enumerate()
        .map(|(i, c)| (c.x - middle(i).0, c.y - middle(i).1))
        .collect();
    for (i, cell) in cells.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let sides = [
            moved[y * w + x.saturating_sub(1)],
            moved[y * w + (x + 1).min(w - 1)],
            moved[y.saturating_sub(1) * w + x],
            moved[(y + 1).min(h - 1) * w + x],
        ];
        let mean = |f: fn(&(f32, f32)) -> f32| sides.iter().map(f).sum::<f32>() / 4.0;
        cell.x += PULL * (mean(|m| m.0) - moved[i].0);
        cell.y += PULL * (mean(|m| m.1) - moved[i].1);
    }
}

/// 이웃한 칸과 색이 비슷하면 섞는다. 명암이 이어진 곳이 얼룩지지 않는다.
fn smooth(cells: &[Cell], w: usize) -> Vec<Lab> {
    let h = cells.len() / w;
    (0..cells.len())
        .map(|i| {
            let (mut sum, mut total) = ([0.0; 3], 0.0);
            for j in around((i % w, i / w), w, h).filter(|j| cells[*j].visible) {
                let far = (i % w).abs_diff(j % w).pow(2) + (i / w).abs_diff(j / w).pow(2);
                let d = squared(&cells[i].color, &cells[j].color);
                let weight = (-d / (2.0 * SMOOTH * SMOOTH) - far as f32 / 2.0).exp();
                sum = from_fn(|c| sum[c] + cells[j].color[c] * weight);
                total += weight;
            }
            sum.map(|v| if total > 0.0 { v / total } else { 0.0 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::resize_mode;

    const SKIN: Color = [252, 228, 212];
    const SHADE: Color = [196, 150, 140];
    const MOUTH: Color = [110, 60, 60];
    const FACE: [Color; 3] = [SKIN, SHADE, MOUTH];

    fn solid([r, g, b]: Color) -> Rgba<u8> {
        Rgba([r, g, b, 255])
    }

    /// 살색 위에 칸의 3/8 두께인 다문 입.
    fn mouth() -> RgbaImage {
        RgbaImage::from_fn(128, 128, |x, y| {
            let on = (40..88).contains(&x) && (65..68).contains(&y);
            solid(if on { MOUTH } else { SKIN })
        })
    }

    #[test]
    fn tc_m06_08_a_closed_mouth_survives() {
        let drawn = |im: &RgbaImage| {
            let at = im.enumerate_pixels().filter(|(.., p)| **p != solid(SKIN));
            at.map(|(x, y, _)| (x, y)).collect::<Vec<_>>()
        };
        assert!(drawn(&resize_mode(&mouth(), 16, 16).unwrap()).is_empty());
        let made = drawn(&resize_superpixel(&mouth(), 16, 16, &FACE).unwrap());
        let row: Vec<_> = (5..11).map(|x| (x, 8)).collect();
        assert_eq!(made, row, "여섯 칸으로 이어지고 번지지 않는다");
    }

    #[test]
    fn tc_m06_08_the_mouth_survives_wherever_it_falls() {
        // 칸의 1/4 두께인 입은 두 칸에 정확히 반씩 걸칠 때(71)만 빼고 남는다.
        let lost: Vec<_> = (64..71)
            .filter(|top| {
                let im = RgbaImage::from_fn(128, 128, |x, y| {
                    let on = (40..88).contains(&x) && (*top..top + 2).contains(&y);
                    solid(if on { MOUTH } else { SKIN })
                });
                let out = resize_superpixel(&im, 16, 16, &FACE).unwrap();
                (6..10).any(|x| (0..16).all(|y| *out.get_pixel(x, y) == solid(SKIN)))
            })
            .collect();
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn tc_m06_08_only_palette_colors_are_used() {
        let im = RgbaImage::from_fn(90, 70, |x, y| {
            Rgba([200 + (x / 2) as u8, 140 + y as u8, 150, 255])
        });
        let out = resize_superpixel(&im, 20, 15, &FACE).unwrap();
        assert!(out.pixels().all(|p| FACE.iter().any(|c| *p == solid(*c))));
        // 팔레트가 없으면 칸의 평균색을 쓴다.
        let out = resize_superpixel(&im, 20, 15, &[]).unwrap();
        for (x, _, p) in out.enumerate_pixels() {
            let want = 200.0 + (f64::from(x) + 0.5) * 90.0 / 20.0 / 2.0;
            assert!((f64::from(p.0[0]) - want).abs() < 4.0, "{x}: {p:?}");
        }
    }

    #[test]
    fn tc_m06_08_alpha_and_hidden_colors() {
        let sprite = |hidden: u8| {
            RgbaImage::from_fn(64, 64, |x, _| match x {
                0..28 => solid(SKIN),
                _ => Rgba([hidden, 255 - hidden, 0, 0]),
            })
        };
        let out = resize_superpixel(&sprite(255), 8, 8, &FACE).unwrap();
        assert!(out == resize_superpixel(&sprite(0), 8, 8, &FACE).unwrap());
        for (x, _, p) in out.enumerate_pixels() {
            // 네 번째 칸은 절반만 보인다. 절반이면 남긴다.
            assert_eq!(*p, if x < 4 { solid(SKIN) } else { Rgba([0; 4]) });
        }
        let empty = resize_superpixel(&RgbaImage::new(64, 64), 8, 8, &FACE).unwrap();
        assert!(empty.pixels().all(|p| p.0 == [0; 4]));
    }

    #[test]
    fn tc_m06_08_an_opaque_picture_gets_no_holes() {
        // 이웃한 칸이 픽셀을 모두 가져가 비는 칸이 생기는 그림.
        let im = RgbaImage::from_fn(128, 128, |x, y| {
            let noise = (x * 37 + y * 91 + x * y * 13) % 60;
            let v = if (x / 11 + y / 7) % 2 == 0 { 40 } else { 190 };
            solid([(v + noise) as u8, (v + noise / 2) as u8, 90])
        });
        for palette in [&FACE[..], &[]] {
            let out = resize_superpixel(&im, 48, 48, palette).unwrap();
            let holes = out.pixels().filter(|p| p.0[3] != 255).count();
            assert_eq!(holes, 0, "팔레트 {}색", palette.len());
        }
        // 빈 칸은 제자리에 있던 픽셀의 평균색이다.
        let im = RgbaImage::from_fn(5, 1, |x, _| solid([if x < 3 { 255 } else { 0 }; 3]));
        let out = resize_superpixel(&im, 3, 1, &[]).unwrap();
        assert_eq!(*out.get_pixel(1, 0), solid([128; 3]));
    }

    #[test]
    fn same_result_for_any_thread_count_and_size() {
        let im = RgbaImage::from_fn(301, 203, |x, y| {
            Rgba([
                (x * 7 % 256) as u8,
                (y * 5 % 256) as u8,
                (x * y % 256) as u8,
                255,
            ])
        });
        let run = || resize_superpixel(&im, 31, 20, &FACE).unwrap();
        let want = run();
        for threads in [1, 4, 8] {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build();
            assert!(pool.unwrap().install(run) == want, "{threads}");
        }
        for (w, h) in [(1, 1), (7, 30), (300, 203), (50, 1)] {
            let out = resize_superpixel(&im, w, h, &[]).unwrap();
            assert_eq!(out.dimensions(), (w, h));
            assert!(out.pixels().all(|p| p.0[3] == 255));
        }
        assert!(resize_superpixel(&im, 20_000, 20_000, &[]).is_err());
    }
}
