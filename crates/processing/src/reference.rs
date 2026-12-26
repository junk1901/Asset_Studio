//! 여러 방향에서 본 그림의 키와 발 위치를 맞춘다.

use image::{GrayImage, ImageBuffer, Luma, Rgba, RgbaImage, imageops};
use studio_core::{AppError, ErrorCode, ReferenceAlign, Result};

/// 맞춘 그림의 한 변.
pub const SIDE: u32 = 2048;
/// 네 변에 비워 두는 폭(8%).
pub const MARGIN: u32 = 164;

/// 그림에서 찾은 대상. `image`의 배경은 투명하다.
pub struct Subject {
    image: RgbaImage,
    /// 단색 배경을 지웠다.
    cut: bool,
    top: u32,
    bottom: u32,
    /// 몸통의 가로 가운데. 뻗은 팔이나 무기에 끌려가지 않는다.
    center: f64,
    /// 가운데에서 가장 먼 끝까지의 거리.
    reach: f64,
}

impl Subject {
    fn tall(&self) -> f64 {
        f64::from(self.bottom + 1 - self.top)
    }
}

/// 대상인 곳이 255인 마스크.
pub fn silhouette(im: &RgbaImage) -> GrayImage {
    GrayImage::from_fn(im.width(), im.height(), |x, y| {
        Luma([if im.get_pixel(x, y).0[3] >= 128 {
            255
        } else {
            0
        }])
    })
}

/// 네 이웃으로 이어진 곳을 모은다. 이미 본 곳은 건너뛴다.
pub(crate) fn spread(
    (w, h): (u32, u32),
    from: usize,
    seen: &mut [bool],
    inside: &impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut found = vec![];
    if !seen[from] && inside(from) {
        seen[from] = true;
        found.push(from);
    }
    let (w, h) = (w as usize, h as usize);
    let mut next = 0;
    while let Some(&at) = found.get(next) {
        next += 1;
        let (x, y) = (at % w, at / w);
        let around = [
            (x > 0).then(|| at - 1),
            (x + 1 < w).then(|| at + 1),
            (y > 0).then(|| at - w),
            (y + 1 < h).then(|| at + w),
        ];
        for to in around.into_iter().flatten() {
            if !seen[to] && inside(to) {
                seen[to] = true;
                found.push(to);
            }
        }
    }
    found
}

/// 배경색에서 떨어진 정도. 채널 가운데 가장 큰 차이다.
fn apart(p: Rgba<u8>, back: [u8; 3]) -> u8 {
    let d = |c: usize| p.0[c].abs_diff(back[c]);
    d(0).max(d(1)).max(d(2))
}

/// JPEG의 얼룩은 넘기고 옅은 색의 옷은 남기는 정도.
const SAME: u8 = 24;
/// 배경이 고를 때 쓰는 정도. 밝은 배경에 선 캐릭터의 옅은 살색까지 지우지 않는다. 24로 지우면 팔다리가 사라진다.
const SAME_FLAT: u8 = 8;
/// 테두리의 99%가 배경색에서 이만큼 안에 있으면 고른 배경이다. 압축한 영상도 2를 넘지 않는다.
const FLAT: u8 = 3;

/// 단색 배경을 지운 뒤 남아도 되는 티끌의 수. 옅은 무늬가 있던 배경은 수백 개가 남는다.
const DUST: usize = 20;
/// 고른 배경에는 압축 얼룩이 잘게 많이 남으므로 티끌의 수가 아니라 넓이로 가린다. 얼룩은 1%를 넘지 않고 무늬는 2%를
/// 넘는다.
const DUST_FLAT: f64 = 0.015;

