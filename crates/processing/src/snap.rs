//! AI가 그린 가짜 도트의 숨은 격자를 찾아 칸마다 픽셀 하나로 줄인다.
//!
//! 절단선을 따라가는 방식(`cuts`)은 spritefusion-pixel-snapper(MIT, Copyright (c) 2025 Hugo Duprez)를
//! 옮긴 것이다. 고지문은 저장소의 `THIRD_PARTY_NOTICES.md`에 있다. 칸 크기는 원본의 봉우리 간격 대신
//! 주기로 찾는다. 소수 크기와 신뢰도를 함께 얻기 위해서다. 투명도도 여기서 따로 다룬다.

use std::{cmp::Reverse, collections::HashMap, f64::consts::TAU, ops::Range};

use image::{Rgba, RgbaImage};
use rayon::prelude::*;
use studio_core::{AppError, ErrorCode, Result};

/// 찾은 격자.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// 칸 하나의 크기(픽셀). 소수일 수 있다.
    pub cell: f64,
    /// 경계가 격자에 모인 정도. 0~1.
    pub confidence: f64,
    /// 칸 크기의 후보. 그럴듯한 순서다.
    pub candidates: Vec<f64>,
}

/// 경계가 이보다 적으면 격자로 보지 않는다.
const MIN_LINES: f64 = 5.0;
/// 이보다 작은 칸은 격자로 보지 않는다.
const MIN_CELL: f64 = 2.0;
/// 경계가 이만큼 모이지 않으면 자동으로 맞추지 않는다. 합성 그림에서 가짜 도트는 0.50 이상,
/// 격자가 없는 그림은 0.41 이하였다.
const MIN_CONFIDENCE: f64 = 0.45;

/// 열과 행의 경계 세기. `[i]`는 `i - 1`번째와 `i`번째 줄 사이의 차이다.
struct Edges([Vec<f64>; 2]);

impl Edges {
    fn new(im: &RgbaImage) -> Self {
        // 투명한 픽셀의 숨은 색이 경계로 보이지 않도록 투명도를 곱한다.
        let color = |x, y| {
            let [r, g, b, a] = im.get_pixel(x, y).0.map(i32::from);
            [r * a / 255, g * a / 255, b * a / 255, a]
        };
        let differ = |a: [i32; 4], b: [i32; 4]| -> f64 {
            a.iter().zip(b).map(|(a, b)| f64::from((a - b).abs())).sum()
        };
        let (w, h) = im.dimensions();
        let (mut cols, mut rows) = (vec![0.0; w as usize], vec![0.0; h as usize]);
        for y in 0..h {
            for x in 0..w {
                let here = color(x, y);
                if x > 0 {
                    cols[x as usize] += differ(color(x - 1, y), here);
                }
                if y > 0 {
                    rows[y as usize] += differ(color(x, y - 1), here);
                }
            }
        }
        // 잡음은 모든 줄에 고르게 쌓인다. 조용한 줄의 세기를 빼면 경계만 남는다.
        Self([cols, rows].map(|line| {
            let mut sorted = line.clone();
            sorted.sort_by(f64::total_cmp);
            let floor = sorted.get(line.len() / 2).copied().unwrap_or(0.0);
            line.iter().map(|v| (v - floor).max(0.0)).collect()
        }))
    }

    /// 격자라고 할 만큼 경계가 여러 줄인가. 두세 줄은 어떤 격자에도 맞는다.
    fn has_enough_lines(&self) -> bool {
        self.0.iter().all(|line| {
            let sum: f64 = line.iter().sum();
            // 세기가 고른 줄이 몇 개 있는 셈인지 센다.
            sum * sum >= MIN_LINES * line.iter().map(|v| v * v).sum::<f64>() && sum > 0.0
        })
    }

    /// 크기 `cell`인 격자에 경계가 모인 정도(0~1). 어디서 시작하든 상관없다.
    fn strength(&self, cell: f64) -> f64 {
        let one = |line: &Vec<f64>| {
            let (re, im, sum) = wave(line, cell);
            if sum > 0.0 { re.hypot(im) / sum } else { 0.0 }
        };
        // 한 축에만 있는 줄무늬는 격자가 아니다.
        self.0.iter().map(one).product::<f64>().sqrt()
    }
}

fn wave(line: &[f64], cell: f64) -> (f64, f64, f64) {
    // 긴 윤곽선 하나가 나머지를 덮지 않도록 누른다.
    let cap = 4.0 * line.iter().sum::<f64>() / line.len().max(1) as f64;
    line.iter()
        .enumerate()
        .fold((0.0, 0.0, 0.0), |(re, im, sum), (x, v)| {
            let (sin, cos) = (TAU * x as f64 / cell).sin_cos();
            let v = v.min(cap);
            (re + v * cos, im + v * sin, sum + v)
        })
}

