//! 라이선스 기록과 리비전의 권리 판정.

use std::{collections::BTreeSet, path::Path};

use studio_core::{
    Cancel, License, LicenseTerms, Notice, Result, Rights, RightsState, SourceInfo,
    license::{RightsProblem, strictest},
};
use studio_storage::{Library, Source, asset, license, revision, rusqlite::Connection};

/// 라이선스를 기록하고 에셋에 연결한다. 증빙 파일은 라이브러리에 사본을 보관한다.
pub fn add(
    lib: &Library,
    terms: &LicenseTerms,
    proof: Option<&Path>,
    asset_ids: &[String],
) -> Result<License> {
    let sources: Vec<_> = proof.map(Source::File).into_iter().collect();
    let format = proof
        .and_then(|p| p.extension())
        .map_or("bin".into(), |e| e.to_string_lossy().to_lowercase());
    let formats: Vec<_> = sources.iter().map(|_| format.as_str()).collect();
    lib.stage(None, &sources, &Cancel::default())?
        .commit(&formats, |tx, files| {
            let saved = license::create(tx, terms, files.first().map(|f| f.hash.as_str()))?;
            for asset in asset_ids {
                license::attach(tx, asset, &saved.id)?;
            }
            Ok(saved)
        })
}

pub fn attach(lib: &Library, asset_id: &str, license_id: &str) -> Result<()> {
    lib.write(|tx| license::attach(tx, asset_id, license_id))
}

pub fn detach(lib: &Library, asset_id: &str, license_id: &str) -> Result<()> {
    lib.write(|tx| license::detach(tx, asset_id, license_id))
}

pub fn set_source(lib: &Library, asset_id: &str, source: &SourceInfo) -> Result<()> {
    lib.write(|tx| license::set_source(tx, asset_id, source))
}

/// 리비전을 만드는 데 쓴 모든 에셋을 모아 가장 엄격한 상태를 돌려준다.
pub fn rights(lib: &Library, revision_id: &str) -> Result<Rights> {
    lib.read(|c| rights_in(c, revision_id))
}

pub fn rights_in(db: &Connection, revision_id: &str) -> Result<Rights> {
    let mut assets = BTreeSet::new();
    for id in revision::lineage(db, revision_id)? {
        assets.insert(revision::get(db, &id)?.asset_id);
    }
    let (mut states, mut problems, mut licenses) = (vec![], vec![], vec![]);
    for asset_id in assets {
        let (state, missing) = license::state(db, &asset_id)?;
        states.push(state);
        licenses.extend(license::for_asset(db, &asset_id)?);
        if state != RightsState::Cleared {
            problems.push(RightsProblem {
                asset_name: asset::label(db, &asset_id)?.0,
                asset_id,
                state,
                missing,
            });
        }
    }
    licenses.sort_by(|a, b| a.id.cmp(&b.id));
    licenses.dedup_by(|a, b| a.id == b.id);
    Ok(Rights {
        state: strictest(states),
        problems,
        license_ids: licenses.iter().map(|l| l.id.clone()).collect(),
        notices: licenses.into_iter().filter_map(notice).collect(),
    })
}

