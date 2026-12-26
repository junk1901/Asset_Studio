//! 승인과 반려.

use studio_core::{
    AppError, Decision, DecisionRequest, ErrorCode, Result, Revision, RevisionOrigin,
    RevisionState, Severity,
};
use studio_storage::{Library, project, revision};

use crate::{model, pipeline};

pub fn decide(lib: &Library, request: &DecisionRequest) -> Result<Revision> {
    use RevisionState::{Approved, Draft, InReview, Rejected, Superseded};
    let target = lib.read(|c| revision::get(c, &request.revision_id))?;
    let state = match (request.decision, target.state) {
        (Decision::Approved, Draft | InReview | Rejected | Superseded) => Approved,
        (Decision::Rejected, Draft | InReview | Approved) => Rejected,
        (Decision::Revoked, Approved) => InReview,
        (_, now) => return Err(AppError::new(ErrorCode::InvalidState).with_detail(now.as_str())),
    };
    let waived = if state == Approved {
        check_before_approval(lib, &target, request)?
    } else {
        vec![]
    };
    lib.write(|tx| {
        // 검사하는 사이 다른 결정이 들어왔으면 다시 보게 한다.
        if revision::get(tx, &target.id)?.state != target.state {
            return Err(ErrorCode::InvalidState.into());
        }
        revision::record_decision(
            tx,
            &target,
            request.decision,
            state,
            request.note.trim(),
            &waived,
        )?;
        revision::get(tx, &target.id)
    })
}

