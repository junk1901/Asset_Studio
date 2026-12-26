//! 방향별 묶음의 그림이 쓸 만한지, 서로 맞는지 본다. 모두 같은 키로 맞춘 그림을 받는다.

use std::collections::HashMap;

use image::{RgbaImage, imageops};
use serde_json::json;
use studio_core::{Finding, ReferenceAlign, Severity};

use crate::{
    pixel::oklab,
    reference::{silhouette, spread},
};

/// 모양을 견주는 격자의 한 변.
const GRID: usize = 256;
/// 몸통의 가운데가 앞뒤에서 조금 다르게 잡혀도 되는 칸 수.
const SLIDE: i32 = 12;
/// 비스듬한 그림에서는 더 크다. 앞으로 뻗은 물건은 옆 그림의 가운데만 크게 민다.
const WIDE: i32 = 64;

/// 그림 한 장에서 잰 값. 그림은 바로 버려도 된다.
pub struct Measured {
    pub azimuth_deg: f64,
    /// 대상이 있는 칸.
    mask: Vec<bool>,
    top: usize,
    bottom: usize,
    /// 색과 그 색이 차지하는 몫.
    colors: Vec<([f32; 3], f64)>,
    /// 원래 그림에서의 대상의 키와 긴 변(픽셀).
    tall: f64,
    long: f64,
    /// 원래 그림의 높이.
    canvas: u32,
    sharp: Option<f64>,
    pieces: usize,
    /// 원래 그림의 위, 아래, 왼쪽, 오른쪽 끝에 닿은 몫.
    touch: [f64; 4],
}

/// 맞춘 그림 `im`과 맞춘 방법, 맞추기 전 그림의 크기로 잰다.
pub fn measure(
    azimuth_deg: f64,
    im: &RgbaImage,
    align: &ReferenceAlign,
    (width, height): (u32, u32),
) -> Measured {
    let (w, h) = im.dimensions();
    let solid = silhouette(im).into_raw();
    let solid = |i: usize| solid[i] > 0;
    let total = (0..(w * h) as usize).filter(|i| solid(*i)).count();
    let mut seen = vec![false; (w * h) as usize];
    let mut pieces = 0;
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for i in 0..seen.len() {
        let part = spread((w, h), i, &mut seen, &solid);
        // 눈에 보이지 않는 점은 세지 않는다.
        pieces += usize::from(part.len() * 10_000 >= total && !part.is_empty());
        if part.len() * 1000 >= total {
            for at in part {
                let (x, y) = (at as u32 % w, at as u32 / w);
                (left, right) = (left.min(x), right.max(x + 1));
                (top, bottom) = (top.min(y), bottom.max(y + 1));
            }
        }
    }
    let real = |n: u32| f64::from(n) / align.scale;
    let tall = real(bottom.saturating_sub(top));

    let small = imageops::thumbnail(im, GRID as u32, GRID as u32);
    let mask: Vec<bool> = small.pixels().map(|p| p.0[3] >= 128).collect();
    let rows = |y: &usize| mask[y * GRID..(y + 1) * GRID].contains(&true);
    let (first, last) = (
        (0..GRID).find(rows).unwrap_or(0),
        (0..GRID).rfind(rows).unwrap_or(0),
    );

    Measured {
        azimuth_deg,
        top: first,
        bottom: last + 1,
        colors: colors(im),
        tall,
        long: tall.max(real(right.saturating_sub(left))),
        canvas: height,
        sharp: sharp(im),
        pieces,
        touch: touch(im, align, (width, height)),
        mask,
    }
}

/// 원래 그림의 끝줄을 따라가며 대상이 있는 몫을 센다.
fn touch(im: &RgbaImage, a: &ReferenceAlign, (width, height): (u32, u32)) -> [f64; 4] {
    let on = |x: f64, y: f64| {
        let at = |from: f64, v: f64| (from + (v + 0.5) * a.scale) as i64;
        let (x, y) = (at(a.left, x), at(a.top, y));
        let inside = |v: i64| (0..i64::from(a.side)).contains(&v);
        inside(x) && inside(y) && im.get_pixel(x as u32, y as u32).0[3] >= 128
    };
    let (w, h) = (f64::from(width), f64::from(height));
    let share = |n: u32, f: &dyn Fn(f64) -> bool| {
        (0..n).filter(|i| f(f64::from(*i))).count() as f64 / f64::from(n)
    };
    [
        share(width, &|x| on(x, 0.0)),
        share(width, &|x| on(x, h - 1.0)),
        share(height, &|y| on(0.0, y)),
        share(height, &|y| on(w - 1.0, y)),
    ]
}

