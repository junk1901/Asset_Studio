use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{
    AppError, Decision, ErrorCode, Finding, Recipe, Result, Revision, RevisionOrigin,
    RevisionState, new_id, now_ms,
};

use crate::{job::text, project::expect_one};

const SELECT: &str =
    "SELECT r.id, r.asset_id, r.seq, r.parent_id, r.origin, r.state, r.recipe_json, r.created_at,
       f.rel_path, f.blob_hash, b.format, b.size, m.width, m.height,
       COALESCE(m.meta_json ->> '$.animated', 0), m.meta_json -> '$.audio', m.meta_json -> '$.model',
       m.meta_json -> '$.video'
     FROM revision r
     JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
     JOIN blob b ON b.hash = f.blob_hash
     LEFT JOIN media_meta m ON m.blob_hash = b.hash";

/// 형식마다 다른 정보. 읽지 않은 파일에는 없다.
fn known<T: serde::de::DeserializeOwned>(r: &Row<'_>, at: usize) -> rusqlite::Result<Option<T>> {
    let json: Option<String> = r.get(at)?;
    Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<Revision> {
    let recipe: Option<String> = r.get(6)?;
    Ok(Revision {
        id: r.get(0)?,
        asset_id: r.get(1)?,
        seq: r.get(2)?,
        parent_id: r.get(3)?,
        origin: text(r, 4)?,
        state: text(r, 5)?,
        recipe: recipe
            .map(|json| serde_json::from_str::<Recipe>(&json))
            .transpose()
            .map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    6,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
        created_at: r.get(7)?,
        file_name: r.get(8)?,
        hash: r.get(9)?,
        format: r.get(10)?,
        size: r.get::<_, i64>(11)? as u64,
        width: r.get(12)?,
        height: r.get(13)?,
        animated: r.get(14)?,
        audio: known(r, 15)?,
        model: known(r, 16)?,
        video: known(r, 17)?,
    })
}

pub fn get(db: &Connection, id: &str) -> Result<Revision> {
    db.query_row(&format!("{SELECT} WHERE r.id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))
}

/// 결과 하나를 화면에서 빼거나 되살린다. 파일은 그대로 남는다. 에셋의 첫 리비전과, 다른 결과가 바탕으로
/// 쓰는 결과는 지울 수 없다.
pub fn set_deleted(db: &Connection, id: &str, deleted: bool) -> Result<()> {
    let needed: bool = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM revision WHERE id = ?1 AND seq = 1)
             OR EXISTS (SELECT 1 FROM revision WHERE parent_id = ?1 AND deleted_at IS NULL)",
        [id],
        |r| r.get(0),
    )?;
    if deleted && needed {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("원본이거나 다른 결과를 만드는 데 쓴 결과라 지울 수 없습니다"));
    }
    expect_one(
        db.execute(
            "UPDATE revision SET deleted_at = ?2 WHERE id = ?1",
            params![id, deleted.then(now_ms)],
        )?,
        id,
    )
}

