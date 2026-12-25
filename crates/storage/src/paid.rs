//! 유료 요청의 기록. 상태를 바꾸는 함수는 지금 상태가 예상과 다르면 실패한다.
//! 그래서 같은 승인으로 요청을 두 번 보낼 수 없다.

use rusqlite::{Connection, OptionalExtension, params};
use studio_core::{
    AppError, ErrorCode, GenerateRequest, Generated, PaidState, Result, new_id, now_ms,
};

use crate::job::text;

#[derive(Debug, Clone)]
pub struct Call {
    pub id: String,
    pub state: PaidState,
    pub approved_micros: u64,
    pub remote_id: Option<String>,
    pub submitted_at: Option<i64>,
}

/// 사용자가 금액을 보고 승인했다. 작업을 만드는 트랜잭션에서 함께 부른다.
pub fn approve(
    db: &Connection,
    node_run_id: &str,
    request: &GenerateRequest,
    micros: u64,
) -> Result<()> {
    db.execute(
        "INSERT INTO paid_call(id, node_run_id, service, request_json, state, approved_micros, approved_at)
         VALUES (?1, ?2, ?3, ?4, 'approved', ?5, ?6)",
        params![
            new_id(),
            node_run_id,
            request.service.as_str(),
            serde_json::to_string(request)?,
            micros as i64,
            now_ms()
        ],
    )?;
    Ok(())
}

/// 이 요청에 대한 승인. 승인한 내용과 한 글자라도 다르면 없는 것으로 본다.
pub fn find(db: &Connection, node_run_id: &str, request: &GenerateRequest) -> Result<Option<Call>> {
    Ok(db
        .query_row(
            "SELECT id, state, approved_micros, remote_id, submitted_at FROM paid_call
             WHERE node_run_id = ?1 AND request_json = ?2",
            params![node_run_id, serde_json::to_string(request)?],
            |r| {
                Ok(Call {
                    id: r.get(0)?,
                    state: text(r, 1)?,
                    approved_micros: r.get::<_, i64>(2)? as u64,
                    remote_id: r.get(3)?,
                    submitted_at: r.get(4)?,
                })
            },
        )
        .optional()?)
}

fn once(changed: usize) -> Result<()> {
    if changed == 1 {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::InvalidState).with_detail("유료 요청의 상태가 바뀌었습니다"))
    }
}

/// 보내기 직전에 부르고 저장까지 마친 뒤에 보낸다. 처음 보낸 때를 남긴다.
pub fn start(db: &Connection, id: &str, from: PaidState) -> Result<()> {
    once(db.execute(
        "UPDATE paid_call SET state = 'submitting', submitted_at = coalesce(submitted_at, ?3)
         WHERE id = ?1 AND state = ?2",
        params![id, from.as_str(), now_ms()],
    )?)
}

/// 보낸 결과. 접수되었으면 접수 번호를 함께 남긴다.
pub fn sent(db: &Connection, id: &str, to: PaidState, remote_id: Option<&str>) -> Result<()> {
    once(db.execute(
        "UPDATE paid_call SET state = ?2, remote_id = ?3 WHERE id = ?1 AND state = 'submitting'",
        params![id, to.as_str(), remote_id],
    )?)
}

/// 서비스가 만들지 못했다.
pub fn fail(db: &Connection, id: &str) -> Result<()> {
    once(db.execute(
        "UPDATE paid_call SET state = 'failed', ended_at = ?2 WHERE id = ?1 AND state = 'running'",
        params![id, now_ms()],
    )?)
}

/// 결과를 에셋으로 등록하는 트랜잭션에서 부른다.
pub fn finish(
    db: &Connection,
    id: &str,
    asset_id: &str,
    model: &str,
    micros: Option<u64>,
) -> Result<()> {
    once(db.execute(
        "UPDATE paid_call SET state = 'succeeded', asset_id = ?2, model = ?3, spent_micros = ?4, ended_at = ?5
         WHERE id = ?1 AND state = 'running'",
        params![id, asset_id, model, micros.map(|m| m as i64), now_ms()],
    )?)
}

/// 이 에셋을 만든 요청. 직접 만들거나 가져온 에셋에는 없다.
pub fn for_asset(db: &Connection, asset_id: &str) -> Result<Option<Generated>> {
    let found = db
        .query_row(
            "SELECT request_json, model, approved_micros, spent_micros FROM paid_call
             WHERE asset_id = ?1 ORDER BY id LIMIT 1",
            [asset_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            },
        )
        .optional()?;
    found
        .map(|(request, model, approved, spent)| {
            Ok(Generated {
                request: serde_json::from_str(&request)?,
                model,
                approved_micros: approved as u64,
                spent_micros: spent.map(|m| m as u64),
            })
        })
        .transpose()
}