fn colors(im: &RgbaImage) -> Vec<([f32; 3], f64)> {
    let mut bins: HashMap<[u8; 3], (usize, [u64; 3])> = HashMap::new();
    let mut count = 0;
    for p in im.pixels().step_by(7).filter(|p| p.0[3] > 250) {
        let c = [p.0[0], p.0[1], p.0[2]];
        let bin = bins.entry(c.map(|v| v / 16)).or_default();
        bin.0 += 1;
        for (sum, v) in bin.1.iter_mut().zip(c) {
            *sum += u64::from(v);
        }
        count += 1;
    }
    let share = |n: usize| n as f64 / f64::from(count.max(1));
    bins.into_values()
        .map(|(n, sum)| (oklab(sum.map(|s| (s / n as u64) as u8)), share(n)))
        .collect()
}

/// 선이 날카로운 정도. 색이 바뀌는 곳에서 얼마나 갑자기 바뀌는지라서 무늬가 많고 적은 것과 상관없다.
/// 가장자리는 배경과 섞여 있어 보지 않는다. 대상 안쪽이 한 가지 색이면 알 수 없다.
fn sharp(im: &RgbaImage) -> Option<f64> {
    let small = imageops::thumbnail(im, 512, 512);
    let light = |x: u32, y: u32| {
        let [r, g, b, a] = small.get_pixel(x, y).0.map(f64::from);
        (a > 250.0).then_some(0.299 * r + 0.587 * g + 0.114 * b)
    };
    let (mut bend, mut slope, mut count) = (0.0, 0.0, 0.0);
    for (x, y) in (1..511).flat_map(|y| (1..511).map(move |x| (x, y))) {
        let near = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].map(|(x, y)| light(x, y));
        if let ([Some(l), Some(r), Some(t), Some(b)], Some(c)) = (near, light(x, y)) {
            bend += (l + r + t + b - 4.0 * c).powi(2);
            slope += ((r - l) / 2.0).powi(2) + ((b - t) / 2.0).powi(2);
            count += 1.0;
        }
    }
    (slope > count).then(|| bend / slope)
}

/// 대상의 위쪽, 가운데, 아래쪽 가운데 `rows`가 가장 많은 곳.
fn band(m: &Measured, rows: impl Iterator<Item = usize>) -> &'static str {
    let mut parts = [0; 3];
    for y in rows {
        let at = (y.saturating_sub(m.top)) * 3 / (m.bottom - m.top).max(1);
        parts[at.min(2)] += 1;
    }
    let most = parts.iter().max().copied().unwrap_or(0);
    ["위쪽", "가운데", "아래쪽"][parts.iter().position(|n| *n == most).unwrap_or(0)]
}

/// 마주 보는 그림은 서로 뒤집은 모양이다. 어긋난 몫과 가장 많이 어긋난 곳.
fn opposite(a: &Measured, b: &Measured) -> (f64, &'static str) {
    let turned = |x: usize, y: usize, by: i32| {
        let x = GRID as i32 - 1 - x as i32 + by;
        (0..GRID as i32).contains(&x) && b.mask[y * GRID + x as usize]
    };
    let compare = |by: i32| {
        let (mut and, mut or, mut rows) = (0, 0, vec![]);
        for (i, on) in a.mask.iter().enumerate() {
            let other = turned(i % GRID, i / GRID, by);
            and += usize::from(*on && other);
            or += usize::from(*on || other);
            if *on != other {
                rows.push(i / GRID);
            }
        }
        (1.0 - and as f64 / or.max(1) as f64, rows)
    };
    let best = (-SLIDE..=SLIDE)
        .map(compare)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    best.map_or((0.0, ""), |(off, rows)| (off, band(a, rows.into_iter())))
}

