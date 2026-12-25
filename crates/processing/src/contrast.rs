//! 대비를 살려 줄인다. 가는 윤곽선을 굵게 만든 뒤 칸마다 눈에 띄는 밝기를 고른다.
//!
//! PixelOE(Apache-2.0, Copyright 2024 KohakuBlueLeaf) 커밋 `7ce444b36d`의 `legacy` 방식을 Rust로 옮긴
//! 것이다. OpenCV와 torch의 계산도 필요한 만큼 직접 구현했다. 원본에 없는 투명도 처리를 더했다.
//! 고지문은 저장소의 `THIRD_PARTY_NOTICES.md`에 있다.

use std::{collections::VecDeque, sync::LazyLock};

use image::{Rgba, RgbaImage};
use rayon::prelude::*;
use studio_core::Result;

use crate::pixel::check_size;

/// 결과 픽셀 하나를 만들 때 살펴볼 칸의 크기. 원본은 먼저 `결과 × 칸` 크기로 맞춘다.
fn patch(from: (u32, u32), to: (u32, u32)) -> u32 {
    let ratio = (from.0 / to.0.max(1)).max(from.1 / to.1.max(1));
    if ratio < 6 { 4 } else { 8 }
}

/// 계산하는 동안 쓰는 메모리의 어림값(바이트).
pub fn contrast_memory(from: (u32, u32), to: (u32, u32)) -> u64 {
    let p = u64::from(patch(from, to));
    u64::from(to.0) * u64::from(to.1) * p * p * 64
}

/// 대비를 살려 `w`×`h`로 줄인다. 원본보다 커지는 데에는 쓰지 않는다.
pub fn resize_contrast(im: &RgbaImage, w: u32, h: u32) -> Result<RgbaImage> {
    check_size(w, h)?;
    check_size(im.width(), im.height())?;
    let p = patch(im.dimensions(), (w, h));
    let thickness = if p == 4 { 1 } else { 2 };
    let size = (w.saturating_mul(p), h.saturating_mul(p));
    check_size(size.0, size.1)?;

    let mut out = RgbaImage::new(w, h);
    let Some(filled) = bleed(im) else {
        return Ok(out);
    };
    let plane = |i: usize| Plane {
        w: im.width() as usize,
        data: filled.pixels().map(|p| f32::from(p.0[i])).collect(),
    };
    let (sw, sh) = (size.0 as usize, size.1 as usize);
    let original = [0, 1, 2].map(|i| {
        let mut plane = plane(i);
        // 가는 선을 건너뛰지 않도록 많이 줄일 때는 네 픽셀씩 평균한다.
        while plane.w >= sw * 2 && plane.h() >= sh * 2 {
            let (w, h) = (plane.w / 2, plane.h() / 2);
            plane = plane.resize(w, h);
        }
        plane.resize(sw, sh).map(f32::round)
    });
    let p = p as usize;
    let bold = expand_outline(&original, p, thickness);
    let small = pick(&match_color(bold, &original), p);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let at = y as usize * w as usize + x as usize;
        let [r, g, b] = [0, 1, 2].map(|i| small[i].data[at] as u8);
        *pixel = match alpha(im, (w, h), (x, y)) {
            0 => Rgba([0; 4]),
            a => Rgba([r, g, b, a]),
        };
    }
    Ok(out)
}

/// 투명한 픽셀을 가장 가까운 보이는 색으로 채운다. 숨은 색이 가장자리에 섞이지 않게 한다. 보이는
/// 픽셀이 없으면 `None`이다.
fn bleed(im: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = im.dimensions();
    let mut out = im.clone();
    let mut queue: VecDeque<_> = im
        .enumerate_pixels()
        .filter(|(.., p)| p.0[3] > 0)
        .map(|(x, y, _)| (x, y))
        .collect();
    if queue.is_empty() {
        return None;
    }
    if queue.len() == im.pixels().len() {
        return Some(out);
    }
    while let Some((x, y)) = queue.pop_front() {
        let Rgba([r, g, b, _]) = *out.get_pixel(x, y);
        let around = [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ];
        for (x, y) in around.into_iter().filter(|(x, y)| *x < w && *y < h) {
            let p = out.get_pixel_mut(x, y);
            if p.0[3] == 0 {
                *p = Rgba([r, g, b, 255]);
                queue.push_back((x, y));
            }
        }
    }
    Some(out)
}

