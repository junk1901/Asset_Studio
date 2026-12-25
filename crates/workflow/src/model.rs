//! 3D 모델 검사.

use std::sync::{Mutex, PoisonError};

use studio_core::{Finding, Result};
use studio_processing::mesh;
use studio_storage::{Library, asset, preset, project, revision};

use crate::{bundle::linked, pipeline::check_failed};

/// 원본과 함께 보관한 파일로 모양을 검사하고, 프로젝트의 규격과 대조한다. 검사하지 못하면 통과로 보지
/// 않고 오류로 남긴다.
pub fn check(lib: &Library, revision_id: &str, project_id: &str) -> Result<Vec<Finding>> {
    // 큰 모델은 파일의 열 배쯤 되는 메모리를 쓴다. 화면을 빨리 넘겨도 한 번에 하나만 검사한다.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);

    let (model, category, with, limit) = lib.read(|c| {
        let model = revision::get(c, revision_id)?;
        let limit = match project::get(c, project_id)?.preset_revision_id {
            Some(id) => preset::get(c, &id)?.spec.max_triangles,
            None => None,
        };
        let (_, category) = asset::label(c, &model.asset_id)?;
        let with = revision::sidecars(c, revision_id)?;
        Ok((model, category, with, limit))
    })?;
    let beside = |link: &str| {
        let names = with.iter().map(|(name, _)| name.as_str());
        let at = linked(&model.file_name, link, names)?;
        lib.read_blob(&with[at].1).ok()
    };
    let bytes = lib.read_blob(&model.hash)?;
    Ok(
        mesh::validate(&model.format, &bytes, &beside, category, limit)
            .unwrap_or_else(|e| vec![check_failed(&e)]),
    )
}