fn notice(l: License) -> Option<Notice> {
    let text = l.terms.attribution_text.filter(|t| !t.trim().is_empty());
    (text.is_some() || l.terms.share_alike).then(|| Notice {
        license_id: l.id,
        text: text.unwrap_or_else(|| l.terms.name.clone()),
        name: l.terms.name,
        source_url: l.terms.source_url,
        share_alike: l.terms.share_alike,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use studio_core::{ErrorCode, Permission, Recipe, RightsState, SourceOrigin};

    fn cc_by() -> LicenseTerms {
        LicenseTerms {
            name: "CC BY 4.0".into(),
            spdx: Some("CC-BY-4.0".into()),
            source_url: Some("https://example.com/tree".into()),
            creator: Some("Kim".into()),
            commercial_use: Permission::Yes,
            modification: Permission::Yes,
            attribution_text: Some("Tree by Kim (CC BY 4.0)".into()),
            share_alike: false,
            terms_captured_at: None,
        }
    }

    fn mine() -> SourceInfo {
        SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        }
    }

    #[test]
    fn tc_m22_02_unknown_input_three_steps_back_is_found() {
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let (asset, mut id) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Unknown),
        );
        for _ in 0..3 {
            id = env.convert(&id, &recipe);
        }
        let palette = preset.spec.palette_revision_id.unwrap();
        let palette = env
            .lib
            .read(|c| revision::get(c, &palette))
            .unwrap()
            .asset_id;

        let r = rights(&env.lib, &id).unwrap();
        assert_eq!(r.state, RightsState::Unknown);
        assert_eq!(r.problems.len(), 2, "{r:?}");

        set_source(&env.lib, &asset, &mine()).unwrap();
        let r = rights(&env.lib, &id).unwrap();
        assert_eq!(r.state, RightsState::Unknown, "팔레트도 입력이다");
        assert_eq!(r.problems[0].asset_id, palette);

        set_source(&env.lib, &palette, &mine()).unwrap();
        let r = rights(&env.lib, &id).unwrap();
        assert_eq!((r.state, r.problems.len()), (RightsState::Cleared, 0));
    }

    #[test]
    fn tc_m22_03_attribution_survives_mixing_with_own_work() {
        let env = Env::new();
        let preset = env.use_preset();
        let palette = preset.spec.palette_revision_id.clone().unwrap();
        let palette = env
            .lib
            .read(|c| revision::get(c, &palette))
            .unwrap()
            .asset_id;
        set_source(&env.lib, &palette, &mine()).unwrap();
        let (asset, original) = env.import(
            "나무.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Editor),
        );
        let license = add(&env.lib, &cc_by(), None, std::slice::from_ref(&asset)).unwrap();
        let id = env.convert(&original, &Recipe::from_preset(&preset.id, &preset.spec));
        let r = rights(&env.lib, &id).unwrap();
        assert_eq!(r.state, RightsState::Cleared);
        assert_eq!(r.notices.len(), 1);
        assert_eq!(r.notices[0].license_id, license.id);
        assert_eq!(r.notices[0].text, "Tree by Kim (CC BY 4.0)");
        assert_eq!(
            state(&env, &asset),
            "cleared",
            "목록에 쓰는 값도 같이 바뀐다"
        );

        detach(&env.lib, &asset, &license.id).unwrap();
        assert_eq!(rights(&env.lib, &id).unwrap().state, RightsState::Unknown);
        assert_eq!(state(&env, &asset), "unknown");
    }

    fn state(env: &Env, asset: &str) -> String {
        env.lib
            .read(|c| {
                Ok(c.query_row(
                    "SELECT rights_state FROM asset WHERE id = ?1",
                    [asset],
                    |r| r.get(0),
                )?)
            })
            .unwrap()
    }

    #[test]
    fn proof_file_is_kept_in_the_library() {
        let env = Env::new();
        let (asset, id) = env.import(
            "구매.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Store),
        );
        add(&env.lib, &cc_by(), None, std::slice::from_ref(&asset)).unwrap();
        assert_eq!(
            rights(&env.lib, &id).unwrap().state,
            RightsState::ReviewRequired
        );
        let proof = env.file("영수증.PDF", b"%PDF-1.7 receipt");
        let saved = add(
            &env.lib,
            &cc_by(),
            Some(&proof),
            std::slice::from_ref(&asset),
        )
        .unwrap();
        std::fs::remove_file(&proof).unwrap();
        assert_eq!(
            env.lib
                .read_blob(saved.proof_hash.as_ref().unwrap())
                .unwrap(),
            b"%PDF-1.7 receipt"
        );
        // 증빙 없는 기록도 남아 있으므로 아직 확인이 필요하다.
        assert_eq!(
            rights(&env.lib, &id).unwrap().state,
            RightsState::ReviewRequired
        );
        let old = env
            .lib
            .read(|c| license::for_asset(c, &asset))
            .unwrap()
            .remove(0);
        detach(&env.lib, &asset, &old.id).unwrap();
        assert_eq!(rights(&env.lib, &id).unwrap().state, RightsState::Cleared);
    }

    #[test]
    fn invalid_requests_leave_nothing_behind() {
        let env = Env::new();
        let unnamed = LicenseTerms {
            name: "  ".into(),
            ..cc_by()
        };
        assert_eq!(
            add(&env.lib, &unnamed, None, &[]).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            add(&env.lib, &cc_by(), None, &["없음".into()])
                .unwrap_err()
                .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            set_source(&env.lib, "없음", &mine()).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(env.count("license_record"), 0);
    }
}
