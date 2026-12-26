//! 깊이 모델에 넣을 값을 만들고, 나온 값을 깊이 그림과 표면 방향 그림으로 바꾼다.

use image::{
    ImageBuffer, Luma, Rgba, RgbaImage,
    imageops::{self, FilterType, resize},
};
use studio_core::{AppError, ErrorCode, Result};

use crate::atlas::Exact;

/// 모델이 받는 그림의 짧은 변. 두 변 모두 `PATCH`의 배수여야 한다.
const SHORT: u32 = 518;
const PATCH: u32 = 14;
/// 비어 있는 곳과 투명한 곳을 채우는 회색. 흰색이나 검은색보다 실제 깊이에 가깝게 나왔다.
const GREY: u8 = 127;
/// ImageNet의 평균과 표준편차.
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];

/// 그림에서 잘라 모델에 넣은 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    left: i64,
    top: i64,
    width: u32,
    height: u32,
    /// 모델에 넣은 크기.
    pub input: (u32, u32),
}

fn failed(why: &str) -> AppError {
    AppError::new(ErrorCode::ModelFailed).with_detail(why)
}

/// 보이는 곳의 왼쪽, 위, 오른쪽, 아래.
fn seen(size: (u32, u32), inside: impl Fn(u32, u32) -> bool) -> Option<[u32; 4]> {
    let mut edge: Option<[u32; 4]> = None;
    for y in 0..size.1 {
        for x in (0..size.0).filter(|x| inside(*x, y)) {
            let [l, t, r, b] = edge.unwrap_or([x, y, x, y]);
            edge = Some([l.min(x), t.min(y), r.max(x), b.max(y)]);
        }
    }
    edge
}

/// 대상만 잘라 회색 위에 올린다. 색마다 따로 늘어놓은 값의 모양은 `[1, 3, input.1, input.0]`이다.
pub fn prepare(im: &RgbaImage) -> Result<(Window, Vec<f32>)> {
    let [l, t, r, b] =
        seen(im.dimensions(), |x, y| im.get_pixel(x, y).0[3] >= 128).ok_or_else(|| {
            AppError::new(ErrorCode::InvalidInput).with_detail("그림이 비어 있습니다")
        })?;
    let (w, h) = (r + 1 - l, b + 1 - t);
    let margin = (w.max(h) / 20).max(1) * 2;
    // 아주 길쭉하면 모델에 넣는 그림이 너무 커진다.
    let (width, height) = (w + margin, h + margin);
    let (width, height) = (width.max(height / 2), height.max(width / 2));
    let (left, top) = (
        i64::from(l) - i64::from((width - w) / 2),
        i64::from(t) - i64::from((height - h) / 2),
    );
    let scale = f64::from(SHORT) / f64::from(width.min(height));
    let fit = |v: u32| {
        let steps = f64::from(v) * scale / f64::from(PATCH);
        (steps.round() as u32 * PATCH).max(SHORT)
    };
    let input = (fit(width), fit(height));
    let mut page = RgbaImage::from_pixel(width, height, Rgba([GREY, GREY, GREY, 255]));
    imageops::overlay(&mut page, im, -left, -top);
    let small = resize(&page, input.0, input.1, FilterType::CatmullRom);
    let channel = |c: usize| {
        small
            .pixels()
            .map(move |p| (f32::from(p.0[c]) / 255.0 - MEAN[c]) / DEVIATION[c])
    };
    let values = (0..3).flat_map(channel).collect();
    let window = Window {
        left,
        top,
        width,
        height,
        input,
    };
    Ok((window, values))
}