/// 숨은 격자를 찾는다. 경계가 거의 없거나 그림이 너무 작으면 `None`이다.
pub fn find_grid(im: &RgbaImage) -> Option<Grid> {
    find(&Edges::new(im))
}

fn find(edges: &Edges) -> Option<Grid> {
    let longest = edges.0.iter().map(Vec::len).max()? as f64;
    let (low, high) = (8.0 / longest, 1.0 / MIN_CELL);
    if low >= high || !edges.has_enough_lines() {
        return None;
    }
    // 칸 크기 대신 주파수를 고르게 살핀다. 봉우리의 폭이 `1 / 길이`라 그 1/8씩 옮긴다.
    let step = 1.0 / (longest * 8.0);
    let count = ((high - low) / step) as usize + 2;
    let found: Vec<(f64, f64)> = (0..count)
        .into_par_iter()
        .map(|i| 1.0 / (low + step * i as f64))
        .map(|cell| (cell, edges.strength(cell)))
        .collect();
    let mut peaks: Vec<_> = (0..count)
        .filter(|i| {
            let at = |i: usize| found.get(i).map_or(0.0, |f| f.1);
            at(*i) > 0.0 && at(i.wrapping_sub(1)) <= at(*i) && at(i + 1) < at(*i)
        })
        .map(|i| found[i])
        .collect();
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    // 칸이 8픽셀이면 4픽셀 격자에도 경계가 모인다. 비슷하게 모인 것 가운데 가장 큰 칸이 진짜다.
    let best = peaks.first()?.1;
    let (cell, confidence) = peaks
        .iter()
        .filter(|p| p.1 > best * 0.8)
        .copied()
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    let others = peaks.iter().map(|p| p.0).filter(|c| *c != cell);
    Some(Grid {
        cell,
        confidence,
        candidates: [cell].into_iter().chain(others).take(3).collect(),
    })
}

/// 숨은 격자를 찾아 칸마다 픽셀 하나로 줄인다. `cell`을 주면 그 크기를 그대로 쓴다.
pub fn pixel_snap(im: &RgbaImage, cell: Option<f64>) -> Result<RgbaImage> {
    let edges = Edges::new(im);
    let cell = match cell {
        Some(cell) => {
            let largest = f64::from(im.width().min(im.height()));
            if !(MIN_CELL..=largest).contains(&cell) {
                return Err(AppError::new(ErrorCode::InvalidInput)
                    .with_detail(format!("칸 크기는 {MIN_CELL}~{largest}픽셀입니다")));
            }
            cell
        }
        None => match find(&edges) {
            Some(grid) if grid.confidence >= MIN_CONFIDENCE => grid.cell,
            unsure => {
                let sizes: Vec<_> = unsure
                    .iter()
                    .flat_map(|g| &g.candidates)
                    .map(|c| format!("{c:.1}"))
                    .collect();
                return Err(AppError::new(ErrorCode::GridUncertain).with_detail(
                    if sizes.is_empty() {
                        "후보 없음".into()
                    } else {
                        format!("칸 크기 후보: {}픽셀", sizes.join(", "))
                    },
                ));
            }
        },
    };
    let [cols, rows] = edges.0.map(|line| cuts(&line, cell));
    let mut out = RgbaImage::new(cols.len() as u32 - 1, rows.len() as u32 - 1);
    for (x, y, p) in out.enumerate_pixels_mut() {
        let (x, y) = (x as usize, y as usize);
        *p = vote(im, cols[x]..cols[x + 1], rows[y]..rows[y + 1]);
    }
    Ok(out)
}

/// 칸의 경계. 예상한 자리 근처에서 가장 뚜렷한 경계를 따라가므로 칸 크기가 조금씩 달라도 된다.
fn cuts(line: &[f64], cell: f64) -> Vec<u32> {
    let limit = line.len() as f64;
    let mean = line.iter().sum::<f64>() / limit;
    let window = (cell * 0.35).max(1.0);
    let (re, im, _) = wave(line, cell);
    let mut target = im.atan2(re).rem_euclid(TAU) / TAU * cell;
    let mut out = vec![0];
    // 양 끝의 반 칸보다 좁은 조각은 옆 칸에 붙인다.
    while target < limit - cell / 2.0 {
        let from = (target - window).ceil().max(1.0) as usize;
        let to = ((target + window) as usize).min(line.len() - 1);
        let strongest = (from..=to).max_by(|a, b| line[*a].total_cmp(&line[*b]).then(b.cmp(a)));
        let at = match strongest {
            Some(i) if line[i] > mean * 0.5 => i as f64,
            _ => target,
        };
        if at >= cell / 2.0 {
            out.push(at.round() as u32);
        }
        target = at + cell;
    }
    out.push(line.len() as u32);
    out
}

