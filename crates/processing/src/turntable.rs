//! 대상을 빙 돌려 찍은 영상에서 프레임마다 본 방향을 짐작하고, 쓰면 안 되는 프레임을 가린다.

use std::f64::consts::{PI, TAU};

use image::{RgbImage, Rgba, RgbaImage, imageops};
use rayon::prelude::*;
use studio_core::{AppError, ErrorCode, Result, TurnFrame, TurnVerdict};

/// 견주기 전에 줄이는 크기. 무늬의 흔들림은 사라지고 모양과 색은 남는다.
const SMALL: u32 = 64;
/// 흔한 움직임의 이 비율보다 덜 움직였으면 같은 그림이다.
const STILL: f64 = 0.15;
/// 앞뒤 프레임보다 흐린 정도.
const BLURRED: f64 = 0.6;
/// 앞뒤 프레임보다 이웃과 다른 정도. 멀쩡한 프레임은 1.25를 넘지 않았다.
const ODD: f64 = 1.4;
/// 앞뒤 프레임과 다른 밝기.
const LIGHT: f64 = 0.08;
/// 속도가 이보다 고르면 그대로 둔다. 고르게 도는 캐릭터도 앞뒤가 달라 0.08까지 나왔다.
const UNEVEN: f64 = 0.12;

/// 프레임마다의 방향과 쓸 수 있는지, 한 바퀴를 도는 것을 찾았는지. 방향은 첫 프레임이 0도이고 영상이 도는
/// 쪽으로 커진다. 한 바퀴를 찾지 못하면 처음부터 끝까지를 한 바퀴로 친다.
pub fn read(frames: &[RgbImage]) -> Result<(Vec<TurnFrame>, bool)> {
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    if frames.len() < 8 {
        return bad("영상이 너무 짧습니다");
    }
    let small: Vec<Vec<f64>> = frames.par_iter().map(shrink).collect();
    let apart = |a: usize, b: usize| {
        let sum = small[a].iter().zip(&small[b]).map(|(x, y)| (x - y).abs());
        sum.sum::<f64>() / small[a].len() as f64
    };
    let steps: Vec<f64> = (1..frames.len()).map(|i| apart(i - 1, i)).collect();
    let usual = rank(steps.clone(), 0.75);
    if usual < 0.05 {
        return bad("영상의 그림이 거의 움직이지 않습니다");
    }
    let mut verdicts = vec![TurnVerdict::Duplicate; frames.len()];
    // 되풀이된 그림을 뺀 나머지의 자리. 여기부터는 이 차례로 센다.
    let kept: Vec<usize> = (0..frames.len())
        .filter(|&i| i == 0 || steps[i - 1] >= usual * STILL)
        .collect();
    let n = kept.len();
    if n < 8 {
        return bad("서로 다른 그림이 너무 적습니다");
    }
    let table: Vec<f64> = (0..n * n)
        .into_par_iter()
        .map(|i| apart(kept[i / n], kept[i % n]))
        .collect();
    let apart = |a: usize, b: usize| table[a * n + b];
    let sharp: Vec<f64> = kept.par_iter().map(|&i| sharpness(&frames[i])).collect();
    let light: Vec<f64> = kept.iter().map(|&i| small[i].iter().sum()).collect();
    let odd: Vec<f64> = (0..n)
        .map(|i| rank(near(i, 3, n).map(|j| apart(i, j)).collect(), 0.5))
        .collect();
    let around =
        |of: &[f64], i, reach| of[i] / rank(near(i, reach, n).map(|j| of[j]).collect(), 0.5);
    let good: Vec<bool> = (0..n)
        .map(|i| {
            let flash = (around(&light, i, 5) - 1.0).abs() > LIGHT;
            let verdict = if !flash && around(&sharp, i, 4) < BLURRED {
                TurnVerdict::Blurred
            } else if flash || around(&odd, i, 5) > ODD {
                TurnVerdict::Distorted
            } else {
                TurnVerdict::Good
            };
            verdicts[kept[i]] = verdict;
            verdict == TurnVerdict::Good
        })
        .collect();

    // 망가진 그림이 낀 걸음은 둘레의 걸음으로 메운다.
    let clean = |i: usize| good[i] && good[i + 1];
    let steps: Vec<f64> = (0..n - 1)
        .map(|i| match clean(i) {
            true => apart(i, i + 1),
            false => {
                let beside = near(i, 5, n - 1).filter(|&j| clean(j));
                rank(beside.map(|j| apart(j, j + 1)).collect(), 0.5)
            }
        })
        .collect();
    let found = period(&good, &apart, rank(steps.clone(), 0.5));
    let whole = found.unwrap_or(n as f64);
    // 영상 하나가 한 바퀴일 때만 천천히 출발하고 멈춘 것을 고칠 수 있다.
    let angles = match found {
        Some(p) if (p - n as f64).abs() < n as f64 * 0.1 => even_out(&steps, p),
        _ => (0..n).map(|i| i as f64 * 360.0 / whole).collect(),
    };
    let mut at = 0;
    let turned = verdicts.into_iter().enumerate().map(|(i, verdict)| {
        while at + 1 < n && kept[at + 1] <= i {
            at += 1;
        }
        TurnFrame {
            azimuth_deg: angles[at].rem_euclid(360.0),
            verdict,
        }
    });
    Ok((turned.collect(), found.is_some()))
}

