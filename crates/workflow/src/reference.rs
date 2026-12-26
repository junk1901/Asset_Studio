//! 방향별 묶음의 그림을 3D를 만들기 좋게 맞춘다.

use std::sync::{Mutex, PoisonError};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use studio_core::{
    AppError, ErrorCode, JobOutput, Recipe, ReferenceCheck, ReferenceView, Result, recipe::Op,
};
use studio_processing::{
    consistency, encode_png, matte,
    reference::{self as calc, SIDE},
};
use studio_storage::{Library, Source, asset, reference, revision};

use crate::{Item, pipeline, scheduler::Amounts, sheet};

/// 맞출 그림 하나.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct View {
    pub azimuth_deg: f64,
    pub revision_id: String,
    pub label: String,
}

/// 원본을 모두 펴 놓고 하나씩 맞춘다. 크기를 바꾸는 동안 원본의 몇 배를 잠깐 더 쓴다.
pub fn need(lib: &Library, views: &[View]) -> Amounts {
    let one = |v: &View| {
        let hash = lib
            .read(|c| revision::get(c, &v.revision_id))
            .map(|r| r.hash);
        hash.map_or(0, |h| pipeline::need(lib, &h, []).memory)
    };
    let all = views.iter().map(one);
    let largest = all.clone().max().unwrap_or(0);
    let made = u64::from(SIDE) * u64::from(SIDE) * 16;
    Amounts::memory(all.sum::<u64>() + largest * 4 + made)
}

/// 맞춘 그림이 쓸 만한지, 서로 맞는지 본다. 모두 맞춘 묶음만 받는다.
pub fn check(lib: &Library, set_id: &str) -> Result<ReferenceCheck> {
    // 큰 그림을 여러 장 편다. 묶음이 많은 화면에서도 한 번에 하나만 검사한다.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);

    let views = lib.read(|c| reference::get(c, set_id))?.views;
    let one = |v: &ReferenceView| {
        let (align, size) = lib.read(|c| {
            let made = revision::get(c, &v.revision_id)?;
            let first = made.recipe.and_then(|r| r.nodes.into_iter().next());
            let (Some(Op::ReferenceAlign(align)), Some(parent)) =
                (first.map(|n| n.op), made.parent_id)
            else {
                return Err(AppError::new(ErrorCode::InvalidInput)
                    .with_detail("크기와 발 위치를 먼저 맞춰 주세요"));
            };
            let from = revision::get(c, &parent)?;
            Ok((align, (from.width.unwrap_or(1), from.height.unwrap_or(1))))
        })?;
        let image = pipeline::load_image(lib, &v.revision_id)?;
        Ok(consistency::measure(v.azimuth_deg, &image, &align, size))
    };
    let measured: Vec<_> = views.par_iter().map(one).collect::<Result<_>>()?;
    let (findings, scores) = consistency::check(&measured);
    Ok(ReferenceCheck { findings, scores })
}