/// 앞뒤와 옆 그림으로 만들 수 있는 가장 큰 모양을 비스듬한 방향에서 보고, 그 밖으로 나온 몫을 잰다.
fn outside(all: &[Measured], view: &Measured) -> Option<(f64, &'static str)> {
    let quarter = view.azimuth_deg.rem_euclid(90.0);
    if quarter < 1.0 || quarter > 89.0 {
        return None;
    }
    let near = |a: f64, b: f64| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() < 1.0;
    // 그 축에서 대상이 있을 수 있는 칸. 두 그림이 있으면 둘 다 있는 곳만 남긴다.
    let axis = |straight: f64| {
        let one = all.iter().find(|m| near(m.azimuth_deg, straight));
        let back = all.iter().find(|m| near(m.azimuth_deg, straight + 180.0));
        if one.is_none() && back.is_none() {
            return None;
        }
        Some(move |c: usize, y: usize| {
            one.is_none_or(|m| m.mask[y * GRID + c])
                && back.is_none_or(|m| m.mask[y * GRID + GRID - 1 - c])
        })
    };
    let (front, side) = (axis(0.0)?, axis(90.0)?);
    let (sin, cos) = view.azimuth_deg.to_radians().sin_cos();
    let mid = (GRID as f64 - 1.0) / 2.0;
    let mut hull = vec![false; GRID * GRID];
    for y in view.top..view.bottom {
        // 옆에서 보면 앞쪽이 화면 왼쪽이다.
        let on = |f: &dyn Fn(usize, usize) -> bool| -> Vec<f64> {
            let at = (0..GRID).filter(|c| f(*c, y));
            at.map(|c| c as f64 - mid).collect()
        };
        let (xs, zs) = (on(&front), on(&side));
        for x in &xs {
            for z in &zs {
                let u = x * cos + z * sin + mid;
                if (0.0..GRID as f64 - 0.5).contains(&u) {
                    hull[y * GRID + u.round() as usize] = true;
                }
            }
        }
    }
    let total = view.mask.iter().filter(|m| **m).count().max(1);
    let missing = |by: i32| -> Vec<usize> {
        let hit = |i: usize| {
            let x = (i % GRID) as i32 + by;
            (0..GRID as i32).contains(&x) && hull[i / GRID * GRID + x as usize]
        };
        let cells = view.mask.iter().enumerate();
        cells
            .filter(|(i, on)| **on && !hit(*i))
            .map(|(i, _)| i / GRID)
            .collect()
    };
    let best = (-WIDE..=WIDE).map(missing).min_by_key(Vec::len)?;
    Some((
        best.len() as f64 / total as f64,
        band(view, best.into_iter()),
    ))
}

/// 다른 그림 어디에도 없는 색이 차지하는 몫. 가장자리에 섞여 우연히 비슷해진 색은 있는 것으로 치지 않는다.
fn strange(all: &[Measured], view: usize) -> f64 {
    let much = |m: &Measured, c: &[f32; 3]| -> f64 {
        let near = |other: &[f32; 3]| {
            let d = [0, 1, 2].map(|i| (c[i] - other[i]).powi(2));
            d.iter().sum::<f32>().sqrt() < 0.08
        };
        let alike = m.colors.iter().filter(|(other, _)| near(other));
        alike.map(|(_, share)| share).sum()
    };
    let me = &all[view];
    let known = |c: &[f32; 3]| {
        let enough = much(me, c) * 0.05;
        let mut others = all.iter().enumerate().filter(|(i, _)| *i != view);
        others.any(|(_, m)| much(m, c) >= enough)
    };
    let mine = me.colors.iter();
    mine.filter(|(c, _)| !known(c))
        .map(|(_, share)| share)
        .sum()
}

/// 고른 값 가운데 가운데. 둘이면 큰 쪽이다.
fn middle(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut all: Vec<_> = values.collect();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied()
}