/// 긴 변이 `SMALL`인 그림의 색.
fn shrink(im: &RgbImage) -> Vec<f64> {
    let long = im.width().max(im.height()).max(1);
    let to = |v: u32| (v * SMALL / long).max(1);
    let small = imageops::thumbnail(im, to(im.width()), to(im.height()));
    small.into_raw().into_iter().map(f64::from).collect()
}

/// 작은 것부터 늘어놓았을 때 `at`(0~1) 자리의 값.
fn rank(mut of: Vec<f64>, at: f64) -> f64 {
    if of.is_empty() {
        return 0.0;
    }
    let at = ((of.len() - 1) as f64 * at).round() as usize;
    *of.select_nth_unstable_by(at, f64::total_cmp).1
}

/// `i`를 뺀 앞뒤 `reach`칸.
fn near(i: usize, reach: usize, n: usize) -> impl Iterator<Item = usize> {
    (i.saturating_sub(reach)..(i + reach + 1).min(n)).filter(move |&j| j != i)
}

/// 이웃한 점과의 차이. 흐릴수록 작다.
fn sharpness(im: &RgbImage) -> f64 {
    let gray = imageops::grayscale(im);
    let at = |x: u32, y: u32| f64::from(gray.get_pixel(x, y).0[0]);
    let (w, h) = gray.dimensions();
    let mut sum = 0.0;
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let around = at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1);
            sum += (4.0 * at(x, y) - around).powi(2);
        }
    }
    sum
}

/// 몇 장 뒤에 같은 그림이 다시 나오는지. `step`은 이웃한 두 장의 흔한 차이다.
fn period(good: &[bool], apart: &impl Fn(usize, usize) -> f64, step: f64) -> Option<f64> {
    let n = good.len();
    let first = (n / 5).max(4);
    let costs: Vec<f64> = (first..n)
        .map(|lag| {
            let pairs = (0..n - lag).filter(|&i| good[i] && good[i + lag]);
            let all: Vec<f64> = pairs.map(|i| apart(i, i + lag)).collect();
            match all.len() {
                0 => f64::MAX,
                len => all.iter().sum::<f64>() / len as f64,
            }
        })
        .collect();
    let least = costs.iter().copied().fold(f64::MAX, f64::min);
    // 두 바퀴를 돌면 같은 그림이 여러 번 나온다. 처음 것이 한 바퀴다.
    let low = |i: usize| {
        costs[i] <= least + step / 2.0
            && costs.get(i + 1).is_none_or(|next| *next >= costs[i])
            && i > 0
            && costs[i - 1] >= costs[i]
    };
    let at = (0..costs.len()).find(|&i| low(i))?;
    let most = costs[..at].iter().copied().filter(|c| *c < f64::MAX);
    let most = most.fold(0.0, f64::max);
    if costs[at] > most / 2.0 {
        return None;
    }
    // 이만큼 다른 것이 몇 장 떨어진 것과 같은지. 한 바퀴의 10%를 넘게 모자라면 한 바퀴로 치지 않는다.
    let apart_by = |k: usize| {
        let pairs = (0..n - k).filter(|&i| good[i] && good[i + k]);
        rank(pairs.map(|i| apart(i, i + k)).collect(), 0.5)
    };
    let far = (1..=(n / 10).max(1)).find(|&k| apart_by(k) >= costs[at])?;
    let before = if far == 1 { 0.0 } else { apart_by(far - 1) };
    let gap = far as f64 - 1.0 + (costs[at] - before) / (apart_by(far) - before).max(1e-9);
    let lag = (first + at) as f64;
    Some(match costs.get(at + 1).filter(|c| **c < f64::MAX) {
        // 앞뒤 어느 쪽이 더 비슷한지로 한 칸보다 잘게 맞춘다.
        Some(next) => lag + ((costs[at - 1] - next) / (2.0 * step)).clamp(-0.5, 0.5),
        // 영상이 한 바퀴를 채우기 조금 전에 끝났다.
        None => lag + gap.max(0.0),
    })
}