/// 테두리가 한 가지 색이면 테두리에서 이어진 그 색을 지운다. 아니면 없다. 고른 배경이었는지도 함께 준다.
fn cut_flat(im: &RgbaImage) -> Option<(RgbaImage, bool)> {
    let (w, h) = im.dimensions();
    let pixel = |i: usize| *im.get_pixel(i as u32 % w, i as u32 / w);
    let edge: Vec<usize> = (0..w * h)
        .filter(|i| {
            let (x, y) = (i % w, i / w);
            x == 0 || y == 0 || x + 1 == w || y + 1 == h
        })
        .map(|i| i as usize)
        .collect();
    let back = [0, 1, 2].map(|c| {
        let mut all: Vec<u8> = edge.iter().map(|&i| pixel(i).0[c]).collect();
        *all.select_nth_unstable(edge.len() / 2).1
    });
    let within = |far: u8| {
        let near = edge.iter().filter(|&&i| apart(pixel(i), back) <= far);
        near.count() as f64 / edge.len() as f64
    };
    let flat = within(FLAT) >= 0.99;
    let limit = if flat { SAME_FLAT } else { SAME };
    let same = |i: usize| apart(pixel(i), back) <= limit;
    if within(SAME) < 0.8 {
        return None;
    }
    let mut empty = vec![false; (w * h) as usize];
    for &i in &edge {
        spread((w, h), i, &mut empty, &same);
    }
    let mut out = im.clone();
    for (x, y, p) in out.enumerate_pixels_mut() {
        if empty[(y * w + x) as usize] {
            *p = Rgba([0; 4]);
            continue;
        }
        // 가장자리에는 배경색이 섞여 있다. 섞인 만큼 투명하게 하고 색에서 뺀다.
        let (mut full, mut edge) = (apart(*p, back), false);
        for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                edge |= empty[(ny * w + nx) as usize];
                full = full.max(apart(*im.get_pixel(nx, ny), back));
            }
        }
        if edge && full > 0 {
            let a = f32::from(apart(*p, back)) / f32::from(full);
            for (c, back) in back.into_iter().enumerate() {
                let back = f32::from(back);
                p.0[c] = ((f32::from(p.0[c]) - back) / a + back).round() as u8;
            }
            p.0[3] = (a * 255.0).round() as u8;
        }
    }
    Some((out, flat))
}

/// 그림에서 대상을 찾는다. 투명한 곳이 없으면 단색 배경을 지운다.
pub fn find(im: RgbaImage) -> Result<Subject> {
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    let (w, h) = im.dimensions();
    let clear = im.pixels().filter(|p| p.0[3] < 128).count();
    let cut = clear * 100 < (w * h) as usize;
    let left_over = "배경이 남아 있어 모양을 알 수 없습니다. 배경을 먼저 지워 주세요";
    let (image, flat) = if !cut {
        (im, false)
    } else if let Some(made) = cut_flat(&im) {
        made
    } else {
        return bad(left_over);
    };
    let mask = silhouette(&image).into_raw();
    let solid = |i: usize| mask[i] > 0;
    let total = mask.iter().filter(|m| **m > 0).count();
    // 티끌은 그림에 남겨 두지만 키를 잴 때는 보지 않는다.
    let mut seen = vec![false; mask.len()];
    let mut body = vec![false; mask.len()];
    let (mut dust, mut dust_area) = (0, 0);
    for i in 0..mask.len() {
        let part = spread((w, h), i, &mut seen, &solid);
        if part.len() * 1000 >= total {
            for at in part {
                body[at] = true;
            }
        } else if !part.is_empty() {
            dust += 1;
            dust_area += part.len();
        }
    }
    let dirty = match flat {
        true => dust_area as f64 > total as f64 * DUST_FLAT,
        false => dust > DUST,
    };
    if cut && dirty {
        return bad(left_over);
    }
    let spots = || {
        let at = body.iter().enumerate().filter(|(_, b)| **b);
        at.map(|(i, _)| (i as u32 % w, i as u32 / w))
    };
    let (Some(top), Some(bottom)) = (spots().map(|p| p.1).min(), spots().map(|p| p.1).max()) else {
        return bad("그림이 비어 있습니다");
    };
    let left = f64::from(spots().map(|p| p.0).min().unwrap_or(0));
    let right = f64::from(spots().map(|p| p.0).max().unwrap_or(0) + 1);
    let tall = bottom + 1 - top;
    let trunk = top + tall * 3 / 10..=top + tall * 7 / 10;
    let (mut sum, mut count) = (0.0, 0.0);
    for (x, _) in spots().filter(|p| trunk.contains(&p.1)) {
        sum += f64::from(x) + 0.5;
        count += 1.0;
    }
    let center = if count > 0.0 {
        sum / count
    } else {
        (left + right) / 2.0
    };
    Ok(Subject {
        image,
        cut,
        top,
        bottom,
        center,
        reach: (center - left).max(right - center),
    })
}