/// 칸에서 가장 많은 색. 색이 조금씩 흔들려도 되도록 비슷한 색끼리 모아 세고 그 가운데 값을 쓴다.
fn vote(im: &RgbaImage, xs: Range<u32>, ys: Range<u32>) -> Rgba<u8> {
    let mut groups: HashMap<[u8; 3], Vec<[u8; 4]>> = HashMap::new();
    let mut empty = 0;
    for (x, y) in ys.flat_map(|y| xs.clone().map(move |x| (x, y))) {
        let p = im.get_pixel(x, y).0;
        if p[3] == 0 {
            empty += 1;
        } else {
            let group = [p[0] >> 4, p[1] >> 4, p[2] >> 4];
            groups.entry(group).or_default().push(p);
        }
    }
    let visible: usize = groups.values().map(Vec::len).sum();
    // 수가 같으면 어두운 쪽을 골라 결과가 늘 같게 한다.
    let most = groups
        .into_iter()
        .max_by_key(|(group, pixels)| (pixels.len(), Reverse(*group)));
    match most {
        Some((_, pixels)) if visible >= empty => Rgba(std::array::from_fn(|i| {
            let mut channel: Vec<u8> = pixels.iter().map(|p| p[i]).collect();
            let middle = (channel.len() - 1) / 2;
            *channel.select_nth_unstable(middle).1
        })),
        _ => Rgba([0; 4]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::clean_alpha;
    use image::imageops;
    use studio_core::AlphaMode;

    const COLORS: [[u8; 3]; 8] = [
        [20, 16, 32],
        [92, 40, 48],
        [176, 80, 56],
        [232, 168, 96],
        [250, 236, 200],
        [48, 96, 72],
        [96, 160, 88],
        [60, 88, 160],
    ];

    /// 투명한 바탕 위에 윤곽선과 명암, 무늬가 있는 작은 도트 그림.
    fn sprite(w: u32, h: u32, seed: u32) -> RgbaImage {
        let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
        RgbaImage::from_fn(w, h, |x, y| {
            let (dx, dy) = (
                (f64::from(x) + 0.5 - cx) / cx,
                (f64::from(y) + 0.5 - cy) / cy,
            );
            let r = (dx * dx + dy * dy).sqrt();
            if r > 0.95 {
                return Rgba([0; 4]);
            }
            let n = (x / 2 + seed).wrapping_mul(7919) ^ (y / 3 + seed).wrapping_mul(104_729);
            let c = if r > 0.85 {
                0
            } else if n.is_multiple_of(5) {
                5 + (n / 7 % 3) as usize
            } else {
                (1.0 + (dx - dy + 1.4) * 1.3).clamp(1.0, 4.0) as usize
            };
            let [r, g, b] = COLORS[c];
            Rgba([r, g, b, 255])
        })
    }

    /// 칸 크기 `cell`로 키우고 왼쪽 위를 `offset`만큼 잘라 낸다.
    fn enlarge(small: &RgbaImage, cell: f64, offset: f64) -> RgbaImage {
        let side = |n: u32| (f64::from(n) * cell - offset).floor() as u32;
        let at = |p: u32, n: u32| (((f64::from(p) + 0.5 + offset) / cell) as u32).min(n - 1);
        RgbaImage::from_fn(side(small.width()), side(small.height()), |x, y| {
            *small.get_pixel(at(x, small.width()), at(y, small.height()))
        })
    }

    /// 생성 모델의 그림처럼 경계를 흐리고 색을 흔든다.
    fn dirty(im: &RgbaImage, sigma: f32, noise: u32) -> RgbaImage {
        let mut out = imageops::blur(im, sigma);
        for (x, y, p) in out.enumerate_pixels_mut() {
            for (i, c) in p.0[..3].iter_mut().enumerate() {
                let n = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729) ^ i as u32)
                    .wrapping_mul(2_654_435_761)
                    >> 16;
                let d = (n % (2 * noise + 1)) as i32 - noise as i32;
                *c = (i32::from(*c) + d).clamp(0, 255) as u8;
            }
        }
        out
    }

    #[test]
    fn tc_m06_03_cell_size_is_found_within_five_percent() {
        let cells = [2.0, 3.0, 4.0, 5.4, 7.3, 8.0, 10.5, 21.7];
        cells.into_par_iter().for_each(|cell| {
            for (small, offset) in [(sprite(40, 48, 0), 0.0), (sprite(32, 32, 1), cell * 0.4)] {
                let sharp = enlarge(&small, cell, offset);
                let soft = dirty(&sharp, (cell * 0.12) as f32, 6);
                for (name, im) in [("선명", sharp), ("흐림", soft)] {
                    let what = format!("칸 {cell}, 어긋남 {offset:.1}, {name}");
                    let grid = find_grid(&im).expect(&what);
                    let error = (grid.cell - cell).abs() / cell;
                    assert!(error < 0.05, "{what}: {grid:?}");
                    assert!(grid.confidence >= MIN_CONFIDENCE, "{what}: {grid:?}");
                }
            }
        });
    }

    #[test]
    fn tc_m06_03_sharp_grid_gives_the_original_pixels_back() {
        for (cell, offset) in [(4.0, 0.0), (8.0, 0.0), (6.5, 0.0), (8.0, 3.0)] {
            let small = sprite(48, 64, 1);
            let out = pixel_snap(&enlarge(&small, cell, offset), None).unwrap();
            assert_eq!(out.dimensions(), (48, 64), "{cell} {offset}");
            assert!(out == small, "{cell} {offset}");
        }
    }

    #[test]
    fn soft_grid_gives_nearly_the_original_pixels_back() {
        for cell in [6.0, 7.3, 12.0] {
            let small = sprite(48, 64, 2);
            let im = dirty(&enlarge(&small, cell, 0.0), 0.8, 6);
            // 레시피에서도 투명도 정리가 먼저다.
            let im = clean_alpha(&im, 128, AlphaMode::Binary);
            let out = pixel_snap(&im, None).unwrap();
            assert_eq!(out.dimensions(), small.dimensions(), "{cell}");
            let near = |a: &Rgba<u8>, b: &Rgba<u8>| {
                a.0[3] == b.0[3] && a.0.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) <= 24)
            };
            let same = out
                .pixels()
                .zip(small.pixels())
                .filter(|(a, b)| near(a, b))
                .count();
            let share = same as f64 / f64::from(48 * 64);
            assert!(share > 0.97, "{cell}: {share}");
        }
    }

    #[test]
    fn pictures_without_a_grid_are_refused_with_candidates() {
        // 부드러운 그림, 단색, 이미 한 픽셀이 한 칸인 도트.
        let smooth = RgbaImage::from_fn(300, 260, |x, y| {
            let wave = |v: u32, p: f64| ((f64::from(v) / p).sin() * 90.0 + 128.0) as u8;
            Rgba([wave(x + y, 37.0), wave(x, 53.0), wave(y * 2 + x, 91.0), 255])
        });
        let plain = RgbaImage::from_pixel(64, 64, Rgba([9, 9, 9, 255]));
        // 경계가 두 줄뿐이면 어떤 격자에도 맞는다.
        let boxed = RgbaImage::from_fn(100, 160, |x, y| {
            let inside = (20..80).contains(&x) && (10..150).contains(&y);
            Rgba(if inside {
                [x as u8 * 2, y as u8, 80, 255]
            } else {
                [0; 4]
            })
        });
        let mut pictures = vec![
            ("상자".to_owned(), boxed),
            ("부드러움".into(), smooth),
            ("단색".into(), plain),
            ("작음".into(), RgbaImage::new(2, 2)),
        ];
        for (w, h) in [(24, 24), (32, 48), (64, 64), (64, 96), (128, 128)] {
            pictures.extend((0..12).map(|seed| (format!("도트 {w}×{h}"), sprite(w, h, seed))));
        }
        for (name, im) in pictures {
            let e = pixel_snap(&im, None)
                .map(|o| o.dimensions())
                .expect_err(&name);
            assert_eq!(e.code, ErrorCode::GridUncertain, "{name}");
        }
    }

    #[test]
    fn a_given_cell_size_is_used_as_is() {
        let small = sprite(40, 40, 4);
        let im = enlarge(&small, 9.0, 0.0);
        assert!(pixel_snap(&im, Some(9.0)).unwrap() == small);
        for bad in [0.0, 1.0, -3.0, f64::NAN, 400.0] {
            let e = pixel_snap(&im, Some(bad)).map(drop).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput, "{bad}");
        }
    }
}
