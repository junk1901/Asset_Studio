//! 움직이는 GIF, PNG, ASE를 완성된 프레임으로 푼다.

use std::io::Cursor;

use image::{
    AnimationDecoder, ImageDecoder,
    codecs::{gif::GifDecoder, png::PngDecoder},
};
use studio_core::{AppError, ErrorCode, Result, SheetTag};

use crate::{
    Limits,
    atlas::Frame,
    decode::{budget, guard, image_error, to_srgb},
    layered,
};

/// 시간이 없거나 10밀리초 이하인 프레임을 브라우저가 보여 주는 시간.
const TOO_SHORT_MS: u32 = 100;

pub(crate) fn shown_ms(ms: u32) -> u32 {
    if ms <= 10 { TOO_SHORT_MS } else { ms }
}

/// 앞 프레임을 지우거나 되돌리는 방법까지 적용한, 화면에 보이는 그대로의 프레임.
/// 이름은 비어 있다. ASE는 태그도 함께 돌려준다.
pub fn frames(bytes: &[u8], limits: &Limits) -> Result<(Vec<Frame>, Vec<SheetTag>)> {
    guard(ErrorCode::DecoderPanic, || {
        let still = || AppError::new(ErrorCode::InvalidInput).with_detail("프레임이 하나뿐입니다");
        if layered::is_ase(bytes) {
            return layered::ase_frames(bytes, limits);
        }
        let (list, icc) = if bytes.starts_with(b"GIF8") {
            let mut decoder = GifDecoder::new(Cursor::new(bytes)).map_err(image_error)?;
            decoder.set_limits(budget(limits)).map_err(image_error)?;
            (decoder.into_frames(), None)
        } else {
            let mut decoder =
                PngDecoder::with_limits(Cursor::new(bytes), budget(limits)).map_err(image_error)?;
            let icc = decoder.icc_profile().unwrap_or(None);
            if !decoder.is_apng().map_err(image_error)? {
                return Err(still());
            }
            (decoder.apng().map_err(image_error)?.into_frames(), icc)
        };
        let (mut frames, mut pixels) = (vec![], 0);
        for frame in list {
            let frame = frame.map_err(image_error)?;
            let (n, d) = frame.delay().numer_denom_ms();
            let mut image = frame.into_buffer();
            pixels += u64::from(image.width()) * u64::from(image.height());
            if pixels > limits.max_pixels {
                return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
                    "프레임을 모두 펼치면 {}픽셀이 넘습니다",
                    limits.max_pixels
                )));
            }
            if let Some(icc) = &icc {
                // 읽을 수 없는 프로필은 가져올 때 이미 알렸다.
                let _ = to_srgb(&mut image, icc);
            }
            let ms = (f64::from(n) / f64::from(d.max(1))).round() as u32;
            frames.push(Frame {
                name: String::new(),
                image,
                duration_ms: shown_ms(ms),
            });
        }
        if frames.len() < 2 {
            return Err(still());
        }
        Ok((frames, vec![]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rgba, RgbaImage, probe};

    const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);
    const GREEN: Rgba<u8> = Rgba([0, 200, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 200, 255]);
    const NONE: Rgba<u8> = Rgba([0; 4]);

    /// 4×4 빨강, (1,1)의 2×2 초록, (0,0)의 1×1 파랑이 차례로 나온다. `after`는 초록을 보여 준
    /// 다음에 하는 일이다.
    fn gif(after: gif::DisposalMethod) -> Vec<u8> {
        let palette = [200, 0, 0, 0, 200, 0, 0, 0, 200];
        let mut out = vec![];
        let mut e = gif::Encoder::new(&mut out, 4, 4, &palette).unwrap();
        let keep = gif::DisposalMethod::Keep;
        for (color, at, side, delay, dispose) in
            [(0, 0, 4, 12, keep), (1, 1, 2, 0, after), (2, 0, 1, 5, keep)]
        {
            e.write_frame(&gif::Frame {
                delay,
                dispose,
                left: at,
                top: at,
                width: side,
                height: side,
                buffer: vec![color; usize::from(side * side)].into(),
                ..Default::default()
            })
            .unwrap();
        }
        drop(e);
        out
    }

    /// `gif`와 같은 그림.
    fn apng(after: png::DisposeOp) -> Vec<u8> {
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, 4, 4);
        e.set_color(png::ColorType::Rgba);
        e.set_animated(3, 0).unwrap();
        let mut w = e.write_header().unwrap();
        for (color, at, side, delay, dispose) in [
            (RED, 0, 4, 12, png::DisposeOp::None),
            (GREEN, 1, 2, 0, after),
            (BLUE, 0, 1, 5, png::DisposeOp::None),
        ] {
            w.reset_frame_position().unwrap();
            w.set_frame_dimension(side, side).unwrap();
            w.set_frame_position(at, at).unwrap();
            w.set_frame_delay(delay, 100).unwrap();
            w.set_dispose_op(dispose).unwrap();
            w.write_image_data(&color.0.repeat((side * side) as usize))
                .unwrap();
        }
        w.finish().unwrap();
        out
    }

    /// 마지막 프레임. 초록이 있던 자리는 `middle`이다.
    fn last(middle: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_fn(4, 4, |x, y| match (x, y) {
            (0, 0) => BLUE,
            (1..=2, 1..=2) => middle,
            _ => RED,
        })
    }

    #[test]
    fn tc_m12_04_frames_follow_the_disposal_method() {
        use gif::DisposalMethod as G;
        use png::DisposeOp as P;
        let cases = [
            (gif(G::Keep), GREEN),
            (gif(G::Background), NONE),
            (gif(G::Previous), RED),
            (apng(P::None), GREEN),
            (apng(P::Background), NONE),
            (apng(P::Previous), RED),
        ];
        for (i, (bytes, middle)) in cases.into_iter().enumerate() {
            let (found, _) = frames(&bytes, &Limits::default()).unwrap();
            let times: Vec<_> = found.iter().map(|f| f.duration_ms).collect();
            assert_eq!(times, [120, TOO_SHORT_MS, 50], "{i}");
            assert_eq!(found[0].image, RgbaImage::from_pixel(4, 4, RED), "{i}");
            assert_eq!(*found[1].image.get_pixel(1, 1), GREEN, "{i}");
            assert_eq!(*found[1].image.get_pixel(0, 0), RED, "{i}");
            assert_eq!(found[2].image, last(middle), "{i}");
        }
    }

    #[test]
    fn animated_files_are_marked_and_limited() {
        let limits = Limits::default();
        let two = gif(gif::DisposalMethod::Keep);
        for (bytes, name) in [
            (two.clone(), "a.gif"),
            (apng(png::DisposeOp::None), "a.png"),
        ] {
            let p = probe(&bytes, name, &limits);
            assert_eq!((p.width, p.height), (Some(4), Some(4)));
            assert_eq!(p.meta["animated"], true, "{name}");
            assert_eq!(p.warnings[0].code, ErrorCode::AnimationIgnored);
        }
        let mut one = vec![];
        let mut e = gif::Encoder::new(&mut one, 1, 1, &[1, 2, 3]).unwrap();
        e.write_frame(&gif::Frame {
            width: 1,
            height: 1,
            buffer: vec![0].into(),
            ..Default::default()
        })
        .unwrap();
        drop(e);
        let p = probe(&one, "one.gif", &limits);
        assert_eq!((&p.meta["animated"], p.warnings.len()), (&false.into(), 0));
        assert_eq!(
            frames(&one, &limits).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        let still = crate::encode_png(&RgbaImage::new(1, 1)).unwrap();
        assert_eq!(
            frames(&still, &limits).unwrap_err().code,
            ErrorCode::InvalidInput
        );

        let small = Limits {
            max_pixels: 40,
            ..limits
        };
        assert_eq!(
            frames(&two, &small).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
        assert!(frames(&two[..two.len() / 2], &limits).is_err(), "잘린 파일");
    }
}