/// 에셋의 리비전. 최신이 먼저고, 지운 것은 빠진다.
pub fn list(db: &Connection, asset_id: &str) -> Result<Vec<Revision>> {
    let mut q = db.prepare(&format!(
        "{SELECT} WHERE r.asset_id = ?1 AND r.deleted_at IS NULL ORDER BY r.seq DESC"
    ))?;
    Ok(q.query_map([asset_id], from_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub struct NewDerived<'a> {
    pub asset_id: &'a str,
    /// 같은 에셋의 앞 리비전. 새 에셋이면 없다.
    pub parent_id: Option<&'a str>,
    /// 만드는 데 쓴 그림. 순서대로다.
    pub inputs: &'a [&'a str],
    pub recipe: &'a Recipe,
    pub node_run_id: &'a str,
    pub file_name: &'a str,
    pub hash: &'a str,
    /// 시트라면 프레임 정보(`SheetMeta`)를 담은 파일.
    pub sheet: Option<&'a str>,
    /// 배경을 지웠다면 그때 쓴 마스크.
    pub mask: Option<&'a str>,
}

/// 프레임 정보를 담는 이름. 함께 가져온 파일과 겹치지 않아야 한다.
pub(crate) const SHEET_FILE: &str = ".asset-studio-sheet.json";

const MASK_FILE: &str = ".asset-studio-mask.png";

/// 변환 결과를 에셋의 새 리비전으로 추가한다. 입력 그림과 팔레트를 계보로 남긴다.
pub fn insert_derived(db: &Connection, n: &NewDerived<'_>) -> Result<String> {
    let id = new_id();
    db.execute(
        "INSERT INTO revision(id, asset_id, seq, parent_id, origin, state, recipe_json, node_run_id, created_at)
         SELECT ?1, ?2, 1 + coalesce(max(seq), 0), ?3, ?4, ?5, ?6, ?7, ?8 FROM revision WHERE asset_id = ?2",
        params![
            id,
            n.asset_id,
            n.parent_id,
            RevisionOrigin::Derived.as_str(),
            RevisionState::InReview.as_str(),
            serde_json::to_string(n.recipe)?,
            n.node_run_id,
            now_ms()
        ],
    )?;
    db.execute(
        "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash) VALUES (?1, 'primary', ?2, ?3)",
        params![id, n.file_name, n.hash],
    )?;
    let extra = [
        ("sheet_json", SHEET_FILE, n.sheet),
        ("mask", MASK_FILE, n.mask),
    ];
    for (role, name, hash) in extra {
        if let Some(hash) = hash {
            db.execute(
                "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash) VALUES (?1, ?2, ?3, ?4)",
                params![id, role, name, hash],
            )?;
        }
    }
    let mut input = db.prepare(
        "INSERT OR IGNORE INTO revision_input(revision_id, port, input_revision_id) VALUES (?1, ?2, ?3)",
    )?;
    for (i, from) in n.inputs.iter().enumerate() {
        input.execute([id.as_str(), &format!("image_{i:04}"), from])?;
    }
    for palette in n.recipe.palettes() {
        input.execute([id.as_str(), "palette", palette])?;
    }
    Ok(id)
}

/// 시트의 프레임 정보를 담은 파일의 해시.
pub fn sheet(db: &Connection, revision_id: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT blob_hash FROM revision_file WHERE revision_id = ?1 AND role = 'sheet_json'",
            [revision_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// 배경을 지울 때 쓴 마스크의 해시.
pub fn mask(db: &Connection, revision_id: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT blob_hash FROM revision_file WHERE revision_id = ?1 AND role = 'mask'",
            [revision_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// 이 리비전과, 만드는 데 직접·간접으로 쓴 모든 리비전.
pub fn lineage(db: &Connection, id: &str) -> Result<Vec<String>> {
    let mut q = db.prepare(
        "WITH RECURSIVE line(id) AS (
           SELECT id FROM revision WHERE id = ?1
           UNION
           SELECT i.input_revision_id FROM revision_input i JOIN line ON line.id = i.revision_id
           UNION
           SELECT r.parent_id FROM revision r JOIN line ON line.id = r.id WHERE r.parent_id IS NOT NULL
         ) SELECT id FROM line",
    )?;
    Ok(q.query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// 검사 결과를 바꿔 쓴다. 다시 검사하면 이전 결과는 의미가 없다.
pub fn set_findings(db: &Connection, revision_id: &str, findings: &[Finding]) -> Result<()> {
    db.execute(
        "DELETE FROM validation_result WHERE revision_id = ?1",
        [revision_id],
    )?;
    for f in findings {
        db.execute(
            "INSERT INTO validation_result(id, revision_id, rule_id, rule_version, severity, evidence_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                new_id(),
                revision_id,
                f.rule_id,
                f.rule_version,
                f.severity.as_str(),
                serde_json::json!({ "message": f.message, "data": f.evidence }).to_string(),
                now_ms()
            ],
        )?;
    }
    Ok(())
}

pub fn findings(db: &Connection, revision_id: &str) -> Result<Vec<Finding>> {
    let mut q = db.prepare(
        "SELECT rule_id, rule_version, severity, evidence_json ->> 'message', evidence_json -> 'data'
         FROM validation_result WHERE revision_id = ?1 ORDER BY id",
    )?;
    let rows = q.query_map([revision_id], |r| {
        let evidence: String = r.get(4)?;
        Ok(Finding {
            rule_id: r.get(0)?,
            rule_version: r.get(1)?,
            severity: text(r, 2)?,
            message: r.get(3)?,
            evidence: serde_json::from_str(&evidence).unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// 원본과 함께 보관한 파일의 상대 경로와 해시.
pub fn sidecars(db: &Connection, revision_id: &str) -> Result<Vec<(String, String)>> {
    let mut q = db.prepare(
        "SELECT rel_path, blob_hash FROM revision_file WHERE revision_id = ?1 AND role = 'sidecar'",
    )?;
    let rows = q.query_map([revision_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// 결정을 기록하고 상태를 바꾼다. 승인하면 같은 에셋의 이전 승인본은 `superseded`가 된다.
pub fn record_decision(
    db: &Connection,
    revision: &Revision,
    decision: Decision,
    state: RevisionState,
    note: &str,
    waived: &[String],
) -> Result<()> {
    db.execute(
        "INSERT INTO approval(id, revision_id, decision, note, waived_rules_json, decided_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            new_id(),
            revision.id,
            decision.as_str(),
            note,
            serde_json::to_string(waived)?,
            now_ms()
        ],
    )?;
    if state == RevisionState::Approved {
        db.execute(
            "UPDATE revision SET state = 'superseded' WHERE asset_id = ?1 AND state = 'approved'",
            [&revision.asset_id],
        )?;
    }
    expect_one(
        db.execute(
            "UPDATE revision SET state = ?2 WHERE id = ?1",
            [&revision.id, state.as_str()],
        )?,
        &revision.id,
    )
}

/// 프로젝트에서 승인된 리비전 가운데 내보낼 수 있는 그림과 OGG. 에셋을 등록한 순서다.
pub fn approved(db: &Connection, project_id: &str) -> Result<Vec<String>> {
    let mut q = db.prepare(
        "SELECT r.id FROM revision r
         JOIN project_asset p ON p.asset_id = r.asset_id AND p.project_id = ?1
         JOIN asset a ON a.id = r.asset_id AND a.deleted_at IS NULL
         JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
         JOIN blob b ON b.hash = f.blob_hash
         JOIN media_meta m ON m.blob_hash = b.hash
         WHERE r.state = 'approved' AND r.deleted_at IS NULL
           AND (m.kind IN ('image', 'sheet') AND m.width IS NOT NULL
                OR b.format = 'ogg' AND m.meta_json -> '$.audio' IS NOT NULL)
         ORDER BY a.id",
    )?;
    Ok(q.query_map([project_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// 마지막 승인 때 예외로 처리한 규칙.
pub fn waived_rules(db: &Connection, revision_id: &str) -> Result<Vec<String>> {
    let json: Option<String> = db
        .query_row(
            "SELECT waived_rules_json FROM approval WHERE revision_id = ?1 AND decision = 'approved'
             ORDER BY id DESC LIMIT 1",
            [revision_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json
        .map(|j| serde_json::from_str(&j))
        .transpose()?
        .unwrap_or_default())
}