/// 살펴볼 곳과 그림마다의 점수(100이 가장 좋다). 어느 그림인지는 `evidence.azimuths`에 있다.
pub fn check(all: &[Measured]) -> (Vec<Finding>, Vec<u32>) {
    let mut found = vec![];
    let mut scores = vec![100_u32; all.len()];
    let mut tell = |rule: &str, severity, views: &[usize], value: f64, message: String| {
        let azimuths: Vec<_> = views.iter().map(|i| all[*i].azimuth_deg).collect();
        found.push(Finding {
            rule_id: format!("reference.{rule}"),
            rule_version: 1,
            severity,
            message,
            evidence: json!({ "azimuths": azimuths, "value": value }),
        });
    };
    let percent = |v: f64| (v * 100.0).round();
    use Severity::{Info, Warn};

    for (i, m) in all.iter().enumerate() {
        let mut flaw = |cost: u32, rule: &str, value: f64, message: String| {
            scores[i] = scores[i].saturating_sub(cost);
            tell(rule, Warn, &[i], value, message);
        };
        let long = m.long.round();
        let small = long < 512.0;
        if small {
            let cost = if long < 256.0 { 50 } else { 20 };
            let text = "그림 속 대상이 작습니다. 512픽셀보다 크면 더 또렷한 3D가 나옵니다.";
            flaw(cost, "resolution", long, text.into());
        }
        let others = all.iter().enumerate().filter(|(j, _)| *j != i);
        let usual = middle(others.filter_map(|(_, m)| m.sharp));
        // 작은 그림은 키우면 늘 흐리다.
        if let Some(rate) = m.sharp.zip(usual).map(|(mine, usual)| mine / usual)
            && !small
            && rate < 0.5
        {
            let text = "다른 그림보다 흐립니다. 더 또렷한 그림이 있으면 바꾸세요.";
            flaw(25, "blur", rate, text.into());
        }
        let around = m.touch.iter().sum::<f64>() / 4.0;
        // 네 변에 모두 닿으면 여백만 잘라 낸 그림이다.
        let cut = m.touch.iter().any(|t| *t > 0.02) && m.touch.contains(&0.0);
        if around > 0.5 {
            let text = "배경이 남아 있는 것 같습니다. 그림을 눌러 배경을 지우고 다시 맞추세요.";
            flaw(40, "background", around, text.into());
        } else if cut {
            let names = ["위", "아래", "왼쪽", "오른쪽"];
            let at = (0..4).max_by(|a, b| m.touch[*a].total_cmp(&m.touch[*b]));
            let at = at.unwrap_or(0);
            let text = format!(
                "대상이 그림의 {} 끝에 닿아 있습니다. 잘린 곳이 없는지 보세요.",
                names[at]
            );
            flaw(25, "cropped", m.touch[at], text);
        }
        if m.pieces > 3 {
            let text = format!(
                "떨어진 조각이 {}개 있습니다. 배경이 덜 지워지지 않았는지 보세요.",
                m.pieces - 1
            );
            flaw(10, "fragment", m.pieces as f64, text);
        }
    }

    for (i, m) in all.iter().enumerate() {
        // 크기가 다른 그림은 다르게 그린 것이 당연하다.
        let same = all.iter().filter(|o| o.canvas == m.canvas);
        let usual = middle(same.map(|o| o.tall)).unwrap_or(m.tall);
        let off = m.tall / usual - 1.0;
        if off.abs() > 0.03 {
            let (how, did) = if off < 0.0 {
                ("작게", "키웠")
            } else {
                ("크게", "줄였")
            };
            let text = format!(
                "키가 다른 그림보다 {}% {how} 그려져 있어 맞추면서 {did}습니다. 머리나 발이 빠지지 않았는지 보세요.",
                percent(off.abs())
            );
            tell("height", Info, &[i], off, text);
        }
        for (j, other) in all.iter().enumerate().skip(i + 1) {
            if ((other.azimuth_deg - m.azimuth_deg).abs() - 180.0).abs() >= 1.0 {
                continue;
            }
            let (off, at) = opposite(m, other);
            if off > 0.07 {
                let text = format!(
                    "{at} 모양이 서로 다릅니다({}%). 마주 보는 두 그림은 뒤집으면 같은 모양이어야 합니다. 빠진 물건, 다른 자세, 잘못 고른 방향이 없는지 보세요.",
                    percent(off)
                );
                tell("opposite", Warn, &[i, j], off, text);
            }
        }
        if let Some((off, at)) = outside(all, m).filter(|(off, _)| *off > 0.04) {
            let text = format!(
                "{at} 모양이 앞이나 옆에서 본 그림과 맞지 않습니다({}%). 자세와 방향이 맞는지 보세요.",
                percent(off)
            );
            tell("outside", Warn, &[i], off, text);
        }
        let new = strange(all, i);
        if all.len() > 1 && new > 0.1 {
            let text =
                "다른 그림에 없는 색이나 밝기가 많습니다. 옷이나 물건의 색이 다르지 않은지 보세요.";
            tell("color", Warn, &[i], new, text.into());
        }
    }
    (found, scores)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::{find, height, place};
    use image::Rgba;
    use rayon::prelude::*;

    /// 타원체를 모아 만든 인형. 가운데 `(x, y, z)`와 반지름, 색이다. +x가 대상의 왼쪽, +z가 앞이다.
    #[derive(Clone)]
    struct Doll(Vec<([f64; 3], [f64; 3], [u8; 3])>);

    const SKIN: [u8; 3] = [240, 200, 170];
    const RED: [u8; 3] = [200, 30, 40];

    fn doll() -> Doll {
        Doll(vec![
            ([0.0, 0.12, 0.0], [0.09, 0.12, 0.1], SKIN),
            ([0.0, 0.42, 0.0], [0.14, 0.22, 0.09], [40, 70, 170]),
            ([-0.07, 0.8, 0.0], [0.06, 0.2, 0.06], [50, 45, 50]),
            ([0.07, 0.8, 0.0], [0.06, 0.2, 0.06], [50, 45, 50]),
            ([-0.2, 0.4, 0.02], [0.05, 0.18, 0.05], SKIN),
            ([0.2, 0.4, 0.02], [0.05, 0.18, 0.05], SKIN),
            // 오른손에 든 막대. 앞으로 뻗어 있다.
            ([-0.24, 0.56, 0.16], [0.03, 0.03, 0.2], RED),
        ])
    }

    /// `size`는 키이고 나머지는 여백이다. 흰 배경에 그린다.
    fn draw(doll: &Doll, azimuth: f64, size: f64) -> RgbaImage {
        let (sin, cos) = azimuth.to_radians().sin_cos();
        let mut parts = doll.0.clone();
        // 카메라에서 먼 것부터 그린다.
        let depth = |p: &([f64; 3], [f64; 3], [u8; 3])| p.0[0] * sin + p.0[2] * cos;
        parts.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
        RgbaImage::from_fn(700, 900, |x, y| {
            let mut color = [255.0; 3];
            for (at, r, c) in &parts {
                let wide = (r[0] * cos).hypot(r[2] * sin);
                let u = 350.0 + (at[0] * cos - at[2] * sin) * size;
                let v = 850.0 - (1.0 - at[1]) * size;
                let (dx, dy) = (
                    (f64::from(x) - u) / (wide * size),
                    (f64::from(y) - v) / (r[1] * size),
                );
                let near = (1.0 - dx.hypot(dy)) * wide.min(r[1]) * size;
                let a = (near + 0.5).clamp(0.0, 1.0);
                for (out, c) in color.iter_mut().zip(c) {
                    *out = *out * (1.0 - a) + f64::from(*c) * a;
                }
            }
            let [r, g, b] = color.map(|v| v.round() as u8);
            Rgba([r, g, b, 255])
        })
    }

    fn judge(pictures: Vec<(f64, RgbaImage)>) -> (Vec<Finding>, Vec<u32>) {
        let sizes: Vec<_> = pictures.iter().map(|(_, im)| im.dimensions()).collect();
        let turns: Vec<_> = pictures.iter().map(|(a, _)| *a).collect();
        let all: Vec<_> = pictures
            .into_par_iter()
            .map(|(_, im)| find(im).unwrap())
            .collect();
        let tall = height(&all);
        let all: Vec<_> = all
            .par_iter()
            .zip(turns.par_iter().zip(sizes))
            .map(|(s, (a, size))| {
                let (im, op) = place(s, tall);
                measure(*a, &im, &op, size)
            })
            .collect();
        check(&all)
    }

    fn around(step: f64) -> Vec<(f64, RgbaImage)> {
        let count = (360.0 / step) as u32;
        (0..count)
            .into_par_iter()
            .map(|i| f64::from(i) * step)
            .map(|a| (a, draw(&doll(), a, 800.0)))
            .collect()
    }

    fn told(found: &[Finding]) -> Vec<(&str, Vec<f64>)> {
        let views = |f: &Finding| serde_json::from_value(f.evidence["azimuths"].clone()).unwrap();
        found
            .iter()
            .map(|f| (f.rule_id.trim_start_matches("reference."), views(f)))
            .collect()
    }

    #[test]
    fn a_matching_set_is_quiet() {
        for step in [90.0, 45.0] {
            let (found, scores) = judge(around(step));
            assert_eq!(told(&found), [], "{step} {found:?}");
            assert!(scores.iter().all(|s| *s == 100));
        }
    }

    #[test]
    fn tc_m20_03_flaws_cost_points_with_their_reason() {
        let mut blurred = around(90.0);
        blurred[2].1 = imageops::blur(&blurred[2].1, 6.0);
        let mut cropped = around(90.0);
        cropped[1].1 = imageops::crop_imm(&cropped[1].1, 0, 0, 700, 700).to_image();
        let mut tiny = around(90.0);
        for (_, im) in &mut tiny {
            *im = imageops::thumbnail(im, 175, 225);
        }
        // 모서리만 둥글게 잘린 흰 종이.
        let mut card = around(90.0);
        for (x, y, p) in card[3].1.enumerate_pixels_mut() {
            if x.min(699 - x) + y.min(899 - y) < 60 {
                p.0[3] = 0;
            }
        }
        for (set, rule, at, score) in [
            (blurred, "blur", 2, 75),
            (cropped, "cropped", 1, 75),
            (tiny, "resolution", 0, 50),
            (card, "background", 3, 60),
        ] {
            let azimuth = set[at].0;
            let (found, scores) = judge(set);
            assert!(
                told(&found).contains(&(rule, vec![azimuth])),
                "{rule} {found:?}"
            );
            assert_eq!(scores[at], score, "{rule} {found:?}");
        }
    }

    #[test]
    fn tc_m20_04_a_changed_picture_is_named_with_what_changed() {
        let with = |change: &dyn Fn(&mut Doll), size: f64| {
            let mut other = doll();
            change(&mut other);
            let mut set = around(90.0);
            set[1].1 = draw(&other, 90.0, size);
            let (found, _) = judge(set);
            (
                told(&found)
                    .iter()
                    .map(|(r, v)| (r.to_string(), v.clone()))
                    .collect::<Vec<_>>(),
                found,
            )
        };
        let pair = vec![90.0, 270.0];
        let (names, _) = with(&|_| (), 752.0);
        assert_eq!(names, [("height".into(), vec![90.0])]);

        let (names, _) = with(&|d| d.0[1].2 = [30, 150, 60], 800.0);
        assert_eq!(names, [("color".into(), vec![90.0])]);

        let (names, found) = with(&|d| d.0.truncate(6), 800.0);
        assert_eq!(names, [("opposite".into(), pair.clone())]);
        assert!(found[0].message.starts_with("가운데 모양"), "{found:?}");

        // 다리를 앞으로 내민 자세.
        let (names, found) = with(&|d| d.0[2].0[2] = 0.12, 800.0);
        assert_eq!(names, [("opposite".into(), pair)]);
        assert!(found[0].message.starts_with("아래쪽 모양"), "{found:?}");
    }

    #[test]
    fn a_slanted_picture_is_checked_against_the_straight_ones() {
        // 앞으로 길게 뻗은 창. 앞이 어느 쪽인지 틀리면 비스듬한 그림에서 밖으로 나온다.
        let mut spear = doll();
        spear.0[6] = ([-0.24, 0.45, 0.4], [0.05, 0.05, 0.45], RED);
        let turns = [0.0, 45.0, 90.0, 135.0, 180.0, 270.0];
        let set = turns.map(|a| (a, draw(&spear, a, 380.0)));
        let (found, _) = judge(set.into());
        let rules: Vec<_> = told(&found).into_iter().map(|(rule, _)| rule).collect();
        assert!(rules.iter().all(|r| *r == "resolution"), "{found:?}");

        let mut set = around(90.0);
        let mut other = doll();
        other.0[5].0[0] = 0.4;
        set.push((45.0, draw(&other, 45.0, 800.0)));
        let (found, _) = judge(set);
        assert_eq!(told(&found), [("outside", vec![45.0])]);
    }
}
