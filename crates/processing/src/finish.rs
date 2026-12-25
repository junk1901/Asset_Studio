//! 팔레트에 맞춘 도트를 다듬는 선택 단계. 모두 도트 하나가 픽셀 하나일 때 쓴다.

use std::collections::HashMap;

use image::{Rgba, RgbaImage};
use studio_core::Result;

use crate::pixel::{check_palette, nearest_in, oklab};

/// 4×4 정렬 디더링의 문턱값. 자리만으로 정해지므로 프레임이 바뀌어도 무늬가 흔들리지 않는다.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

/// 팔레트에 없는 색을 가까운 두 색의 무늬로 나타낸다. 팔레트에 있는 색은 그대로 둔다. `strength`는
/// 0~100이고, 작을수록 원래 색에 아주 가까운 곳은 무늬 없이 둔다.
pub fn dither(im: &RgbaImage, palette: &[[u8; 3]], strength: u8) -> Result<RgbaImage> {
    check_palette(palette)?;
    let lab: Vec<_> = palette.iter().map(|c| oklab(*c)).collect();
    // 색마다 가장 가까운 색, 섞을 색, 섞는 비율(0~0.5).
    let mut known: HashMap<[u8; 3], (usize, usize, f32)> = HashMap::new();
    let mut out = im.clone();
    for (x, y, p) in out.enumerate_pixels_mut() {
        let [r, g, b, a] = p.0;
        if a == 0 {
            *p = Rgba([0; 4]);
            continue;
        }
        let (near, far, mix) = *known.entry([r, g, b]).or_insert_with_key(|c| {
            let want = oklab(*c);
            let near = nearest_in(want, &lab);
            // 부족한 만큼 반대쪽으로 넘어간 자리에서 가장 가까운 색과 섞는다.
            let beyond = std::array::from_fn(|i| want[i] * 2.0 - lab[near][i]);
            let far = nearest_in(beyond, &lab);
            let (all, part) = (distance(lab[near], lab[far]), distance(want, lab[near]));
            let mix = if near == far {
                0.0
            } else {
                (part / all).min(0.5)
            };
            (near, far, mix * f32::from(strength.min(100)) / 100.0)
        });
        let limit = (f32::from(BAYER[y as usize % 4][x as usize % 4]) + 0.5) / 16.0;
        let [r, g, b] = palette[if mix > limit { far } else { near }];
        *p = Rgba([r, g, b, a]);
    }
    Ok(out)
}

/// 이웃한 여덟 칸의 자리. 그림 밖은 뺀다.
fn around(im: &RgbaImage, x: u32, y: u32) -> impl Iterator<Item = (u32, u32)> {
    let (w, h) = im.dimensions();
    let near = move |at: u32, end: u32| at.saturating_sub(1)..(at + 2).min(end);
    near(y, h)
        .flat_map(move |ny| near(x, w).map(move |nx| (nx, ny)))
        .filter(move |at| *at != (x, y))
}

/// 여덟 방향에 같은 색이 하나도 없는 픽셀을 이웃에 가장 많은 색으로 바꾼다.
pub fn despeckle(im: &RgbaImage) -> RgbaImage {
    let mut out = im.clone();
    for (x, y, p) in im.enumerate_pixels() {
        let mut counts: Vec<([u8; 4], usize)> = vec![];
        for (nx, ny) in around(im, x, y) {
            let c = im.get_pixel(nx, ny).0;
            match counts.iter_mut().find(|(k, _)| *k == c) {
                Some((_, n)) => *n += 1,
                None => counts.push((c, 1)),
            }
        }
        if counts.iter().any(|(c, _)| *c == p.0) {
            continue;
        }
        // 수가 같으면 색의 값으로 정해 언제나 같은 결과를 낸다.
        if let Some((c, _)) = counts.into_iter().max_by_key(|(c, n)| (*n, *c)) {
            out.put_pixel(x, y, Rgba(c));
        }
    }
    out
}

