//! 작업 상태. 메모리의 대기열은 사본이고 여기 기록이 기준이다.

use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{
    AppError, ErrorCode, Job, JobKind, JobOutput, JobState, NodeState, Result, new_id, now_ms,
};

use crate::project::expect_one;

const SELECT: &str = "SELECT j.id, j.kind, j.state, j.project_id, j.created_at, j.finished_at,
       (SELECT count(*) FROM node_run n WHERE n.job_id = j.id),
       (SELECT count(*) FROM node_run n WHERE n.job_id = j.id AND n.state = 'succeeded'),
       (SELECT count(*) FROM node_run n WHERE n.job_id = j.id AND n.state = 'failed')
     FROM job j";

/// DB의 문자열을 열거형으로 읽는다. CHECK 제약이 있어 실패하면 DB가 손상된 것이다.
pub(crate) fn text<T: std::str::FromStr<Err = AppError>>(
    r: &Row<'_>,
    i: usize,
) -> rusqlite::Result<T> {
    let s: String = r.get(i)?;
    s.parse().map_err(|e: AppError| {
        rusqlite::Error::FromSqlConversionFailure(
            i,
            rusqlite::types::Type::Text,
            e.to_string().into(),
        )
    })
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        kind: text(r, 1)?,
        state: text(r, 2)?,
        project_id: r.get(3)?,
        created_at: r.get(4)?,
        finished_at: r.get(5)?,
        total: r.get(6)?,
        succeeded: r.get(7)?,
        failed: r.get(8)?,
    })
}

/// 항목 수만큼 노드를 가진 작업을 대기 상태로 만든다. 노드의 이름은 0부터 센 번호다.
pub fn create(
    db: &Connection,
    kind: JobKind,
    project_id: Option<&str>,
    graph_json: &str,
    items: usize,
) -> Result<String> {
    let keys: Vec<_> = (0..items).map(|i| i.to_string()).collect();
    let nodes = keys.iter().map(|key| (key.as_str(), kind.as_str(), 1));
    insert(db, kind, project_id, graph_json, nodes)
}

/// 그래프 작업을 대기 상태로 만든다. 노드마다 이름, 종류, 버전을 넘긴다.
pub fn create_graph<'a>(
    db: &Connection,
    project_id: &str,
    graph_json: &str,
    nodes: impl Iterator<Item = (&'a str, &'a str, u32)>,
) -> Result<String> {
    insert(db, JobKind::Pipeline, Some(project_id), graph_json, nodes)
}

fn insert<'a>(
    db: &Connection,
    kind: JobKind,
    project_id: Option<&str>,
    graph_json: &str,
    nodes: impl Iterator<Item = (&'a str, &'a str, u32)>,
) -> Result<String> {
    let id = new_id();
    db.execute(
        "INSERT INTO job(id, project_id, kind, graph_json, state, created_at)
         VALUES (?1, ?2, ?3, ?4, 'queued', ?5)",
        params![id, project_id, kind.as_str(), graph_json, now_ms()],
    )?;
    let mut insert = db.prepare(
        "INSERT INTO node_run(id, job_id, node_key, node_type, node_version, state)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending')",
    )?;
    for (key, kind, version) in nodes {
        insert.execute(params![new_id(), id, key, kind, version])?;
    }
    Ok(id)
}