/// 한 바퀴를 도는 동안 빨라지고 느려진 것을 고친 방향. 모양 때문에 달라지는 움직임은 반대편에서도 같으므로,
/// 반대편과 다른 만큼을 속도의 차이로 본다.
fn even_out(steps: &[f64], whole: f64) -> Vec<f64> {
    let n = steps.len();
    let size: Vec<f64> = steps.iter().map(|s| s.max(1e-6).ln()).collect();
    let (mut a, mut b) = (0.0_f64, 0.0_f64);
    let mut angles = vec![];
    for round in 0..9 {
        let speed = |at: f64| (a * at.cos() + b * at.sin()).exp();
        // 고른 방향에서 시작해 조금씩 맞춘다.
        let mut width: Vec<f64> = (0..n)
            .map(|i| match angles.get(i) {
                None => 1.0,
                Some(at) => speed(at + PI / whole),
            })
            .collect();
        let rest = (whole - n as f64).max(0.0);
        let total = width.iter().sum::<f64>() + rest * width[n - 1];
        width.iter_mut().for_each(|w| *w *= TAU / total);
        angles = vec![0.0];
        for w in &width {
            angles.push(angles[angles.len() - 1] + w);
        }
        if round == 8 {
            break;
        }
        let middle: Vec<f64> = (0..n).map(|i| angles[i] + width[i] / 2.0).collect();
        let (mut cos, mut sin) = (0.0, 0.0);
        for (i, at) in middle.iter().enumerate() {
            let opposite = (at + PI).rem_euclid(TAU);
            let j = middle.partition_point(|m| *m < opposite).min(n - 1);
            let half = (size[i] - size[j]) / 2.0;
            cos += half * at.cos() * width[i] / PI;
            sin += half * at.sin() * width[i] / PI;
        }
        (a, b) = (cos, sin);
    }
    match a.hypot(b) > UNEVEN {
        true => angles.into_iter().map(f64::to_degrees).collect(),
        false => (0..=n).map(|i| i as f64 * 360.0 / whole).collect(),
    }
}

/// FFmpeg가 준 색으로 그림을 만든다.
pub fn image(width: u32, height: u32, rgb: Vec<u8>) -> Result<RgbImage> {
    RgbImage::from_raw(width, height, rgb)
        .ok_or_else(|| AppError::new(ErrorCode::ToolFailed).with_detail("그림의 크기가 다릅니다"))
}

/// 모든 그림을 긴 변 `side`로 줄여 한 줄에 `columns`장씩 늘어놓은 그림과 한 장의 크기.
pub fn contact(frames: &[RgbImage], side: u32, columns: u32) -> (RgbaImage, (u32, u32)) {
    let (w, h) = frames[0].dimensions();
    let long = w.max(h);
    let tile = ((w * side / long).max(1), (h * side / long).max(1));
    let rows = (frames.len() as u32).div_ceil(columns);
    let mut sheet = RgbaImage::new(tile.0 * columns, tile.1 * rows);
    for (i, frame) in frames.iter().enumerate() {
        let small = imageops::thumbnail(frame, tile.0, tile.1);
        let (x, y) = (i as u32 % columns * tile.0, i as u32 / columns * tile.1);
        for (dx, dy, p) in small.enumerate_pixels() {
            let [r, g, b] = p.0;
            sheet.put_pixel(x + dx, y + dy, Rgba([r, g, b, 255]));
        }
    }
    (sheet, tile)
}