/// 모두 함께 쓸 키. 가장 넓은 그림도 여백을 넘지 않는다.
pub fn height(all: &[Subject]) -> f64 {
    let room = f64::from(SIDE - 2 * MARGIN);
    all.iter()
        .map(|s| s.tall() * room / 2.0 / s.reach)
        .fold(room, f64::min)
}

/// 키를 `height`로 맞추고 발을 기준선에, 몸통을 가운데에 놓는다.
pub fn place(s: &Subject, height: f64) -> (RgbaImage, ReferenceAlign) {
    let scale = height / s.tall();
    let left = f64::from(SIDE) / 2.0 - s.center * scale;
    let top = f64::from(SIDE - MARGIN) - f64::from(s.bottom + 1) * scale;
    // 보이는 곳만 잘라 바꾼다. 큰 그림의 작은 대상을 키울 때 메모리가 넘치지 않는다.
    let span = |from: f64, len: u32| {
        let a = (-from / scale).floor().max(0.0) as u32;
        let b = ((f64::from(SIDE) - from) / scale).ceil() as u32;
        (a, b.min(len) - a)
    };
    let (x, w) = span(left, s.image.width());
    let (y, h) = span(top, s.image.height());
    // 투명한 곳의 색이 번지지 않게 투명한 만큼 곱해 두고 바꾼다.
    let part = ImageBuffer::from_fn(w, h, |dx, dy| {
        let [r, g, b, a] = s.image.get_pixel(x + dx, y + dy).0.map(u32::from);
        Rgba([r * a, g * a, b * a, a * 257].map(|v| v as u16))
    });
    let to = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
    let part = imageops::resize(&part, to(w), to(h), imageops::FilterType::CatmullRom);
    let part = RgbaImage::from_fn(part.width(), part.height(), |x, y| {
        let [r, g, b, a] = part.get_pixel(x, y).0.map(f64::from);
        let a = a / 257.0;
        if a < 0.5 {
            return Rgba([0; 4]);
        }
        Rgba([r / a, g / a, b / a, a].map(|v| v.round() as u8))
    });
    let mut out = RgbaImage::new(SIDE, SIDE);
    let at = |from: f64, skip: u32| (from + f64::from(skip) * scale).round() as i64;
    imageops::replace(&mut out, &part, at(left, x), at(top, y));
    let done = ReferenceAlign {
        side: SIDE,
        scale,
        left,
        top,
        cut: s.cut,
    };
    (out, done)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 머리와 몸통이 있고 한쪽으로 막대를 든 사람. `size`는 키이고 `(ox, oy)`는 그림 안의 자리다.
    fn inside(size: f64, (ox, oy): (f64, f64), x: f64, y: f64) -> bool {
        let (u, v) = ((x - ox) / size, (y - oy) / size);
        let head = (u / 0.12).powi(2) + ((v - 0.12) / 0.12).powi(2) <= 1.0;
        let body = u.abs() <= 0.15 && (0.2..=1.0).contains(&v);
        let stick = (0.0..=0.35).contains(&u) && (0.4..=0.44).contains(&v);
        head || body || stick
    }

    /// 가장자리가 부드러운 그림. 한 픽셀을 16곳에서 재서 섞는다. `back`이 없으면 배경이 투명하다.
    fn person(
        (w, h): (u32, u32),
        size: f64,
        at: (f64, f64),
        back: Option<[u8; 3]>,
    ) -> (RgbaImage, GrayImage) {
        let cover = |x: u32, y: u32| {
            let spots = (0..16).filter(|i| {
                let (dx, dy) = (f64::from(i % 4), f64::from(i / 4));
                let mid = |v: u32, d: f64| f64::from(v) + (d + 0.5) / 4.0;
                inside(size, at, mid(x, dx), mid(y, dy))
            });
            spots.count() as f64 / 16.0
        };
        let color = [40.0, 60.0, 150.0];
        let im = RgbaImage::from_fn(w, h, |x, y| {
            let a = cover(x, y);
            match back {
                None => Rgba([40, 60, 150, (a * 255.0).round() as u8]),
                Some(b) => {
                    let mix = |c: usize| (color[c] * a + f64::from(b[c]) * (1.0 - a)).round() as u8;
                    Rgba([mix(0), mix(1), mix(2), 255])
                }
            }
        });
        let truth = GrayImage::from_fn(w, h, |x, y| {
            Luma([if cover(x, y) >= 0.5 { 255 } else { 0 }])
        });
        (im, truth)
    }

    fn overlap(a: &GrayImage, b: &GrayImage) -> f64 {
        let both = a.pixels().zip(b.pixels());
        let (mut and, mut or) = (0.0, 0.0);
        for (a, b) in both {
            and += f64::from(u8::from(a.0[0] > 0 && b.0[0] > 0));
            or += f64::from(u8::from(a.0[0] > 0 || b.0[0] > 0));
        }
        and / or
    }

    #[test]
    fn tc_m05_08_silhouette_matches_the_true_mask() {
        for back in [None, Some([255, 255, 255]), Some([0, 200, 90])] {
            let (im, truth) = person((300, 400), 320.0, (140.0, 40.0), back);
            let s = find(im).unwrap();
            assert_eq!(s.cut, back.is_some());
            let same = overlap(&silhouette(&s.image), &truth);
            assert!(same >= 0.99, "{back:?} {same}");
            // 가장자리에 배경색이 남지 않는다.
            for p in s.image.pixels().filter(|p| p.0[3] > 40) {
                assert!(p.0[2].abs_diff(150) < 20 && p.0[0] < 60, "{back:?} {p:?}");
            }
        }
    }

    #[test]
    fn tc_m05_07_pictures_share_height_feet_and_canvas() {
        let white = Some([255, 255, 255]);
        let all = [
            person((300, 400), 320.0, (140.0, 40.0), None),
            person((900, 700), 611.0, (400.0, 33.0), white),
            person((220, 200), 150.0, (60.0, 9.0), white),
            person((1300, 2600), 2400.0, (420.0, 100.0), None),
        ]
        .map(|(im, _)| find(im).unwrap());
        let tall = height(&all);
        let room = f64::from(SIDE - 2 * MARGIN);
        assert!((tall - room).abs() < 1e-9, "{tall}");
        for s in &all {
            let (out, done) = place(s, tall);
            assert_eq!(out.dimensions(), (SIDE, SIDE));
            let again = find(out).unwrap();
            assert!(
                again.bottom.abs_diff(SIDE - MARGIN - 1) <= 1,
                "{}",
                again.bottom
            );
            assert!(again.top.abs_diff(MARGIN) <= 1, "{}", again.top);
            assert!(
                (again.center - f64::from(SIDE) / 2.0).abs() < 1.5,
                "{}",
                again.center
            );
            assert!((done.scale - tall / s.tall()).abs() < 1e-9);
        }
    }

    #[test]
    fn a_wide_picture_makes_everyone_smaller() {
        // 옆으로 긴 동물. 키를 꽉 채우면 몸이 잘린다.
        let long = RgbaImage::from_fn(500, 120, |x, y| {
            let on = (10..490).contains(&x) && (10..110).contains(&y);
            Rgba(if on { [9, 9, 9, 255] } else { [0; 4] })
        });
        let (front, _) = person((300, 400), 320.0, (140.0, 40.0), None);
        let all = [long, front].map(|im| find(im).unwrap());
        let tall = height(&all);
        assert!((tall - 1720.0 * 100.0 / 480.0).abs() < 1.0, "{tall}");
        for s in &all {
            let again = find(place(s, tall).0).unwrap();
            assert!((again.tall() - tall).abs() <= 2.0);
            assert_eq!(again.bottom.abs_diff(SIDE - MARGIN - 1) / 2, 0);
        }
    }

    #[test]
    fn dust_is_kept_but_not_measured() {
        let (mut im, _) = person((300, 400), 320.0, (140.0, 60.0), None);
        let clean = find(im.clone()).unwrap();
        im.put_pixel(140, 2, Rgba([1, 2, 3, 255]));
        let dusty = find(im).unwrap();
        assert_eq!((dusty.top, dusty.bottom), (clean.top, clean.bottom));
        assert_eq!(dusty.image.get_pixel(140, 2).0, [1, 2, 3, 255]);
    }

    /// 밝은 배경에 선 캐릭터의 옅은 살색은 배경과 16밖에 다르지 않다. 배경이 고르면 살색을 남긴다.
    #[test]
    fn pale_legs_stay_on_a_flat_background() {
        let mut im = RgbaImage::from_fn(300, 400, |x, y| {
            let person = x.abs_diff(150) < 40 && (40..360).contains(&y);
            Rgba(match (person, y < 200) {
                (true, true) => [90, 60, 50, 255],
                (true, false) => [247, 225, 218, 255],
                _ => [231, 231, 231, 255],
            })
        });
        // 압축하면 윤곽 둘레에 옅은 얼룩이 남는다.
        for i in 0..50 {
            im.put_pixel(200 + i % 2 * 3, 60 + i * 4, Rgba([219, 219, 219, 255]));
        }
        let s = find(im).unwrap();
        assert_eq!((s.top, s.bottom), (40, 359));
        assert_eq!(s.image.get_pixel(150, 300).0, [247, 225, 218, 255]);
        assert_eq!(s.image.get_pixel(20, 300).0[3], 0);
    }

    #[test]
    fn white_inside_the_outline_stays_and_a_busy_background_is_refused() {
        // 흰 배경에 검은 선으로 그린 상자. 안쪽의 흰색은 옷이다.
        let im = RgbaImage::from_fn(80, 80, |x, y| {
            let far = x.abs_diff(40).max(y.abs_diff(40));
            Rgba(if (18..=20).contains(&far) {
                [0, 0, 0, 255]
            } else {
                [255; 4]
            })
        });
        let s = find(im).unwrap();
        assert_eq!(s.image.get_pixel(40, 40).0, [255; 4]);
        assert_eq!(s.image.get_pixel(2, 2).0[3], 0);

        let busy = RgbaImage::from_fn(64, 64, |x, y| Rgba([x as u8 * 4, y as u8 * 4, 90, 255]));
        assert_eq!(find(busy).err().unwrap().code, ErrorCode::InvalidInput);
        // 옅은 모눈은 테두리의 색만 보면 단색 같다. 지우면 모눈이 조각조각 남는다.
        let grid = RgbaImage::from_fn(200, 200, |x, y| {
            let person = x.abs_diff(100) < 30 && (20..180).contains(&y);
            let line = (x % 20 == 7 || y % 20 == 7) && (x + y) % 5 > 1 && x > 0 && y > 0;
            Rgba(match (person, line && x < 199 && y < 199) {
                (true, _) => [40, 60, 150, 255],
                (_, true) => [215, 210, 200, 255],
                _ => [249, 245, 234, 255],
            })
        });
        assert_eq!(find(grid).err().unwrap().code, ErrorCode::InvalidInput);
        for im in [
            RgbaImage::new(20, 20),
            RgbaImage::from_pixel(20, 20, Rgba([255; 4])),
        ] {
            assert_eq!(find(im).err().unwrap().code, ErrorCode::InvalidInput);
        }
    }
}