/// 보이는 픽셀에서 가장 어두운 색. 외곽선 색을 정하지 않았을 때 쓴다.
pub fn darkest<'a>(images: impl IntoIterator<Item = &'a RgbaImage>) -> Option<[u8; 3]> {
    let mut seen = std::collections::BTreeSet::new();
    for im in images {
        seen.extend(im.pixels().filter(|p| p.0[3] > 0).map(|p| {
            let [r, g, b, _] = p.0;
            [r, g, b]
        }));
    }
    seen.into_iter()
        .min_by(|a, b| oklab(*a)[0].total_cmp(&oklab(*b)[0]))
}

/// 그림의 바깥쪽 한 픽셀에 선을 두른다. 상하좌우로 닿은 투명한 자리만 칠한다.
pub fn outline(im: &RgbaImage, [r, g, b]: [u8; 3]) -> RgbaImage {
    let mut out = im.clone();
    for (x, y, p) in im.enumerate_pixels() {
        let touches = |(nx, ny): (u32, u32)| (nx == x || ny == y) && im.get_pixel(nx, ny).0[3] > 0;
        if p.0[3] == 0 && around(im, x, y).any(touches) {
            out.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    out
}

/// 프레임 사이의 깜빡임을 줄인다. `tolerance`(OKLab 거리의 100배)보다 작은 색 변화는 앞 프레임의 색을
/// 이어 쓰고, 이웃은 그대로인데 한 픽셀만 한 프레임 동안 달라졌다 돌아오면 없앤다.
pub fn stabilize(frames: &mut [RgbaImage], tolerance: u8) {
    let limit = f32::from(tolerance) / 100.0;
    let same = |a: &Rgba<u8>, b: &Rgba<u8>| {
        let ([r, g, b1, a1], [r2, g2, b2, a2]) = (a.0, b.0);
        a == b || (a1 == a2 && distance(oklab([r, g, b1]), oklab([r2, g2, b2])) <= limit)
    };
    // 튄 픽셀을 먼저 없애야 돌아온 색이 앞 프레임과 이어진다.
    for t in 1..frames.len().saturating_sub(1) {
        let (before, rest) = frames.split_at_mut(t);
        let (now, after) = rest.split_at_mut(1);
        let (old, now, next) = (&before[t - 1], &mut now[0], &after[0]);
        let changed = |x, y| !same(now.get_pixel(x, y), old.get_pixel(x, y));
        let blips: Vec<_> = (0..now.height())
            .flat_map(|y| (0..now.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                changed(x, y)
                    && same(old.get_pixel(x, y), next.get_pixel(x, y))
                    && !around(now, x, y).any(|(x, y)| changed(x, y))
            })
            .collect();
        for (x, y) in blips {
            now.put_pixel(x, y, *old.get_pixel(x, y));
        }
    }
    for t in 1..frames.len() {
        let (before, now) = frames.split_at_mut(t);
        for (old, p) in before[t - 1].pixels().zip(now[0].pixels_mut()) {
            if same(old, p) {
                *p = *old;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::tests::Dice;

    /// 글자마다 색 하나인 그림. `.`은 투명이다.
    fn art(rows: &[&str]) -> RgbaImage {
        let w = rows[0].len() as u32;
        RgbaImage::from_fn(w, rows.len() as u32, |x, y| {
            Rgba(match rows[y as usize].as_bytes()[x as usize] {
                b'k' => [0, 0, 0, 255],
                b'g' => [128, 128, 128, 255],
                b'w' => [255, 255, 255, 255],
                b'r' => [200, 0, 0, 255],
                _ => [0; 4],
            })
        })
    }

    #[test]
    fn tc_m06_05_dither_matches_the_reference() {
        let palette = [[0, 0, 0], [255, 255, 255]];
        // 회색(OKLab 밝기 0.60)은 흰색과 검은색을 6:4로 섞는다.
        let made = dither(&art(&["gggg"; 4]), &palette, 100).unwrap();
        assert_eq!(made, art(&["kwkw", "wkww", "kwkw", "wwwk"]));
        assert_eq!(
            dither(&art(&["gggg"; 4]), &palette, 0).unwrap(),
            art(&["wwww"; 4])
        );
        // 팔레트에 있는 색과 투명한 곳에는 무늬가 생기지 않는다.
        let exact = art(&["kkww", ".kw.", "kkww", "wwkk"]);
        assert_eq!(dither(&exact, &palette, 100).unwrap(), exact);
        assert!(dither(&exact, &[], 100).is_err());
    }

    #[test]
    fn tc_m06_05_despeckle_matches_the_reference() {
        let made = despeckle(&art(&[
            "wwwwwk", "wrwwkw", // r은 혼자라 사라지고, 대각선은 남는다
            "wwwkww", "......", "..r...", // 투명한 곳에 뜬 점도 사라진다
            "......",
        ]));
        let want = art(&["wwwwwk", "wwwwkw", "wwwkww", "......", "......", "......"]);
        assert_eq!(made, want);
        assert_eq!(despeckle(&want), want);
        let one = art(&["r"]);
        assert_eq!(despeckle(&one), one);
    }

    #[test]
    fn tc_m06_05_outline_matches_the_reference() {
        let im = art(&[".....", "..w..", ".wrw.", ".....", "....."]);
        let made = outline(&im, [0, 0, 0]);
        assert_eq!(made, art(&["..k..", ".kwk.", "kwrwk", ".kkk.", "....."]));
        assert_eq!(darkest([&im]), Some([200, 0, 0]));
        assert_eq!(darkest([&art(&["..."])]), None);
    }

    #[test]
    fn tc_m06_06_noise_stops_but_movement_stays() {
        let mut dice = Dice(7);
        let square =
            |t: u32, x: u32, y: u32| (t * 3..t * 3 + 6).contains(&x) && (4..10).contains(&y);
        let clean: Vec<_> = (0..6)
            .map(|t| {
                RgbaImage::from_fn(32, 32, |x, y| {
                    Rgba(if square(t, x, y) {
                        [220, 40, 40, 255]
                    } else {
                        [90, 120, 90, 255]
                    })
                })
            })
            .collect();
        let mut noisy = clean.clone();
        for im in &mut noisy {
            for (.., p) in im.enumerate_pixels_mut() {
                for c in &mut p.0[..3] {
                    *c = *c - 3 + dice.roll(7) as u8;
                }
            }
        }
        // 한 픽셀만 잠깐 튀는 점
        noisy[2].put_pixel(28, 28, Rgba([255, 255, 255, 255]));
        let changes = |frames: &[RgbaImage], moving: bool| -> usize {
            (1..frames.len())
                .map(|t| {
                    let t32 = t as u32;
                    frames[t]
                        .enumerate_pixels()
                        .filter(|(x, y, p)| {
                            let moved = square(t32, *x, *y) != square(t32 - 1, *x, *y);
                            moved == moving && *p != frames[t - 1].get_pixel(*x, *y)
                        })
                        .count()
                })
                .sum()
        };
        let mut made = noisy.clone();
        stabilize(&mut made, 4);
        assert!(changes(&noisy, false) > 4000);
        assert_eq!(changes(&made, false), 0, "멈춘 곳은 바뀌지 않는다");
        assert_eq!(
            changes(&made, true),
            changes(&clean, true),
            "움직임은 그대로다"
        );
        // 바뀐 뒤 그대로인 픽셀은 지우지 않는다.
        let mut blink = vec![
            art(&["www"; 3]),
            art(&["www", "wrw", "www"]),
            art(&["www", "wrw", "www"]),
        ];
        let same = blink.clone();
        stabilize(&mut blink, 4);
        assert_eq!(blink, same);
    }
}