/// 승인해도 되는지 확인하고, 예외로 처리한 규칙을 돌려준다.
fn check_before_approval(
    lib: &Library,
    target: &Revision,
    request: &DecisionRequest,
) -> Result<Vec<String>> {
    lib.read_blob(&target.hash)?;
    if target.model.is_some() {
        let findings = model::check(lib, &target.id, &request.project_id)?;
        lib.write(|tx| revision::set_findings(tx, &target.id, &findings))?;
    }
    // 변환 결과는 만들 때 검사했다. 원본은 지금 이 프로젝트의 규격으로 검사한다.
    if target.origin == RevisionOrigin::Original && target.width.is_some() {
        let preset = lib
            .read(|c| project::get(c, &request.project_id))?
            .preset_revision_id;
        let findings = match preset {
            Some(id) => {
                pipeline::check_frames(lib, &[&pipeline::load_image(lib, &target.id)?], &id)?
            }
            None => vec![],
        };
        lib.write(|tx| revision::set_findings(tx, &target.id, &findings))?;
    }
    let mut errors: Vec<_> = lib
        .read(|c| revision::findings(c, &target.id))?
        .into_iter()
        .filter(|f| f.severity == Severity::Error)
        .map(|f| f.rule_id)
        .collect();
    errors.sort();
    let open: Vec<_> = errors
        .iter()
        .filter(|rule| !request.waived_rules.contains(rule))
        .cloned()
        .collect();
    if !open.is_empty() {
        return Err(AppError::new(ErrorCode::ApprovalBlocked).with_detail(open.join(", ")));
    }
    if !errors.is_empty() && request.note.trim().is_empty() {
        return Err(AppError::new(ErrorCode::ApprovalBlocked)
            .with_detail("예외로 허용하는 사유를 적어 주세요"));
    }
    Ok(errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, import::import_file, testing::Env};
    use std::fs;
    use studio_core::{
        Category, ExportItemRequest, ExportRequest, ExportUsage, ImportOptions, Recipe,
        SourceOrigin, StylePreset,
    };
    use studio_storage::preset;

    fn request(env: &Env, id: &str, decision: Decision) -> DecisionRequest {
        DecisionRequest {
            revision_id: id.into(),
            project_id: env.project.clone(),
            decision,
            note: String::new(),
            waived_rules: vec![],
        }
    }

    fn state(env: &Env, id: &str) -> RevisionState {
        env.lib.read(|c| revision::get(c, id)).unwrap().state
    }

    #[test]
    fn tc_m20_02_errors_block_approval_until_waived_with_reason() {
        let env = Env::new();
        env.use_preset();
        // 원본은 128px가 아니고 팔레트 밖의 색이 있다.
        let (_, id) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let mut r = request(&env, &id, Decision::Approved);
        let e = decide(&env.lib, &r).unwrap_err();
        assert_eq!(e.code, ErrorCode::ApprovalBlocked);
        assert!(e.detail.unwrap().contains("size.canvas"));
        assert_eq!(
            (state(&env, &id), env.count("approval")),
            (RevisionState::Draft, 0)
        );
        // 막힌 이유를 화면에서 볼 수 있어야 한다.
        assert_eq!(
            env.lib.read(|c| revision::findings(c, &id)).unwrap().len(),
            2
        );

        r.waived_rules = vec!["size.canvas".into(), "palette.outside".into()];
        assert_eq!(
            decide(&env.lib, &r).unwrap_err().code,
            ErrorCode::ApprovalBlocked,
            "사유 없음"
        );
        r.note = "참고용 원화라 규격을 적용하지 않음".into();
        r.waived_rules.pop();
        assert_eq!(
            decide(&env.lib, &r).unwrap_err().code,
            ErrorCode::ApprovalBlocked,
            "일부만 예외"
        );
        r.waived_rules.push("palette.outside".into());
        r.waived_rules.push("없는.규칙".into());
        assert_eq!(decide(&env.lib, &r).unwrap().state, RevisionState::Approved);

        let (note, waived): (String, String) = env
            .lib
            .read(|c| {
                Ok(
                    c.query_row("SELECT note, waived_rules_json FROM approval", [], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?,
                )
            })
            .unwrap();
        assert_eq!(note, r.note);
        assert_eq!(
            waived, r#"["palette.outside","size.canvas"]"#,
            "실제로 어긴 규칙만 남긴다"
        );
    }

    #[test]
    fn tc_m20_06_models_that_break_the_rules_cannot_be_exported() {
        let env = Env::new();
        let robot = |name: &str| fs::read(format!("../../tests/fixtures/model/{name}")).unwrap();
        let source = || Env::source(SourceOrigin::SelfMade);
        let (_, id) = env.import("robot.glb", &robot("robot.glb"), source());
        let approve = |id: &str, waived: &[&str]| {
            let mut r = request(&env, id, Decision::Approved);
            r.waived_rules = waived.iter().map(|w| (*w).to_owned()).collect();
            r.note = "시험".into();
            decide(&env.lib, &r)
        };
        let found = || env.lib.read(|c| revision::findings(c, &id)).unwrap();

        // 규격을 정하지 않아도 모양은 검사한다.
        assert_eq!(model::check(&env.lib, &id, &env.project).unwrap(), []);
        let preset = StylePreset {
            max_triangles: Some(20),
            ..Default::default()
        };
        env.lib
            .write(|tx| {
                let p = preset::save(tx, "작은 모델", &preset)?;
                project::set_preset(tx, &env.project, Some(&p.id))
            })
            .unwrap();
        let e = approve(&id, &[]).unwrap_err();
        assert_eq!(
            (e.code, e.detail.as_deref()),
            (ErrorCode::ApprovalBlocked, Some("mesh.poly_limit"))
        );
        assert_eq!(found()[0].rule_id, "mesh.poly_limit");
        let export = ExportRequest {
            project_id: env.project.clone(),
            target_dir: env.dir.path().to_string_lossy().into(),
            usage: ExportUsage::NonCommercial,
            items: vec![ExportItemRequest {
                revision_id: id.clone(),
                path: None,
            }],
        };
        let e = crate::export::plan(&env.lib, &export).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotApproved);
        let done = approve(&id, &["mesh.poly_limit"]).unwrap();
        assert_eq!(done.state, RevisionState::Approved);

        // 함께 쓰는 파일이 없어 검사하지 못하면 통과가 아니다.
        let (_, alone) = env.import("robot.gltf", &robot("robot.gltf"), source());
        let found = model::check(&env.lib, &alone, &env.project).unwrap();
        assert_eq!(found[0].rule_id, "check.failed");
        let e = approve(&alone, &["mesh.poly_limit"]).unwrap_err();
        assert_eq!(e.detail.as_deref(), Some("check.failed"));
    }

    #[test]
    fn a_model_is_checked_with_the_files_kept_beside_it() {
        let env = Env::new();
        let robot = |name: &str| fs::read(format!("../../tests/fixtures/model/{name}")).unwrap();
        fs::create_dir(env.dir.path().join("그림")).unwrap();
        let text = String::from_utf8(robot("robot.gltf")).unwrap();
        let text = text.replace("robot.bin", "%EA%B7%B8%EB%A6%BC/robot.bin");
        env.file("그림/robot.bin", &robot("robot.bin"));
        env.file("robot.png", &robot("robot.png"));
        env.file("robot.gltf", text.as_bytes());
        let unit = crate::bundle::scan(vec![env.dir.path().join("robot.gltf")]).remove(0);
        assert_eq!(unit.with.len(), 0, "파일 하나만 고르면 옆의 파일은 모른다");
        let zip = env.file(
            "로봇.zip",
            &crate::bundle::tests::zip(&[
                ("가/robot.gltf", text.as_bytes()),
                ("가/그림/robot.bin", &robot("robot.bin")),
                ("가/robot.png", &robot("robot.png")),
            ]),
        );
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Character,
            source: Env::source(SourceOrigin::SelfMade),
            keep_unreadable: true,
        };
        let unit = crate::bundle::scan(vec![zip]).remove(0);
        let done = import_file(&env.lib, &unit, &options, None, &Item::default()).unwrap();
        let asset = done.asset_id.unwrap();
        let id = env.lib.read(|c| revision::list(c, &asset)).unwrap()[0]
            .id
            .clone();
        assert_eq!(model::check(&env.lib, &id, &env.project).unwrap(), []);
    }

    #[test]
    fn approving_a_new_result_supersedes_the_old_one() {
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let (_, original) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let a = env.convert(&original, &recipe);
        let b = env.convert(&original, &recipe);
        decide(&env.lib, &request(&env, &a, Decision::Approved)).unwrap();
        decide(&env.lib, &request(&env, &b, Decision::Approved)).unwrap();
        assert_eq!(
            (state(&env, &a), state(&env, &b)),
            (RevisionState::Superseded, RevisionState::Approved)
        );

        decide(&env.lib, &request(&env, &b, Decision::Revoked)).unwrap();
        assert_eq!(state(&env, &b), RevisionState::InReview);
        decide(&env.lib, &request(&env, &b, Decision::Rejected)).unwrap();
        assert_eq!(state(&env, &b), RevisionState::Rejected);
        assert_eq!(env.count("approval"), 4);
    }

    #[test]
    fn meaningless_transitions_are_refused() {
        let env = Env::new();
        let (_, id) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let e = decide(&env.lib, &request(&env, &id, Decision::Revoked)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidState);
        decide(&env.lib, &request(&env, &id, Decision::Approved)).unwrap();
        let e = decide(&env.lib, &request(&env, &id, Decision::Approved)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidState);
    }

    #[test]
    fn damaged_file_cannot_be_approved() {
        let env = Env::new();
        let (_, id) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let hash = env.lib.read(|c| revision::get(c, &id)).unwrap().hash;
        env.damage(&hash);
        let e = decide(&env.lib, &request(&env, &id, Decision::Approved)).unwrap_err();
        assert_eq!(e.code, ErrorCode::BlobCorrupt);
    }
}
