//! ONNX 모델 실행. `ort`는 이 파일에서만 쓴다.

use std::{path::Path, sync::Mutex};

use ort::{environment::Environment, ep, session::Session, value::Tensor};
use studio_core::{AppError, ErrorCode, Result};

/// 프로세스에 하나만 만들 수 있다. 처음 연 실행 라이브러리를 앱을 끌 때까지 쓴다.
static ENVIRONMENT: Mutex<Option<Environment>> = Mutex::new(None);

fn failed(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::ModelFailed).with_detail(e)
}

fn environment(library: &Path) -> Result<Environment> {
    let mut made = ENVIRONMENT.lock().map_err(failed)?;
    if let Some(env) = &*made {
        return Ok(env.clone());
    }
    let env = ort::init_from(library)
        .map_err(failed)?
        .build()
        .map_err(failed)?;
    Ok(made.insert(env).clone())
}

pub struct Model(Session);

impl Model {
    pub fn open(library: &Path, model: &Path, threads: usize) -> Result<Self> {
        let session = Session::builder(&environment(library)?)
            .map_err(failed)?
            .with_intra_threads(threads)
            .map_err(failed)?
            // 메모리를 미리 넉넉히 잡지 않는다. BiRefNet lite가 7.7GB 대신 6.4GB를 쓴다.
            .with_execution_providers([ep::CPU::default().with_arena_allocator(false).build()])
            .map_err(failed)?
            .commit_from_file(model)
            .map_err(failed)?;
        Ok(Self(session))
    }

    /// 그림 하나를 넣고 첫 번째 결과를 받는다.
    pub fn run(&mut self, shape: [usize; 4], values: Vec<f32>) -> Result<Vec<f32>> {
        let input = Tensor::from_array((shape, values)).map_err(failed)?;
        let made = self.0.run(ort::inputs![input]).map_err(failed)?;
        let (_, values) = made[0].try_extract_tensor::<f32>().map_err(failed)?;
        Ok(values.to_vec())
    }
}
