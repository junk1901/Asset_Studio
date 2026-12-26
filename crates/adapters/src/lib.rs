//! 외부 프로그램과 서비스를 부르는 곳. 다른 크레이트는 프로세스를 직접 띄우지 않는다.

pub mod aseprite;
pub mod blender;
pub mod ffmpeg;
mod http;
#[cfg(any(test, feature = "mock"))]
pub mod mock;
pub mod model;
pub mod onnx;
pub mod process;
pub mod provider;
pub mod tool;