/// 결과 픽셀의 투명도. 원본의 해당 영역에서 절반 넘게 비었으면 비운다.
fn alpha(im: &RgbaImage, (w, h): (u32, u32), (x, y): (u32, u32)) -> u8 {
    let range = |i: u32, n: u32, side: u32| {
        let at = |i: u32| (u64::from(i) * u64::from(side) / u64::from(n)) as u32;
        at(i)..at(i + 1).max(at(i) + 1)
    };
    let mut all: Vec<u8> = range(y, h, im.height())
        .flat_map(|y| range(x, w, im.width()).map(move |x| im.get_pixel(x, y).0[3]))
        .collect();
    all.sort_unstable();
    let visible = &all[all.partition_point(|a| *a == 0)..];
    if visible.len() * 2 < all.len() || visible.is_empty() {
        0
    } else {
        visible[visible.len() / 2]
    }
}

/// 채널 하나. 값은 0~255다.
#[derive(Clone)]
struct Plane {
    w: usize,
    data: Vec<f32>,
}

type Planes = [Plane; 3];

impl Plane {
    fn h(&self) -> usize {
        self.data.len() / self.w
    }

    /// 줄마다 나눠 계산한다.
    fn build(w: usize, h: usize, value: impl Fn(usize, usize) -> f32 + Sync) -> Self {
        let mut data = vec![0.0; w * h];
        data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = value(x, y);
            }
        });
        Self { w, data }
    }

    fn map(mut self, f: impl Fn(f32) -> f32 + Sync) -> Self {
        self.data.par_iter_mut().for_each(|v| *v = f(*v));
        self
    }

    /// `cv2.resize`의 `INTER_LINEAR`.
    fn resize(&self, w: usize, h: usize) -> Self {
        let source = |i: usize, to: usize, from: usize| {
            let at =
                ((i as f32 + 0.5) * from as f32 / to as f32 - 0.5).clamp(0.0, (from - 1) as f32);
            let low = at as usize;
            (low, (low + 1).min(from - 1), at - low as f32)
        };
        let xs: Vec<_> = (0..w).map(|x| source(x, w, self.w)).collect();
        Self::build(w, h, |x, y| {
            let (y0, y1, fy) = source(y, h, self.h());
            let (x0, x1, fx) = xs[x];
            let row = |y: usize| {
                let (a, b) = (self.data[y * self.w + x0], self.data[y * self.w + x1]);
                a + (b - a) * fx
            };
            row(y0) + (row(y1) - row(y0)) * fy
        })
    }

    /// 3×3에서 가장 작거나 큰 값. `corners`가 거짓이면 십자 모양만 본다.
    fn spread(
        mut self,
        times: usize,
        corners: bool,
        pick: impl Fn(f32, f32) -> f32 + Sync,
    ) -> Self {
        for _ in 0..times {
            let (w, h) = (self.w, self.h());
            self = Self::build(w, h, |x, y| {
                let mut best = self.data[y * w + x];
                for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                        if corners || nx == x || ny == y {
                            best = pick(best, self.data[ny * w + nx]);
                        }
                    }
                }
                best
            });
        }
        self
    }

    /// `cv2.GaussianBlur`. 크기로 정해지는 시그마를 쓴다. `round`면 8비트 그림처럼 반올림한다.
    fn blur(&self, radius: usize, round: bool) -> Self {
        let kernel: Vec<f32> = if radius == 2 {
            [1.0, 4.0, 6.0, 4.0, 1.0].map(|v| v / 16.0).to_vec()
        } else {
            let sigma = 0.3 * (radius as f64 - 1.0) + 0.8;
            let weight = |i: usize| {
                let d = i as f64 - radius as f64;
                (-d * d / (2.0 * sigma * sigma)).exp()
            };
            let sum: f64 = (0..=radius * 2).map(weight).sum();
            (0..=radius * 2).map(|i| (weight(i) / sum) as f32).collect()
        };
        // 가장자리 밖은 거울처럼 되비춘다.
        let mirror = |i: isize, n: usize| {
            let period = (2 * n as isize - 2).max(1);
            let i = i.rem_euclid(period);
            (if i < n as isize { i } else { period - i }) as usize
        };
        let (w, h, r) = (self.w, self.h(), radius as isize);
        let mut across = self.clone();
        across.data.par_chunks_mut(w).for_each(|row| {
            let wide: Vec<f32> = (-r..w as isize + r).map(|x| row[mirror(x, w)]).collect();
            for (out, near) in row.iter_mut().zip(wide.windows(kernel.len())) {
                *out = near.iter().zip(&kernel).map(|(v, k)| v * k).sum();
            }
        });
        let mut out = across.clone();
        out.data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            row.fill(0.0);
            for (i, k) in kernel.iter().enumerate() {
                let from = mirror(y as isize + i as isize - r, h) * w;
                for (out, v) in row.iter_mut().zip(&across.data[from..from + w]) {
                    *out += k * v;
                }
            }
        });
        if round { out.map(f32::round) } else { out }
    }

    /// `step`마다 `size`×`size` 창을 놓고 `f`로 값 하나를 만든다. 창은 가운데에 맞추고 가장자리는
    /// 끝 값을 늘려 쓴다. 창의 값은 정렬해서 준다.
    fn windows(&self, size: usize, step: usize, f: impl Fn(&[f32]) -> f32 + Sync) -> Self {
        let before = (size - step) / 2;
        let (w, h) = (self.w, self.h());
        Self::build(w / step, h / step, |x, y| {
            let near = |i: usize, n: usize| i.saturating_sub(before).min(n - 1);
            let mut all = Vec::with_capacity(size * size);
            for dy in 0..size {
                let row = near(y * step + dy, h) * w;
                all.extend((0..size).map(|dx| self.data[row + near(x * step + dx, w)]));
            }
            all.sort_unstable_by(f32::total_cmp);
            f(&all)
        })
    }
}

