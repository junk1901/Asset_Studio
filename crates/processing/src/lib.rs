//! 이미지 계산. DB와 외부 프로세스를 모른다.

pub mod decode;
pub mod pixel;
pub mod probe;

pub use decode::{Decoded, Limits, decode, encode_png, guard};
pub use image::{Rgba, RgbaImage};
pub use probe::{Probe, probe};