/// 모델이 낸 값을 원래 크기의 깊이로 바꾼다. 대상 안에서 가장 먼 곳이 0, 가장 가까운 곳이 가장 큰 값이다.
/// 투명도는 원래 그림과 같다.
pub fn depth(im: &RgbaImage, at: &Window, mut raw: Vec<f32>) -> Result<Exact> {
    if raw.iter().any(|v| !v.is_finite()) {
        return Err(failed("모델이 낸 값이 숫자가 아닙니다"));
    }
    let low = raw.iter().copied().fold(f32::INFINITY, f32::min);
    let high = raw.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let flat = || failed("그림에서 앞뒤를 구분하지 못했습니다");
    if high - low < 1e-3 {
        return Err(flat());
    }
    // 크기를 바꾸는 함수가 0~1 밖의 값을 잘라 낸다.
    for v in &mut raw {
        *v = (*v - low) / (high - low);
    }
    let raw: ImageBuffer<Luma<f32>, _> = ImageBuffer::from_raw(at.input.0, at.input.1, raw)
        .ok_or_else(|| failed("모델이 낸 값의 모양이 다릅니다"))?;
    let full = resize(&raw, at.width, at.height, FilterType::CatmullRom);
    // 잘라 낸 자리 밖에는 거의 투명한 픽셀뿐이다.
    let value = |x: u32, y: u32| {
        let x = (i64::from(x) - at.left).clamp(0, i64::from(at.width) - 1);
        let y = (i64::from(y) - at.top).clamp(0, i64::from(at.height) - 1);
        full.get_pixel(x as u32, y as u32).0[0]
    };
    let mut all: Vec<f32> = im
        .enumerate_pixels()
        .filter(|(_, _, p)| p.0[3] >= 128)
        .map(|(x, y, _)| value(x, y))
        .collect();
    // 가장자리의 몇 픽셀이 전체의 밝기를 정하지 않게 양 끝을 조금 버린다.
    let skip = all.len() / 200;
    let last = all.len().saturating_sub(1);
    let mut nth = |n: usize| *all.select_nth_unstable_by(n, f32::total_cmp).1;
    let (low, high) = (nth(skip), nth(last - skip));
    if high - low < 1e-3 {
        return Err(flat());
    }
    Ok(ImageBuffer::from_fn(im.width(), im.height(), |x, y| {
        let near = ((value(x, y) - low) / (high - low)).clamp(0.0, 1.0);
        let v = (near * 65535.0).round() as u16;
        Rgba([v, v, v, u16::from(im.get_pixel(x, y).0[3]) * 257])
    }))
}

