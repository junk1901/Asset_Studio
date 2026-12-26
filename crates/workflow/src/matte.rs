//! 그림에서 배경을 지운다.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use studio_adapters::{
    model::{self, Remote},
    onnx::Model,
};
use studio_core::{AppError, BackgroundRemove, ErrorCode, ModelFile, Result, recipe::Op};
use studio_processing::matte;
use studio_storage::Library;

use crate::{Item, pipeline, scheduler::Amounts, sheet};

/// 이 PC에 받아 둔 파일.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFiles {
    pub library: PathBuf,
    pub model: PathBuf,
    pub name: String,
    pub sha256: String,
}

impl ModelFiles {
    /// 다 받았을 때만 돌려준다.
    pub fn find(folder: &Path, [library, model]: [Remote; 2]) -> Result<Self> {
        let found = |r: &Remote| {
            let path = r.path(folder);
            if path.is_file() {
                Ok(path)
            } else {
                Err(AppError::new(ErrorCode::ModelMissing).with_detail(r.name))
            }
        };
        Ok(Self {
            library: found(&library)?,
            model: found(&model)?,
            name: model.name.into(),
            sha256: model.sha256,
        })
    }

    /// 그림 하나를 모델에 넣고 나온 값을 받는다. 큰 메모리는 돌아오기 전에 놓는다.
    pub fn run(&self, shape: [usize; 4], values: Vec<f32>, item: &Item) -> Result<Vec<f32>> {
        model::verify(&self.model, &self.sha256)?;
        item.cancel.check()?;
        let threads = rayon::current_num_threads();
        let made = Model::open(&self.library, &self.model, threads)?.run(shape, values)?;
        item.cancel.check()?;
        Ok(made)
    }
}

/// 화면에 보여 줄 목록. 승인하기 전에 출처와 라이선스를 볼 수 있어야 한다.
pub fn listed(folder: &Path, files: [Remote; 2]) -> Vec<ModelFile> {
    let show = |r: Remote| ModelFile {
        name: r.name.into(),
        source: r.source.into(),
        license: r.license.into(),
        size: r.size,
        ready: r.path(folder).is_file(),
        sha256: r.sha256,
    };
    files.into_iter().map(show).collect()
}

/// 계산에 쓰는 자원. 스레드는 상한까지 쓰므로 다른 일과 함께 하지 않는다.
/// 메모리는 실제로 재서 정했다(phase2.md의 T2-08).
pub fn need() -> Amounts {
    Amounts {
        threads: u32::MAX,
        ..Amounts::memory(7 << 30)
    }
}

pub fn remove(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    files: &ModelFiles,
    item: &Item,
) -> Result<String> {
    if sheet::meta(lib, revision_id)?.is_some() {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("시트는 나누기 전의 그림에서 배경을 지워 주세요"));
    }
    let image = pipeline::load_image(lib, revision_id)?;
    let side = matte::SIDE as usize;
    let raw = files.run([1, 3, side, side], matte::prepare(&image), item)?;
    let mask = matte::mask(&raw, image.dimensions())?;
    let made = matte::cut(&image, &mask);
    let op = Op::BackgroundRemove(BackgroundRemove {
        model: files.name.clone(),
        sha256: files.sha256.clone(),
    });
    sheet::attach_masked(
        lib,
        project_id,
        revision_id,
        op,
        (&made, None, &[&made]),
        Some(&matte::mask_image(&mask)),
        item,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Env, tiny};
    use studio_core::SourceOrigin;
    use studio_processing::{Rgba, RgbaImage, encode_png};
    use studio_storage::{asset, revision};

    #[test]
    fn background_becomes_transparent_and_the_mask_is_kept() {
        let Some(files) = tiny() else {
            eprintln!("onnxruntime.dll이 없어 건너뜁니다");
            return;
        };
        let env = Env::new();
        // 어두운 배경 위의 밝은 사각형.
        let im = RgbaImage::from_fn(60, 40, |x, y| {
            let inside = (20..40).contains(&x) && (10..30).contains(&y);
            Rgba(if inside {
                [250, 240, 230, 255]
            } else {
                [4, 5, 6, 255]
            })
        });
        let png = encode_png(&im).unwrap();
        let (asset_id, original) =
            env.import("주인공.png", &png, Env::source(SourceOrigin::SelfMade));
        let made = remove(&env.lib, &env.project, &original, &files, &env.item()).unwrap();
        let out = pipeline::load_image(&env.lib, &made).unwrap();
        assert_eq!(out.dimensions(), (60, 40));
        let [r, g, b, a] = out.get_pixel(30, 20).0;
        assert_eq!([r, g, b], [250, 240, 230], "색은 그대로다");
        // 크기를 바꿀 때 경계가 조금 튀어 0과 255에 딱 맞지는 않는다.
        assert!(a > 240, "{a}");
        assert!(out.get_pixel(3, 3).0[3] < 15);

        let d = env.lib.read(|c| asset::detail(c, &asset_id)).unwrap();
        assert_eq!(d.row.base_id, made, "이 그림에서 변환을 시작한다");
        let recipe = d.revisions[0].recipe.clone().unwrap();
        let Op::BackgroundRemove(p) = &recipe.nodes[0].op else {
            panic!("{recipe:?}")
        };
        assert_eq!(p.sha256, files.sha256);
        let mask = env.lib.read(|c| revision::mask(c, &made)).unwrap().unwrap();
        assert!(env.lib.read_blob(&mask).unwrap().starts_with(b"\x89PNG"));

        // 다른 모델로 바뀌었으면 실행하지 않는다.
        let changed = ModelFiles {
            sha256: "0".repeat(64),
            ..files
        };
        let e = remove(&env.lib, &env.project, &original, &changed, &env.item()).unwrap_err();
        assert_eq!(e.code, ErrorCode::HashMismatch);
    }

    #[test]
    fn missing_model_is_explained() {
        let dir = tempfile::tempdir().unwrap();
        let e = ModelFiles::find(dir.path(), model::background()).unwrap_err();
        assert_eq!(e.code, ErrorCode::ModelMissing);
        assert!(
            listed(dir.path(), model::background())
                .iter()
                .all(|f| !f.ready)
        );
    }
}