/// torch처럼 짝수 개면 가운데 둘 중 작은 값을 쓴다.
fn median(sorted: &[f32]) -> f32 {
    sorted[(sorted.len() - 1) / 2]
}

fn sigmoid(v: f32) -> f32 {
    1.0 / (1.0 + (-v).exp())
}

/// 주변보다 어두운 선은 어두운 쪽으로, 밝은 선은 밝은 쪽으로 굵게 한다.
fn expand_outline(im: &Planes, p: usize, times: usize) -> Planes {
    let light = to_lab(im)[0].clone().map(|v| v / 255.0);
    let step = p / 4 * 2;
    let middle = light.windows(p * 2, step, median);
    let ends = |f: fn(&[f32]) -> f32| light.windows(p, step, f);
    let (high, low) = (ends(|all| all[all.len() - 1]), ends(|all| all[0]));
    let grid = Plane::build(middle.w, middle.h(), |x, y| {
        let i = y * middle.w + x;
        let (mid, high, low) = (middle.data[i], high.data[i], low.data[i]);
        sigmoid((mid - 0.5) * 9.0 - ((high - mid) - (mid - low)) * 4.0)
    });
    let weight = grid.resize(im[0].w, im[0].h());
    let ends = |f: fn(f32, f32) -> f32, from| weight.data.iter().copied().fold(from, f);
    let (min, max) = (ends(f32::min, f32::MAX), ends(f32::max, f32::MIN));
    let weight = weight.map(|v| (v - min) / max);

    im.each_ref().map(|plane| {
        let dark = plane.clone().spread(times, true, f32::min);
        let bright = plane.clone().spread(times, true, f32::max);
        Plane::build(plane.w, plane.h(), |x, y| {
            let i = y * plane.w + x;
            let w = weight.data[i];
            let keep = sigmoid((w - 0.5) * 5.0) * 0.25;
            let mixed = dark.data[i] * w + bright.data[i] * (1.0 - w);
            (mixed * (1.0 - keep) + plane.data[i] * keep).trunc()
        })
        .spread(times, false, f32::min)
        .spread(times * 2, false, f32::max)
        .spread(times, false, f32::min)
    })
}

