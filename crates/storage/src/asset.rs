use rusqlite::{Connection, OptionalExtension, params};
use studio_core::{Category, MediaKind, Result, SourceInfo, new_id, now_ms};

/// 파일 내용에서 다시 계산할 수 있는 정보.
#[derive(Debug, Clone)]
pub struct MediaMeta {
    pub kind: MediaKind,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub meta: serde_json::Value,
}

/// 판정 규칙을 바꾸면 올린다. 값이 낮은 행은 다시 계산할 대상이다.
const PROBE_VERSION: u32 = 1;

pub fn insert_media(db: &Connection, hash: &str, m: &MediaMeta) -> Result<()> {
    db.execute(
        "INSERT INTO media_meta(blob_hash, kind, width, height, meta_json, probe_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(blob_hash) DO NOTHING",
        params![
            hash,
            m.kind.as_str(),
            m.width,
            m.height,
            m.meta.to_string(),
            PROBE_VERSION
        ],
    )?;
    Ok(())
}

pub struct NewOriginal<'a> {
    pub project_id: &'a str,
    pub category: Category,
    pub file_name: &'a str,
    pub hash: &'a str,
    pub source: &'a SourceInfo,
    pub original_path: &'a str,
    pub detail: serde_json::Value,
}

/// 같은 프로젝트에 이미 있는, 원본 내용이 같은 에셋.
pub fn find_original(db: &Connection, project_id: &str, hash: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT a.id FROM asset a
             JOIN project_asset pa ON pa.asset_id = a.id AND pa.project_id = ?1
             JOIN revision r ON r.asset_id = a.id AND r.origin = 'original'
             JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
             WHERE f.blob_hash = ?2 AND a.deleted_at IS NULL
             LIMIT 1",
            [project_id, hash],
            |r| r.get(0),
        )
        .optional()?)
}

/// 에셋, 출처, 첫 리비전을 함께 만들고 에셋 ID를 돌려준다. 권리 상태는 출처로 정한다.
pub fn insert_original(db: &Connection, n: &NewOriginal<'_>) -> Result<String> {
    let (asset_id, revision_id, now) = (new_id(), new_id(), now_ms());
    let stem = n
        .file_name
        .rsplit_once('.')
        .map_or(n.file_name, |(stem, _)| stem)
        .trim();
    let name: String = if stem.is_empty() { n.file_name } else { stem }
        .chars()
        .take(100)
        .collect();
    db.execute(
        "INSERT INTO asset(id, category, display_name, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![asset_id, n.category.as_str(), name, now],
    )?;
    let s = n.source;
    db.execute(
        "INSERT INTO asset_source(asset_id, origin, original_path, url, creator, tool, tool_version,
                                  detail_json, imported_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            asset_id,
            s.origin.as_str(),
            n.original_path,
            s.url,
            s.creator,
            s.tool,
            s.tool_version,
            n.detail.to_string(),
            now
        ],
    )?;
    db.execute(
        "INSERT INTO revision(id, asset_id, seq, origin, created_at) VALUES (?1, ?2, 1, 'original', ?3)",
        params![revision_id, asset_id, now],
    )?;
    db.execute(
        "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash) VALUES (?1, 'primary', ?2, ?3)",
        params![revision_id, n.file_name, n.hash],
    )?;
    db.execute(
        "INSERT INTO project_asset(project_id, asset_id, added_at) VALUES (?1, ?2, ?3)",
        params![n.project_id, asset_id, now],
    )?;
    crate::license::refresh(db, &asset_id)?;
    Ok(asset_id)
}

pub fn rename(db: &Connection, id: &str, name: &str) -> Result<()> {
    let name = crate::project::clean_name(name)?;
    crate::project::expect_one(
        db.execute(
            "UPDATE asset SET display_name = ?2 WHERE id = ?1",
            [id, name],
        )?,
        id,
    )
}

/// 표시 이름과 분류.
pub fn label(db: &Connection, id: &str) -> Result<(String, Category)> {
    Ok(db.query_row(
        "SELECT display_name, category FROM asset WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, crate::job::text(r, 1)?)),
    )?)
}

pub fn in_project(db: &Connection, id: &str, project_id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM project_asset WHERE asset_id = ?1 AND project_id = ?2)",
        [id, project_id],
        |r| r.get(0),
    )?)
}