/// 깊이의 기울기로 카메라에서 본 면의 방향(오른쪽 +X, 위 +Y, 앞 +Z)을 구한다. 실제 두께를 모르므로
/// 대상의 긴 변에 견준 두께를 `strength`로 정한다.
pub fn normal(depth: &Exact, strength: f64) -> Exact {
    let (w, h) = depth.dimensions();
    let inside = |x: u32, y: u32| depth.get_pixel(x, y).0[3] >= 128 * 257;
    let Some([l, t, r, b]) = seen((w, h), inside) else {
        return depth.clone();
    };
    let long = (r - l).max(b - t) + 1;
    // 큰 그림에서는 모델이 그리지 못한 잔물결까지 기울기로 잡지 않게 조금 떨어진 곳과 견준다.
    let step = (long / 400).max(1);
    let value = |x: u32, y: u32| f64::from(depth.get_pixel(x, y).0[0]) / 65535.0;
    // 대상 밖의 값은 뜻이 없어 쓰지 않는다. 한쪽이 밖이면 다른 쪽만 본다.
    let slope = |here: (u32, u32), before: Option<(u32, u32)>, after: Option<(u32, u32)>| {
        let ok = |p: Option<(u32, u32)>| p.filter(|p| p.0 < w && p.1 < h && inside(p.0, p.1));
        let (before, after) = (ok(before), ok(after));
        let sides = u32::from(before.is_some()) + u32::from(after.is_some());
        let (a, b) = (before.unwrap_or(here), after.unwrap_or(here));
        (value(b.0, b.1) - value(a.0, a.1)) / f64::from(sides.max(1) * step) * f64::from(long)
    };
    ImageBuffer::from_fn(w, h, |x, y| {
        let here = (x, y);
        let right = slope(
            here,
            x.checked_sub(step).map(|x| (x, y)),
            Some((x + step, y)),
        );
        let down = slope(
            here,
            y.checked_sub(step).map(|y| (x, y)),
            Some((x, y + step)),
        );
        let n = [-strength * right, strength * down, 1.0];
        let length = n.iter().map(|v| v * v).sum::<f64>().sqrt();
        let [r, g, b] = n.map(|v| ((v / length * 0.5 + 0.5) * 65535.0).round() as u16);
        Rgba([r, g, b, depth.get_pixel(x, y).0[3]])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 투명한 바탕 위의 둥근 판.
    fn disc(w: u32, h: u32, (cx, cy, r): (i32, i32, i32)) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let far = (x as i32 - cx).pow(2) + (y as i32 - cy).pow(2);
            Rgba(if far <= r * r {
                [200, 100, 0, 255]
            } else {
                [9, 9, 9, 0]
            })
        })
    }

    #[test]
    fn the_subject_is_cut_out_and_put_on_grey() {
        let (at, v) = prepare(&disc(400, 300, (100, 120, 40))).unwrap();
        // 81픽셀에 여백 4픽셀씩.
        assert_eq!(at.width, 89);
        assert_eq!((at.left, at.top), (56, 76));
        assert_eq!(at.input, (518, 518));
        let one = 518 * 518;
        assert_eq!(v.len(), one * 3);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
        near(v[0], (127.0 / 255.0 - 0.485) / 0.229);
        let middle = one / 2 + 259;
        near(v[middle], (200.0 / 255.0 - 0.485) / 0.229);
        near(v[one + middle], (100.0 / 255.0 - 0.456) / 0.224);
        near(v[one * 2 + middle], -0.406 / 0.225);

        // 아주 길쭉해도 두 배까지만 키운다.
        let pole = RgbaImage::from_pixel(10, 1000, Rgba([1, 2, 3, 255]));
        let (at, v) = prepare(&pole).unwrap();
        assert_eq!(at.input, (518, 1036));
        assert_eq!(v.len(), 518 * 1036 * 3);
        assert!(prepare(&RgbaImage::new(5, 5)).is_err());
    }

    #[test]
    fn depth_goes_back_to_its_place_and_becomes_a_direction() {
        // 오른쪽으로 갈수록 가깝고, 아래로 갈수록 그 절반만큼 가까운 값.
        let im = disc(400, 300, (100, 120, 80));
        let (at, _) = prepare(&im).unwrap();
        let (w, h) = at.input;
        let raw = |back: f32| -> Vec<f32> {
            (0..w * h)
                .map(|i| 5.0 + back * ((i % w) as f32 + (i / w) as f32 * 0.5))
                .collect()
        };
        let d = depth(&im, &at, raw(0.01)).unwrap();
        assert_eq!(d.dimensions(), (400, 300));
        let v = |x, y| d.get_pixel(x, y).0;
        assert!(v(170, 120)[0] > v(100, 120)[0] && v(100, 120)[0] > v(30, 120)[0]);
        assert!(v(100, 190)[0] > v(100, 50)[0]);
        assert!(
            (32000..33600).contains(&v(100, 120)[0]),
            "{:?}",
            v(100, 120)
        );
        assert_eq!(v(100, 120)[3], 65535);
        assert_eq!(v(300, 120)[3], 0, "투명한 곳은 그대로다");
        // 값의 크기와 기준점은 뜻이 없다.
        assert_eq!(
            depth(&im, &at, raw(0.02)).unwrap().get_pixel(60, 90).0[3],
            65535
        );

        // 오른쪽이 가까우면 면은 왼쪽을 보고, 아래쪽이 가까우면 위를 본다.
        let n = normal(&d, 0.15);
        for (x, y) in [(100, 120), (21, 120), (179, 120), (100, 199)] {
            let [r, g, b, a] = n.get_pixel(x, y).0;
            let [r, g, b] = [r, g, b].map(|v| f64::from(v) / 65535.0 * 2.0 - 1.0);
            assert_eq!(a, 65535);
            assert!(((r * r + g * g + b * b).sqrt() - 1.0).abs() < 1e-3);
            assert!(r < -0.05 && g > 0.02 && b > 0.9, "{x},{y}: {r} {g} {b}");
            assert!((r / g + 2.0).abs() < 0.3, "{x},{y}: {r} {g}");
        }

        for bad in [vec![1.0; 7], raw(0.0), vec![f32::NAN; (w * h) as usize]] {
            let e = depth(&im, &at, bad).unwrap_err();
            assert_eq!(e.code, ErrorCode::ModelFailed);
        }
    }
}
