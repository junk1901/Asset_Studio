//! 권리 상태 판정. 법률 판단을 대신하지 않고, 기록이 부족하면 막는 쪽을 고른다.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Permission, RightsState, SourceInfo, SourceOrigin};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LicenseTerms {
    pub name: String,
    pub spdx: Option<String>,
    pub source_url: Option<String>,
    pub creator: Option<String>,
    pub commercial_use: Permission,
    pub modification: Permission,
    pub attribution_text: Option<String>,
    pub share_alike: bool,
    pub terms_captured_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct License {
    pub id: String,
    pub terms: LicenseTerms,
    /// 영수증, 화면 캡처, 약관 사본의 파일 해시.
    pub proof_hash: Option<String>,
    pub created_at: i64,
}

/// 결과물에 함께 넣어야 하는 고지.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Notice {
    pub license_id: String,
    pub name: String,
    pub text: String,
    pub source_url: Option<String>,
    /// 결과물도 같은 조건으로 배포해야 한다.
    pub share_alike: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RightsProblem {
    pub asset_id: String,
    pub asset_name: String,
    pub state: RightsState,
    /// 비어 있는 항목의 이름. 금지 조건 때문이면 비어 있다.
    pub missing: Vec<String>,
}

/// 리비전 하나를 만드는 데 쓴 모든 에셋의 권리를 합친 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Rights {
    pub state: RightsState,
    pub problems: Vec<RightsProblem>,
    pub notices: Vec<Notice>,
    pub license_ids: Vec<String>,
}

fn blank(s: Option<&str>) -> bool {
    s.is_none_or(|s| s.trim().is_empty())
}

/// 에셋 하나의 권리 상태와 부족한 항목. 라이선스가 여러 개면 모두 만족해야 한다.
pub fn evaluate(source: &SourceInfo, licenses: &[License]) -> (RightsState, Vec<String>) {
    let forbids = |l: &License| {
        l.terms.commercial_use == Permission::No || l.terms.modification == Permission::No
    };
    if licenses.iter().any(forbids) {
        return (RightsState::Restricted, vec![]);
    }
    let mut missing = vec![];
    let mut need = |absent: bool, field: &str| {
        if absent && !missing.iter().any(|m| m == field) {
            missing.push(field.to_owned());
        }
    };
    let no_creator = blank(source.creator.as_deref());
    // AI 그림은 사람 대신 만든 서비스가 적혀 있으면 누가 만들었는지 알 수 있다.
    let by_service = source.origin == SourceOrigin::AiGenerated && !blank(source.tool.as_deref());
    if licenses.is_empty() {
        match source.origin {
            SourceOrigin::SelfMade => need(no_creator, "creator"),
            // 바탕이 된 에셋의 권리를 따로 따진다.
            SourceOrigin::Derived => {}
            _ => need(true, "license"),
        }
    }
    for License { terms: t, .. } in licenses {
        need(blank(Some(&t.name)), "name");
        need(
            no_creator && !by_service && blank(t.creator.as_deref()),
            "creator",
        );
        need(
            blank(source.url.as_deref()) && blank(t.source_url.as_deref()),
            "source_url",
        );
        need(t.commercial_use == Permission::Unknown, "commercial_use");
        need(t.modification == Permission::Unknown, "modification");
        let must_credit = t.spdx.as_deref().is_some_and(|s| s.starts_with("CC-BY"));
        need(
            must_credit && blank(t.attribution_text.as_deref()),
            "attribution_text",
        );
    }
    if !missing.is_empty() {
        return (RightsState::Unknown, missing);
    }
    // 상점과 AI 서비스의 조건은 나중에 바뀔 수 있어 당시의 증빙이 필요하다.
    let changes = matches!(
        source.origin,
        SourceOrigin::Store | SourceOrigin::AiGenerated
    );
    if changes && licenses.iter().any(|l| l.proof_hash.is_none()) {
        return (RightsState::ReviewRequired, vec!["proof".into()]);
    }
    (RightsState::Cleared, vec![])
}

