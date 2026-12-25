use rusqlite::{Connection, params};
use studio_core::{Result, now_ms};

pub struct NewExport<'a> {
    pub id: &'a str,
    pub project_id: &'a str,
    pub profile: serde_json::Value,
    pub target_dir: &'a str,
    pub manifest_hash: &'a str,
}

pub struct ExportedFile<'a> {
    pub revision_id: &'a str,
    pub path: &'a str,
    pub hash: &'a str,
}

/// 끝난 내보내기를 기록한다. 이 행이 있으면 파일도 모두 제자리에 있다.
pub fn record(db: &Connection, e: &NewExport<'_>, files: &[ExportedFile<'_>]) -> Result<()> {
    db.execute(
        "INSERT INTO export_run(id, project_id, profile_json, target_dir, manifest_blob, state, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'succeeded', ?6)",
        params![e.id, e.project_id, e.profile.to_string(), e.target_dir, e.manifest_hash, now_ms()],
    )?;
    let mut insert = db.prepare(
        "INSERT INTO export_item(export_id, revision_id, out_path, blob_hash) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for f in files {
        insert.execute([e.id, f.revision_id, f.path, f.hash])?;
    }
    Ok(())
}

pub fn exists(db: &Connection, id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM export_run WHERE id = ?1)",
        [id],
        |r| r.get(0),
    )?)
}

/// 지금 시각의 RFC 3339 문자열.
pub fn timestamp(db: &Connection) -> Result<String> {
    Ok(
        db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| {
            r.get(0)
        })?,
    )
}