/// 굵게 하면서 달라진 전체 색감을 원래 그림에 맞춘다.
fn match_color(im: Planes, target: &Planes) -> Planes {
    let stats = |lab: &Planes| {
        let count = (lab[0].data.len() * 3) as f64;
        let sum = |f: &dyn Fn(f64) -> f64| -> f64 {
            let all = lab.iter().flat_map(|p| &p.data);
            all.map(|v| f(f64::from(*v))).sum::<f64>() / count
        };
        let mean = sum(&|v| v);
        (mean, sum(&|v| (v - mean) * (v - mean)).sqrt())
    };
    let lab = to_lab(&im);
    let ((m0, s0), (m1, s1)) = (stats(&lab), stats(&to_lab(target)));
    let scale = if s0 > 0.0 { s1 / s0 } else { 1.0 };
    let fix = |v: f32| ((f64::from(v) - m0) * scale + m1).clamp(0.0, 255.0).trunc() as f32;
    let im = to_rgb(&lab.map(|p| p.map(fix)));
    std::array::from_fn(|c| {
        // 크게 번진 색은 원래 그림에서, 나머지 세부는 굵게 한 그림에서 가져온다.
        let low = |plane: &Plane, round| {
            (1..=5).fold(plane.clone(), |p, level| p.blur(1 << level, round))
        };
        let (own, wanted) = (low(&im[c], false), low(&target[c], true));
        Plane::build(im[c].w, im[c].h(), |x, y| {
            let i = y * im[c].w + x;
            (im[c].data[i] - own.data[i] + wanted.data[i])
                .clamp(0.0, 255.0)
                .trunc()
        })
    })
}

/// 칸마다 색 하나를 고른다. 밝기는 눈에 띄게 어둡거나 밝은 값이 있으면 그 값을 쓴다.
fn pick(im: &Planes, p: usize) -> Planes {
    let lab = to_lab(im);
    let light = &lab[0];
    let extreme = |x: usize, y: usize| {
        let mut all = Vec::with_capacity(p * p);
        for dy in 0..p {
            let from = (y * p + dy) * light.w + x * p;
            all.extend_from_slice(&light.data[from..from + p]);
        }
        let middle = all[all.len() / 2];
        all.sort_unstable_by(f32::total_cmp);
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        let (low, mid, high) = (all[0], median(&all), all[all.len() - 1]);
        if mid < mean && high - mid > mid - low {
            low
        } else if mid > mean && high - mid < mid - low {
            high
        } else {
            middle
        }
    };
    to_rgb(&[
        Plane::build(light.w / p, light.h() / p, extreme),
        lab[1].windows(p, p, median),
        lab[2].windows(p, p, median),
    ])
}

static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let c = i as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
});

/// D65 흰색의 X와 Z.
const WHITE: (f32, f32) = (0.950_456, 1.088_754);

fn combine(a: &Planes, f: impl Fn([f32; 3]) -> [f32; 3] + Sync) -> Planes {
    let pixels: Vec<[f32; 3]> = (0..a[0].data.len())
        .into_par_iter()
        .map(|i| f([a[0].data[i], a[1].data[i], a[2].data[i]]))
        .collect();
    std::array::from_fn(|c| Plane {
        w: a[0].w,
        data: pixels.iter().map(|p| p[c]).collect(),
    })
}

/// OpenCV의 8비트 L*a*b*. 세 값 모두 0~255로 옮겨 담는다.
fn to_lab(rgb: &Planes) -> Planes {
    let curve = |t: f32| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    combine(rgb, |p| {
        let [r, g, b] = p.map(|v| LINEAR[v as usize]);
        let x = (0.412_453 * r + 0.357_580 * g + 0.180_423 * b) / WHITE.0;
        let y = 0.212_671 * r + 0.715_160 * g + 0.072_169 * b;
        let z = (0.019_334 * r + 0.119_193 * g + 0.950_227 * b) / WHITE.1;
        let (fx, fy, fz) = (curve(x), curve(y), curve(z));
        [
            (116.0 * fy - 16.0) * 2.55,
            500.0 * (fx - fy) + 128.0,
            200.0 * (fy - fz) + 128.0,
        ]
        .map(|v| v.round().clamp(0.0, 255.0))
    })
}

