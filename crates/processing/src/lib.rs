//! 이미지 계산. DB와 외부 프로세스를 모른다.

pub mod anim;
pub mod atlas;
pub mod check;
pub mod consistency;
pub mod contrast;
pub mod decode;
pub mod finish;
mod layered;
pub mod links;
pub mod maps;
pub mod matte;
pub mod mesh;
mod mode;
pub mod pixel;
pub mod probe;
pub mod recipe;
pub mod reference;
pub mod snap;
mod superpixel;
pub mod svg;
pub mod turntable;

pub use check::check_image;
pub use contrast::contrast_memory;
pub use decode::{
    Decoded, Limits, decode, dimensions, dimensions_in, encode_png, guard, image_memory,
};
pub use image::{Rgba, RgbaImage};
pub use probe::{Probe, probe};
pub use recipe::{run_frames, run_op, run_recipe};
pub use superpixel::superpixel_memory;