/// 모두 맞춘 다음 한꺼번에 저장하고 묶음이 새 그림을 가리키게 한다. 하나라도 안 되면 아무것도 바꾸지 않는다.
pub fn align(lib: &Library, set_id: &str, views: &[View], item: &Item) -> Result<Vec<String>> {
    let attempt = item
        .attempt
        .as_ref()
        .ok_or_else(|| AppError::new(ErrorCode::Internal).with_detail("작업 기록이 없습니다"))?;
    let mut subjects = vec![];
    for v in views {
        item.cancel.check()?;
        // 어느 그림 때문인지 알 수 있게 이름을 붙인다.
        let whose = |mut e: AppError| {
            e.detail = Some(format!("{}: {}", v.label, e.detail.unwrap_or_default()));
            e
        };
        let image = pipeline::load_image(lib, &v.revision_id).map_err(whose)?;
        subjects.push(calc::find(image).map_err(whose)?);
    }
    let height = calc::height(&subjects);
    let mut files = vec![];
    let mut made = vec![];
    for subject in &subjects {
        item.cancel.check()?;
        let (image, op) = calc::place(subject, height);
        files.push(encode_png(&image)?);
        files.push(encode_png(&matte::mask_image(&calc::silhouette(&image)))?);
        let recipe = Recipe::single("align", Op::ReferenceAlign(op), None);
        made.push((sheet::media(&image, false, false), recipe));
    }
    let sources: Vec<_> = files.iter().map(|f| Source::Bytes(f)).collect();
    let staged = lib.stage(item.job_id.as_deref(), &sources, &item.cancel)?;
    item.wait_turn()?;
    staged.commit(&vec!["png"; files.len()], |tx, files| {
        let mut ids = vec![];
        for ((v, (media, recipe)), file) in views.iter().zip(&made).zip(files.chunks(2)) {
            let parent = revision::get(tx, &v.revision_id)?;
            asset::insert_media(tx, &file[0].hash, media)?;
            let id = revision::insert_derived(
                tx,
                &revision::NewDerived {
                    asset_id: &parent.asset_id,
                    parent_id: Some(&parent.id),
                    inputs: &[&parent.id],
                    recipe,
                    node_run_id: &attempt.node_id,
                    file_name: &format!("{}.png", sheet::stem(&parent.file_name)),
                    hash: &file[0].hash,
                    sheet: None,
                    mask: Some(&file[1].hash),
                },
            )?;
            reference::replace(tx, set_id, v.azimuth_deg, &id)?;
            ids.push(id);
        }
        let output = JobOutput::Revision {
            revision_id: ids[0].clone(),
            asset_id: Some(revision::get(tx, &ids[0])?.asset_id),
        };
        item.succeed(tx, &output)?;
        Ok(ids)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{jobs::JobSpec, testing::Env};
    use studio_core::{ReferencePlace, ReferenceSet, RevisionState, SourceOrigin, StylePreset};
    use studio_processing::{Rgba, RgbaImage};

    /// 흰 배경에 선 사람 대신 놓은 네모.
    fn figure(w: u32, h: u32, tall: u32) -> Vec<u8> {
        encode_png(&RgbaImage::from_fn(w, h, |x, y| {
            let on = x.abs_diff(w / 2) < tall / 6 && (9..9 + tall).contains(&y);
            Rgba(if on {
                [180, 40, 40, 255]
            } else {
                [255, 255, 255, 255]
            })
        }))
        .unwrap()
    }

    fn bundle(env: &Env, pictures: &[(&str, Vec<u8>, f64)]) -> (ReferenceSet, Vec<String>) {
        let (mut assets, mut places) = (vec![], vec![]);
        for (name, png, azimuth_deg) in pictures {
            let mine = Env::source(SourceOrigin::SelfMade);
            let (asset, revision_id) = env.import(name, png, mine);
            assets.push(asset);
            places.push(ReferencePlace {
                azimuth_deg: *azimuth_deg,
                revision_id,
            });
        }
        let set = env
            .lib
            .write(|tx| reference::save(tx, None, &env.project, "소녀", &places))
            .unwrap();
        (set, assets)
    }

    fn run(env: &Env, set: &ReferenceSet) -> Result<Vec<String>> {
        let JobSpec::Align { set_id, views, .. } = JobSpec::align(&env.lib, &set.id)? else {
            unreachable!()
        };
        align(&env.lib, &set_id, &views, &env.item())
    }

    #[test]
    fn a_set_is_aligned_together_and_the_asset_list_stays_the_same() {
        let env = Env::new();
        let (set, assets) = bundle(
            &env,
            &[
                ("앞.png", figure(120, 200, 150), 0.0),
                ("왼쪽.png", figure(400, 300, 280), 90.0),
            ],
        );
        assert!(set.views.iter().all(|v| !v.aligned));
        let row = |id: &str| env.lib.read(|c| asset::detail(c, id)).unwrap().row;
        let before = assets.iter().map(|id| row(id)).collect::<Vec<_>>();

        let first = run(&env, &set).unwrap();
        let now = env.lib.read(|c| reference::get(c, &set.id)).unwrap();
        assert_eq!(
            now.views.iter().map(|v| &v.revision_id).collect::<Vec<_>>(),
            first.iter().collect::<Vec<_>>()
        );
        for v in &now.views {
            assert!(v.aligned);
            assert_eq!((v.width, v.height), (SIDE, SIDE));
            let mask = env.lib.read(|c| revision::mask(c, &v.revision_id)).unwrap();
            assert!(mask.is_some(), "실루엣이 그림에 붙어 있다");
        }
        assert_eq!(
            assets.iter().map(|id| row(id)).collect::<Vec<_>>(),
            before,
            "목록의 그림과 상태는 그대로다"
        );

        // 다시 맞추면 맞춘 그림이 아니라 원본에서 시작하고, 앞의 것은 남는다. (TC-M21-04)
        let again = run(&env, &set).unwrap();
        for ((id, old), v) in again.iter().zip(&first).zip(&set.views) {
            let made = env.lib.read(|c| revision::get(c, id)).unwrap();
            assert_eq!(made.parent_id.as_ref(), Some(&v.revision_id));
            assert_eq!(made.state, RevisionState::InReview);
            assert_eq!(
                made.hash,
                env.lib.read(|c| revision::get(c, old)).unwrap().hash
            );
        }

        // 도트로 바꾼 결과는 맞춘 그림이 있어도 최신으로 보인다.
        let recipe = Recipe::from_preset("", &StylePreset::default());
        let recipe = Recipe {
            preset_revision_id: Some(env.use_preset().id),
            ..recipe
        };
        let dots = env.convert(&set.views[0].revision_id, &recipe);
        run(&env, &set).unwrap();
        assert_eq!(row(&assets[0]).revision_id, dots);
    }

    #[test]
    fn an_aligned_set_is_checked_from_the_pictures_it_came_from() {
        let env = Env::new();
        let (set, _) = bundle(
            &env,
            &[
                ("앞.png", figure(400, 700, 600), 0.0),
                ("뒤.png", figure(400, 700, 540), 180.0),
                ("왼쪽.png", figure(120, 200, 150), 90.0),
            ],
        );
        let e = check(&env.lib, &set.id).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        run(&env, &set).unwrap();
        let found = check(&env.lib, &set.id).unwrap();
        // 묶음은 앞, 왼쪽, 뒤 순서다. 왼쪽은 작고, 뒤는 앞과 같은 크기의 그림에 작게 그렸다.
        assert_eq!(found.scores, [100, 50, 100]);
        let rules = found.findings.iter().map(|f| f.rule_id.as_str());
        assert_eq!(
            rules.collect::<Vec<_>>(),
            ["reference.resolution", "reference.height"]
        );
        assert_eq!(found.findings[1].evidence["azimuths"][0], 180.0);
    }

    #[test]
    fn one_bad_picture_changes_nothing_and_is_named() {
        let env = Env::new();
        let busy = RgbaImage::from_fn(64, 64, |x, y| Rgba([x as u8 * 4, y as u8 * 4, 90, 255]));
        let (set, _) = bundle(
            &env,
            &[
                ("앞.png", figure(120, 200, 150), 0.0),
                ("뒤.png", encode_png(&busy).unwrap(), 180.0),
            ],
        );
        let revisions = env.count("revision");
        let e = run(&env, &set).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert!(e.detail.unwrap().starts_with("뒤: 배경이 남아"));
        assert_eq!(env.count("revision"), revisions);
        assert_eq!(env.lib.read(|c| reference::get(c, &set.id)).unwrap(), set);
    }

    #[test]
    fn a_picture_removed_while_working_stays_out() {
        let env = Env::new();
        let (set, _) = bundle(
            &env,
            &[
                ("앞.png", figure(120, 200, 150), 0.0),
                ("뒤.png", figure(120, 200, 150), 180.0),
            ],
        );
        let JobSpec::Align { views, .. } = JobSpec::align(&env.lib, &set.id).unwrap() else {
            unreachable!()
        };
        let front = ReferencePlace {
            azimuth_deg: 0.0,
            revision_id: set.views[0].revision_id.clone(),
        };
        env.lib
            .write(|tx| reference::save(tx, Some(&set.id), &env.project, "소녀", &[front]))
            .unwrap();
        align(&env.lib, &set.id, &views, &env.item()).unwrap();
        let now = env.lib.read(|c| reference::get(c, &set.id)).unwrap();
        assert_eq!(now.views.len(), 1);
        assert!(now.views[0].aligned);
    }
}