pub fn get(db: &Connection, id: &str) -> Result<Job> {
    db.query_row(&format!("{SELECT} WHERE j.id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))
}

pub fn list(db: &Connection, limit: u32) -> Result<Vec<Job>> {
    let mut q = db.prepare(&format!("{SELECT} ORDER BY j.id DESC LIMIT ?1"))?;
    Ok(q.query_map([limit], from_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn graph(db: &Connection, id: &str) -> Result<String> {
    Ok(
        db.query_row("SELECT graph_json FROM job WHERE id = ?1", [id], |r| {
            r.get(0)
        })?,
    )
}

pub struct Node {
    pub id: String,
    pub key: String,
    pub index: usize,
    pub state: NodeState,
    pub attempts: u32,
    pub error: Option<AppError>,
    pub output: Option<JobOutput>,
    /// 다른 실행의 결과를 다시 썼다면 그 노드 실행.
    pub reused_from: Option<String>,
}

pub fn nodes(db: &Connection, job_id: &str) -> Result<Vec<Node>> {
    let mut q = db.prepare(
        "SELECT n.id, CAST(n.node_key AS INTEGER), n.state,
                (SELECT count(*) FROM job_attempt a WHERE a.node_run_id = n.id),
                (SELECT error_json FROM job_attempt a WHERE a.node_run_id = n.id ORDER BY seq DESC LIMIT 1),
                n.output_json, n.node_key, n.reused_from
         FROM node_run n WHERE n.job_id = ?1 ORDER BY 2, n.id",
    )?;
    let rows = q.query_map([job_id], |r| {
        let (error, output): (Option<String>, Option<String>) = (r.get(4)?, r.get(5)?);
        Ok(Node {
            id: r.get(0)?,
            key: r.get(6)?,
            index: r.get::<_, u32>(1)? as usize,
            state: text(r, 2)?,
            attempts: r.get(3)?,
            error: error.and_then(|e| serde_json::from_str(&e).ok()),
            output: output.and_then(|o| serde_json::from_str(&o).ok()),
            reused_from: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn move_state(db: &Connection, id: &str, from: JobState, to: JobState) -> Result<bool> {
    let changed = db.execute(
        "UPDATE job SET state = ?3 WHERE id = ?1 AND state = ?2",
        [id, from.as_str(), to.as_str()],
    )?;
    Ok(changed == 1)
}

/// 대기 중인 작업을 실행 상태로 바꾼다. 그사이 취소되었으면 `false`다.
pub fn claim(db: &Connection, id: &str) -> Result<bool> {
    move_state(db, id, JobState::Queued, JobState::Running)
}

/// 아직 시작하지 않은 작업을 취소한다. 이미 시작했으면 `false`다.
pub fn cancel_queued(db: &Connection, id: &str) -> Result<bool> {
    let cancelled = move_state(db, id, JobState::Queued, JobState::Cancelled)?;
    if cancelled {
        finish(db, id, JobState::Cancelled)?;
    }
    Ok(cancelled)
}

/// 끝났거나 멈춘 작업의 성공하지 못한 항목을 다시 대기 상태로 돌린다.
pub fn requeue(db: &Connection, id: &str) -> Result<()> {
    let job = get(db, id)?;
    if !matches!(
        job.state,
        JobState::Failed | JobState::Cancelled | JobState::Interrupted | JobState::AwaitingReview
    ) {
        return Err(AppError::new(ErrorCode::InvalidState).with_detail(job.state.as_str()));
    }
    db.execute(
        "UPDATE node_run SET state = 'pending' WHERE job_id = ?1 AND state <> 'succeeded'",
        [id],
    )?;
    db.execute(
        "UPDATE job SET state = 'queued', finished_at = NULL WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// 실행을 마친다. 사용자가 골라야 할 것이 남은 `awaiting_review`는 아직 끝난 것이 아니다.
pub fn finish(db: &Connection, id: &str, state: JobState) -> Result<()> {
    if state == JobState::Cancelled {
        db.execute(
            "UPDATE node_run SET state = 'cancelled' WHERE job_id = ?1 AND state = 'pending'",
            [id],
        )?;
    }
    expect_one(
        db.execute(
            "UPDATE job SET state = ?2, finished_at = ?3 WHERE id = ?1",
            params![
                id,
                state.as_str(),
                (state != JobState::AwaitingReview).then(now_ms)
            ],
        )?,
        id,
    )
}

/// 노드 한 번의 실행.
#[derive(Debug, Clone)]
pub struct Attempt {
    pub node_id: String,
    pub id: String,
}

pub fn begin(db: &Connection, node_id: &str) -> Result<Attempt> {
    let id = new_id();
    db.execute(
        "UPDATE node_run SET state = 'running' WHERE id = ?1",
        [node_id],
    )?;
    db.execute(
        "INSERT INTO job_attempt(id, node_run_id, seq, started_at)
         SELECT ?1, ?2, 1 + count(*), ?3 FROM job_attempt WHERE node_run_id = ?2",
        params![id, node_id, now_ms()],
    )?;
    Ok(Attempt {
        node_id: node_id.to_owned(),
        id,
    })
}

/// 성공을 기록한다. 결과를 등록하는 트랜잭션 안에서 불러야 결과와 상태가 어긋나지 않는다.
pub fn succeed(db: &Connection, a: &Attempt, output: &JobOutput) -> Result<()> {
    db.execute(
        "UPDATE node_run SET output_json = ?2 WHERE id = ?1",
        [&a.node_id, &serde_json::to_string(output)?],
    )?;
    end(db, a, NodeState::Succeeded, "succeeded", None)
}

pub fn fail(db: &Connection, a: &Attempt, error: &AppError) -> Result<()> {
    if error.code == ErrorCode::Cancelled {
        end(db, a, NodeState::Cancelled, "cancelled", Some(error))
    } else {
        end(db, a, NodeState::Failed, "failed", Some(error))
    }
}

fn end(
    db: &Connection,
    a: &Attempt,
    state: NodeState,
    outcome: &str,
    error: Option<&AppError>,
) -> Result<()> {
    let json = error.map(serde_json::to_string).transpose()?;
    db.execute(
        "UPDATE node_run SET state = ?2 WHERE id = ?1",
        [&a.node_id, state.as_str()],
    )?;
    db.execute(
        "UPDATE job_attempt SET ended_at = ?2, outcome = ?3, error_code = ?4, error_json = ?5 WHERE id = ?1",
        params![a.id, now_ms(), outcome, error.map(|e| e.code.as_str()), json],
    )?;
    Ok(())
}

/// 전에 만든 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cached {
    pub node_id: String,
    pub output: JobOutput,
}

/// 같은 캐시 키로 가장 최근에 직접 만든 결과. 다시 쓴 기록은 찾지 않는다.
pub fn cached(db: &Connection, key: &str) -> Result<Option<Cached>> {
    let found: Option<(String, String)> = db
        .query_row(
            "SELECT n.id, n.output_json FROM node_run n
             WHERE n.cache_key = ?1 AND n.state = 'succeeded' AND n.reused_from IS NULL
             ORDER BY (SELECT max(ended_at) FROM job_attempt a WHERE a.node_run_id = n.id) DESC, n.id DESC
             LIMIT 1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    found
        .map(|(node_id, output)| {
            Ok(Cached {
                node_id,
                output: serde_json::from_str(&output)?,
            })
        })
        .transpose()
}

pub fn set_cache_key(db: &Connection, node_id: &str, key: &str) -> Result<()> {
    db.execute(
        "UPDATE node_run SET cache_key = ?2 WHERE id = ?1",
        [node_id, key],
    )?;
    Ok(())
}

/// 실행하지 않고 전에 만든 결과로 끝낸다. 시도 기록은 남기지 않는다.
pub fn reuse(db: &Connection, node_id: &str, from: &Cached) -> Result<()> {
    db.execute(
        "UPDATE node_run SET state = 'succeeded', reused_from = ?2, output_json = ?3 WHERE id = ?1",
        [
            node_id,
            &from.node_id,
            &serde_json::to_string(&from.output)?,
        ],
    )?;
    Ok(())
}

/// 앞 노드가 실패해 실행하지 않는다.
pub fn skip(db: &Connection, node_id: &str) -> Result<()> {
    db.execute(
        "UPDATE node_run SET state = 'skipped' WHERE id = ?1",
        [node_id],
    )?;
    Ok(())
}

/// 지난 실행이 끝내지 못한 작업을 `interrupted`로 바꾼다. 앱을 시작할 때 한 번 부른다.
pub fn recover(db: &Connection) -> Result<usize> {
    let error = AppError::new(ErrorCode::Interrupted);
    db.execute(
        "UPDATE job_attempt SET ended_at = ?1, outcome = 'interrupted', error_code = ?2, error_json = ?3
         WHERE outcome IS NULL",
        params![now_ms(), error.code.as_str(), serde_json::to_string(&error)?],
    )?;
    db.execute(
        "UPDATE node_run SET state = 'pending' WHERE state = 'running'",
        [],
    )?;
    // 보내는 중에 꺼졌으면 접수되었는지 알 수 없다.
    db.execute(
        "UPDATE paid_call SET state = 'unknown' WHERE state = 'submitting'",
        [],
    )?;
    Ok(db.execute(
        "UPDATE job SET state = 'interrupted', finished_at = ?1 WHERE state IN ('queued', 'running')",
        [now_ms()],
    )?)
}