/// 시험에 쓰는, 앞뒤와 좌우가 모두 다른 인형. `azimuth`는 도이고 90이면 얼굴이 화면 왼쪽을 본다.
#[cfg(test)]
fn doll(azimuth: f64, side: u32) -> RgbImage {
    // 가운데(왼쪽, 위, 앞), 반지름, 색. 키가 2쯤이다.
    const PARTS: [([f64; 3], f64, [u8; 3]); 15] = [
        ([0.0, 0.7, 0.0], 0.26, [238, 200, 170]),
        ([0.0, 0.76, -0.06], 0.27, [70, 40, 30]),
        ([0.1, 0.72, 0.23], 0.05, [20, 20, 30]),
        ([-0.1, 0.72, 0.23], 0.05, [20, 20, 30]),
        ([0.0, 0.25, 0.0], 0.24, [60, 90, 170]),
        ([0.0, 0.0, 0.0], 0.25, [60, 90, 170]),
        ([0.0, 0.2, -0.24], 0.2, [170, 60, 50]),
        ([0.32, 0.25, 0.0], 0.09, [238, 200, 170]),
        ([0.42, 0.1, 0.05], 0.09, [238, 200, 170]),
        ([-0.32, 0.25, 0.0], 0.09, [60, 90, 170]),
        ([-0.42, 0.1, 0.1], 0.13, [210, 180, 60]),
        ([0.12, -0.35, 0.0], 0.11, [50, 50, 60]),
        ([-0.12, -0.35, 0.0], 0.11, [50, 50, 60]),
        ([0.12, -0.6, 0.05], 0.12, [90, 60, 40]),
        ([-0.12, -0.6, 0.05], 0.12, [90, 60, 40]),
    ];
    let (sin, cos) = azimuth.to_radians().sin_cos();
    let scale = f64::from(side) / 2.4;
    RgbImage::from_fn(side, side, |px, py| {
        let x = (f64::from(px) + 0.5) / scale - 1.2;
        let y = 1.3 - (f64::from(py) + 0.5) / scale;
        let mut near = (f64::MIN, [225, 225, 228]);
        for ([left, up, front], r, color) in PARTS {
            let (dx, dy) = (x - (left * cos - front * sin), y - up);
            let inside = r * r - dx * dx - dy * dy;
            let depth = left * sin + front * cos + inside.max(0.0).sqrt();
            if inside > 0.0 && depth > near.0 {
                // 가장자리로 갈수록 조금 어둡다.
                let shade = 0.75 + 0.25 * inside.sqrt() / r;
                near = (depth, color.map(|c| (f64::from(c) * shade) as u8));
            }
        }
        image::Rgb(near.1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn turn(count: u32, step: f64) -> Vec<RgbImage> {
        (0..count).map(|i| doll(f64::from(i) * step, 160)).collect()
    }

    fn off(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    }

    #[test]
    fn tc_m02_09_reads_the_direction_of_every_frame() {
        // 한 바퀴, 한 바퀴를 넘긴 것, 두 바퀴, 마지막 장이 조금 모자란 것.
        for (count, step) in [(96, 3.75), (130, 3.75), (96, 7.5), (92, 3.75), (24, 15.0)] {
            let (frames, loops) = read(&turn(count, step)).unwrap();
            assert!(loops, "{count}장 {step}도");
            for (i, f) in frames.iter().enumerate() {
                let miss = off(f.azimuth_deg, i as f64 * step);
                assert!(miss <= 5.0, "{count}장 {step}도: {i}번 {miss}");
                assert_eq!(f.verdict, TurnVerdict::Good, "{count}장 {step}도: {i}번");
            }
        }
    }

    #[test]
    fn a_part_of_a_turn_is_not_called_a_whole_one() {
        for count in [40, 60, 75] {
            let (frames, loops) = read(&turn(count, 3.75)).unwrap();
            assert!(!loops, "{count}");
            // 처음부터 끝까지를 한 바퀴로 친다.
            let last = frames.last().unwrap().azimuth_deg;
            assert!((last - 360.0 * f64::from(count - 1) / f64::from(count)).abs() < 1e-6);
        }
    }

    #[test]
    fn a_turn_that_starts_and_stops_softly_is_evened_out() {
        let eased = |i: u32| {
            let t = f64::from(i) / 96.0 * TAU;
            (t - 0.5 * t.sin()).to_degrees()
        };
        let frames: Vec<_> = (0..96).map(|i| doll(eased(i), 160)).collect();
        let (found, loops) = read(&frames).unwrap();
        assert!(loops);
        let worst = |angle: &dyn Fn(u32) -> f64| {
            (0..96).map(|i| off(angle(i), eased(i))).fold(0.0, f64::max)
        };
        let plain = worst(&|i| f64::from(i) * 3.75);
        let evened = worst(&|i| found[i as usize].azimuth_deg);
        assert!(plain > 25.0 && evened < 12.0, "{plain} → {evened}");
    }

    /// 배경색으로 지우기, 옆으로 늘이기, 출렁이게 하기, 어둡게 하기.
    fn break_it(im: &RgbImage, how: usize) -> RgbImage {
        let (w, h) = im.dimensions();
        RgbImage::from_fn(w, h, |x, y| match how {
            0 if (h * 9 / 20..h * 12 / 20).contains(&y) => *im.get_pixel(0, 0),
            1 => {
                let from = (f64::from(x) - f64::from(w) / 2.0) / 1.3 + f64::from(w) / 2.0;
                *im.get_pixel(from as u32, y)
            }
            2 => {
                let shift = (f64::from(y) / f64::from(h) * 45.0).sin() * f64::from(w) * 0.03;
                *im.get_pixel(
                    (f64::from(x) + shift).clamp(0.0, f64::from(w - 1)) as u32,
                    y,
                )
            }
            3 => Rgb(im.get_pixel(x, y).0.map(|v| (f32::from(v) * 0.75) as u8)),
            _ => *im.get_pixel(x, y),
        })
    }

    #[test]
    fn tc_m20_05_finds_repeated_blurred_and_broken_frames() {
        use TurnVerdict::{Blurred, Distorted, Duplicate, Good};
        let (mut planted, mut caught, mut named, mut clean, mut blamed) = (0, 0, 0, 0, 0);
        for round in 0..4_u32 {
            let mut frames = vec![];
            let mut truth = vec![];
            for (i, im) in turn(96, 3.75).into_iter().enumerate() {
                // 8장마다 하나씩, 바퀴마다 다른 자리를 망가뜨린다.
                let turn = i / 8 + round as usize;
                match (i as u32 + round * 3) % 8 == 4 {
                    false => truth.push(Good),
                    true if turn.is_multiple_of(3) => {
                        truth.push(Blurred);
                        frames.push(imageops::blur(&im, 1.6));
                        continue;
                    }
                    true if turn % 3 == 1 => {
                        truth.push(Distorted);
                        frames.push(break_it(&im, turn / 3 % 4));
                        continue;
                    }
                    true => {
                        frames.push(im.clone());
                        truth.extend([Good, Duplicate]);
                    }
                }
                frames.push(im);
            }
            let (found, loops) = read(&frames).unwrap();
            assert!(loops);
            for (f, want) in found.iter().zip(&truth) {
                if *want == Good {
                    clean += 1;
                    blamed += u32::from(f.verdict != Good);
                } else {
                    planted += 1;
                    caught += u32::from(f.verdict != Good);
                    named += u32::from(f.verdict == *want);
                }
            }
            // 되풀이된 프레임은 방향을 밀지 않는다.
            let mut real = 0.0;
            for (f, want) in found.iter().zip(&truth) {
                if *want == Duplicate {
                    real -= 3.75;
                }
                assert!(off(f.azimuth_deg, real) <= 5.0);
                real += 3.75;
            }
        }
        println!(
            "심은 것 {planted} 가운데 {caught}(까닭까지 {named}), 멀쩡한 것 {clean} 가운데 {blamed}"
        );
        assert!(f64::from(caught) >= f64::from(planted) * 0.95);
        assert!(f64::from(named) >= f64::from(planted) * 0.9);
        assert!(f64::from(blamed) <= f64::from(clean) * 0.05);
    }

    /// `tests/fixtures/video/turn.mp4`에 넣을 그림을 `STUDIO_FRAMES`에 만든다.
    #[test]
    #[ignore = "시험 영상을 다시 만들 때만 실행한다"]
    fn make_frames_for_the_test_video() {
        let mut out = vec![];
        for i in 0..48 {
            let mut im = doll(f64::from(i) * 7.5, 128);
            if i == 20 {
                im = imageops::blur(&im, 1.6);
            }
            for _ in 0..if i == 30 { 2 } else { 1 } {
                out.extend(b"P6\n128 128\n255\n");
                out.extend(im.as_raw());
            }
        }
        std::fs::write(std::env::var_os("STUDIO_FRAMES").unwrap(), out).unwrap();
    }

    #[test]
    fn a_video_that_does_not_move_is_refused() {
        let still = vec![doll(0.0, 64); 30];
        assert_eq!(read(&still).unwrap_err().code, ErrorCode::InvalidInput);
        assert!(read(&still[..3]).is_err());
    }
}
