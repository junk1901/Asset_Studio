//! 배경 제거 모델에 넣을 값을 만들고, 나온 값을 마스크로 바꾼다. rembg의 BiRefNet 절차를 따른다.

use image::{
    GrayImage, Luma, RgbImage, RgbaImage,
    imageops::{FilterType, resize},
};
use studio_core::{AppError, ErrorCode, Result};

/// 모델이 받는 그림의 한 변.
pub const SIDE: u32 = 1024;

const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];

/// 크기를 맞추고 색마다 따로 늘어놓은 값. 모양은 `[1, 3, SIDE, SIDE]`다.
pub fn prepare(im: &RgbaImage) -> Vec<f32> {
    let color = RgbImage::from_fn(im.width(), im.height(), |x, y| {
        let [r, g, b, _] = im.get_pixel(x, y).0;
        image::Rgb([r, g, b])
    });
    let small = resize(&color, SIDE, SIDE, FilterType::Lanczos3);
    let top = small.iter().copied().max().unwrap_or(0).max(1);
    let channel = |c: usize| {
        let scale =
            move |p: &image::Rgb<u8>| (f32::from(p.0[c]) / f32::from(top) - MEAN[c]) / DEVIATION[c];
        small.pixels().map(scale).collect::<Vec<_>>()
    };
    [channel(0), channel(1), channel(2)].concat()
}

/// 모델이 낸 값을 원래 크기의 마스크로 바꾼다. 255가 남길 곳이다.
pub fn mask(raw: &[f32], (w, h): (u32, u32)) -> Result<GrayImage> {
    let fail = |why: &str| AppError::new(ErrorCode::ModelFailed).with_detail(why);
    if raw.len() != (SIDE * SIDE) as usize || raw.iter().any(|v| !v.is_finite()) {
        return Err(fail("모델이 낸 값의 모양이 다릅니다"));
    }
    let likely: Vec<f32> = raw.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect();
    let low = likely.iter().copied().fold(f32::INFINITY, f32::min);
    let high = likely.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if high - low < 1e-3 {
        return Err(fail("그림에서 배경을 구분하지 못했습니다"));
    }
    let small = GrayImage::from_fn(SIDE, SIDE, |x, y| {
        let v = likely[(y * SIDE + x) as usize];
        Luma([((v - low) / (high - low) * 255.0) as u8])
    });
    Ok(resize(&small, w, h, FilterType::Lanczos3))
}

/// 마스크만큼 투명하게 한다. 원래 투명하던 곳은 그대로 투명하고, 색은 바꾸지 않는다.
pub fn cut(im: &RgbaImage, mask: &GrayImage) -> RgbaImage {
    let mut out = im.clone();
    for (p, m) in out.pixels_mut().zip(mask.pixels()) {
        p.0[3] = ((u16::from(p.0[3]) * u16::from(m.0[0]) + 127) / 255) as u8;
    }
    out
}

/// 파일로 저장할 수 있게 회색 그림으로 바꾼다.
pub fn mask_image(mask: &GrayImage) -> RgbaImage {
    RgbaImage::from_fn(mask.width(), mask.height(), |x, y| {
        let v = mask.get_pixel(x, y).0[0];
        image::Rgba([v, v, v, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn values_are_scaled_by_the_brightest_color_and_split_by_channel() {
        let im = RgbaImage::from_pixel(8, 4, Rgba([200, 100, 0, 255]));
        let v = prepare(&im);
        let one = (SIDE * SIDE) as usize;
        assert_eq!(v.len(), one * 3);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} {b}");
        near(v[0], (1.0 - 0.485) / 0.229);
        near(v[one], (0.5 - 0.456) / 0.224);
        near(v[one * 2], (0.0 - 0.406) / 0.225);
    }

    #[test]
    fn mask_keeps_the_subject_and_clears_the_background() {
        // 왼쪽 절반이 배경이다.
        let raw: Vec<f32> = (0..SIDE * SIDE)
            .map(|i| if i % SIDE < SIDE / 2 { -8.0 } else { 8.0 })
            .collect();
        let m = mask(&raw, (64, 32)).unwrap();
        assert_eq!(m.dimensions(), (64, 32));
        let mut im = RgbaImage::from_pixel(64, 32, Rgba([9, 8, 7, 255]));
        im.put_pixel(60, 3, Rgba([1, 2, 3, 0]));
        let out = cut(&im, &m);
        assert_eq!(out.get_pixel(5, 5).0, [9, 8, 7, 0]);
        assert_eq!(out.get_pixel(60, 5).0, [9, 8, 7, 255]);
        assert_eq!(out.get_pixel(60, 3).0[3], 0, "투명하던 곳은 그대로다");
        assert!(mask(&vec![1.0; raw.len()], (4, 4)).is_err());
        assert!(mask(&raw[1..], (4, 4)).is_err());
    }
}
