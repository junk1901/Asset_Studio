//! 승인과 반려.

use studio_core::{
    AppError, Decision, DecisionRequest, ErrorCode, Result, Revision, RevisionOrigin,
    RevisionState, Severity,
};
use studio_storage::{Library, project, revision};

use crate::pipeline;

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
    // 변환 결과는 만들 때 검사했다. 원본은 지금 이 프로젝트의 규격으로 검사한다.
    if target.origin == RevisionOrigin::Original && target.width.is_some() {
        let preset = lib
            .read(|c| project::get(c, &request.project_id))?
            .preset_revision_id;
        let findings = match preset {
            Some(id) => pipeline::check(lib, &pipeline::load_image(lib, &target.id)?, &id)?,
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
            .with_detail("예외로 승인하는 사유를 적어 주세요"));
    }
    Ok(errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use studio_core::{Recipe, SourceOrigin};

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
        let path = env.lib.blob_path(&hash).unwrap();
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&path, p).unwrap();
        std::fs::write(&path, b"broken").unwrap();
        let e = decide(&env.lib, &request(&env, &id, Decision::Approved)).unwrap_err();
        assert_eq!(e.code, ErrorCode::BlobCorrupt);
    }
}