fn to_rgb(lab: &Planes) -> Planes {
    let curve = |f: f32| {
        if f > 0.206_893 {
            f * f * f
        } else {
            (f - 16.0 / 116.0) / 7.787
        }
    };
    combine(lab, |[l, a, b]| {
        let fy = (l / 2.55 + 16.0) / 116.0;
        let x = curve(fy + (a - 128.0) / 500.0) * WHITE.0;
        let y = curve(fy);
        let z = curve(fy - (b - 128.0) / 200.0) * WHITE.1;
        [
            3.240_479 * x - 1.537_15 * y - 0.498_535 * z,
            -0.969_256 * x + 1.875_991 * y + 0.041_556 * z,
            0.055_648 * x - 0.204_043 * y + 1.057_311 * z,
        ]
        .map(|v| {
            let v = v.clamp(0.0, 1.0);
            let c = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (c * 255.0).round()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Limits, decode, pixel::resize_nearest};

    fn fixture(name: &str) -> RgbaImage {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/pixeloe");
        let bytes = std::fs::read(format!("{dir}/{name}.png")).unwrap();
        decode(&bytes, &Limits::default()).unwrap().image
    }

    /// 8×8 창으로 잰 구조 유사도. 세 채널의 평균이다.
    fn ssim(a: &RgbaImage, b: &RgbaImage) -> f64 {
        assert_eq!(a.dimensions(), b.dimensions());
        let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
        let mut scores = vec![];
        for c in 0..3 {
            for (y, x) in
                (0..=a.height() - 8).flat_map(|y| (0..=a.width() - 8).map(move |x| (y, x)))
            {
                let value =
                    |im: &RgbaImage, i: u32| f64::from(im.get_pixel(x + i % 8, y + i / 8).0[c]);
                let mean = |f: &dyn Fn(u32) -> f64| (0..64).map(f).sum::<f64>() / 64.0;
                let (ma, mb) = (mean(&|i| value(a, i)), mean(&|i| value(b, i)));
                let va = mean(&|i| (value(a, i) - ma).powi(2));
                let vb = mean(&|i| (value(b, i) - mb).powi(2));
                let both = mean(&|i| (value(a, i) - ma) * (value(b, i) - mb));
                scores.push(
                    (2.0 * ma * mb + c1) * (2.0 * both + c2)
                        / ((ma * ma + mb * mb + c1) * (va + vb + c2)),
                );
            }
        }
        scores.iter().sum::<f64>() / scores.len() as f64
    }

    #[test]
    fn tc_m06_04_matches_the_reference_output() {
        for (name, w, h) in [("face", 40, 48), ("face", 80, 96), ("town", 48, 32)] {
            let (im, want) = (fixture(name), fixture(&format!("{name}-{w}x{h}")));
            let score = ssim(&resize_contrast(&im, w, h).unwrap(), &want);
            let plain = ssim(&resize_nearest(&im, w, h).unwrap(), &want);
            println!("{name} {w}×{h}: 이식 {score:.4}, nearest {plain:.4}");
            assert!(score >= 0.98, "{name} {w}×{h}: {score}");
            assert!(plain < 0.95, "기준 그림이 방식을 구별하지 못한다: {plain}");
        }
    }

    #[test]
    fn tc_m06_04_alpha_is_reduced_separately() {
        // 투명한 곳의 숨은 색이 달라도 결과는 같다.
        let sprite = |hidden: [u8; 3]| {
            let [r, g, b] = hidden;
            RgbaImage::from_fn(320, 320, |x, y| {
                let d = (x as i32 - 160).pow(2) + (y as i32 - 160).pow(2);
                match d {
                    0..14_400 => Rgba([200, (x / 2) as u8, 90, 255]),
                    14_400..16_900 => Rgba([30, 20, 40, 255]),
                    _ => Rgba([r, g, b, 0]),
                }
            })
        };
        let out = resize_contrast(&sprite([255, 0, 255]), 40, 40).unwrap();
        assert!(out == resize_contrast(&sprite([0, 255, 0]), 40, 40).unwrap());
        assert!(out.pixels().all(|p| p.0[3] == 255 || p.0 == [0; 4]));
        for (x, y, p) in out.enumerate_pixels() {
            let d = ((f64::from(x) - 19.5).powi(2) + (f64::from(y) - 19.5).powi(2)).sqrt();
            if d < 15.5 {
                assert_eq!(p.0[3], 255, "{x},{y}");
            } else if d > 17.0 {
                assert_eq!(p.0[3], 0, "{x},{y}");
            } else if p.0[3] > 0 {
                assert!(p.0[0] < 90, "윤곽선이 남아야 한다: {x},{y} {:?}", p.0);
            }
        }
        let empty = resize_contrast(&RgbaImage::new(64, 64), 8, 8).unwrap();
        assert!(empty.pixels().all(|p| p.0 == [0; 4]));
    }

    #[test]
    fn thin_and_uneven_sizes_work() {
        let im = fixture("town");
        for (w, h) in [(1, 1), (7, 30), (383, 255), (384, 256), (50, 1)] {
            assert_eq!(resize_contrast(&im, w, h).unwrap().dimensions(), (w, h));
        }
        assert!(resize_contrast(&im, 20_000, 20_000).is_err());
    }
}