/// 여러 입력 가운데 가장 엄격한 상태.
pub fn strictest(states: impl IntoIterator<Item = RightsState>) -> RightsState {
    states
        .into_iter()
        .max_by_key(|s| match s {
            RightsState::Cleared => 0,
            RightsState::ReviewRequired => 1,
            RightsState::Unknown => 2,
            RightsState::Restricted => 3,
        })
        .unwrap_or(RightsState::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use RightsState::{Cleared, Restricted, ReviewRequired, Unknown};

    fn source(origin: SourceOrigin, creator: Option<&str>) -> SourceInfo {
        SourceInfo {
            origin,
            url: None,
            creator: creator.map(Into::into),
            tool: None,
            tool_version: None,
        }
    }

    fn cc_by() -> License {
        License {
            id: "l1".into(),
            terms: LicenseTerms {
                name: "CC BY 4.0".into(),
                spdx: Some("CC-BY-4.0".into()),
                source_url: Some("https://example.com/tree".into()),
                creator: Some("Kim".into()),
                commercial_use: Permission::Yes,
                modification: Permission::Yes,
                attribution_text: Some("Tree by Kim (CC BY 4.0)".into()),
                share_alike: false,
                terms_captured_at: None,
            },
            proof_hash: None,
            created_at: 0,
        }
    }

    #[test]
    fn tc_m22_01_missing_fields_never_become_cleared() {
        let ok = source(SourceOrigin::Editor, None);
        assert_eq!(evaluate(&ok, &[cc_by()]), (Cleared, vec![]));

        type Change = fn(&mut LicenseTerms);
        let cases: [(&str, Change); 7] = [
            ("name", |t| t.name = " ".into()),
            ("creator", |t| t.creator = None),
            ("creator", |t| t.creator = Some("  ".into())),
            ("source_url", |t| t.source_url = None),
            ("commercial_use", |t| t.commercial_use = Permission::Unknown),
            ("modification", |t| t.modification = Permission::Unknown),
            ("attribution_text", |t| t.attribution_text = None),
        ];
        for (field, change) in cases {
            let mut l = cc_by();
            change(&mut l.terms);
            assert_eq!(
                evaluate(&ok, &[l]),
                (Unknown, vec![field.to_owned()]),
                "{field}"
            );
        }
    }

    #[test]
    fn state_table() {
        use SourceOrigin::{AiGenerated, Derived, SelfMade, Store};
        let known = [SelfMade, Derived];
        let origins = SourceOrigin::ALL.iter().filter(|o| !known.contains(o));
        for origin in origins {
            assert_eq!(
                evaluate(&source(*origin, Some("나")), &[]).0,
                Unknown,
                "{origin:?}"
            );
        }
        assert_eq!(
            evaluate(&source(SelfMade, Some("나")), &[]),
            (Cleared, vec![])
        );
        // 앱이 만든 에셋은 바탕이 된 에셋의 상태를 함께 보고 정한다(`storage::license::refresh`).
        assert_eq!(evaluate(&source(Derived, None), &[]), (Cleared, vec![]));
        assert_eq!(
            evaluate(&source(SelfMade, None), &[]),
            (Unknown, vec!["creator".into()])
        );

        // 상점과 AI 서비스의 조건은 바뀔 수 있어 증빙이 있어야 한다.
        for origin in [Store, AiGenerated] {
            assert_eq!(
                evaluate(&source(origin, None), &[cc_by()]),
                (ReviewRequired, vec!["proof".into()])
            );
            let proven = License {
                proof_hash: Some("h".into()),
                ..cc_by()
            };
            assert_eq!(evaluate(&source(origin, None), &[proven]).0, Cleared);
        }

        // 금지 조건은 다른 정보가 비어 있어도 드러나야 한다.
        for change in [
            |t: &mut LicenseTerms| t.commercial_use = Permission::No,
            |t: &mut LicenseTerms| t.modification = Permission::No,
        ] {
            let mut l = cc_by();
            l.terms.creator = None;
            change(&mut l.terms);
            assert_eq!(
                evaluate(&source(SelfMade, Some("나")), &[cc_by(), l]).0,
                Restricted
            );
        }
    }

    #[test]
    fn ai_picture_needs_the_service_name_instead_of_a_creator() {
        let mut l = cc_by();
        l.terms.creator = None;
        l.proof_hash = Some("h".into());
        let mut s = source(SourceOrigin::AiGenerated, None);
        let missing = (Unknown, vec!["creator".to_owned()]);
        assert_eq!(evaluate(&s, std::slice::from_ref(&l)), missing);
        s.tool = Some("PixelLab".into());
        assert_eq!(evaluate(&s, std::slice::from_ref(&l)), (Cleared, vec![]));
        s.origin = SourceOrigin::Editor;
        assert_eq!(evaluate(&s, &[l]), missing, "AI가 아니면 제작자가 필요하다");
    }

    #[test]
    fn strictest_state_wins() {
        assert_eq!(strictest([Cleared, ReviewRequired]), ReviewRequired);
        assert_eq!(strictest([Unknown, ReviewRequired, Cleared]), Unknown);
        assert_eq!(strictest([Unknown, Restricted]), Restricted);
        assert_eq!(strictest([Cleared, Cleared]), Cleared);
        assert_eq!(strictest([]), Unknown, "근거가 없으면 허용하지 않는다");
    }
}
