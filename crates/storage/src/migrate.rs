use std::path::Path;

use rusqlite::Connection;
use studio_core::{AppError, ErrorCode, Result, now_ms};

/// 순서대로 적용한다. 각 파일은 끝에서 `PRAGMA user_version`을 자기 번호로 올린다.
/// 배포한 파일은 고치지 않고 새 파일을 추가한다.
pub(crate) const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_node_cache.sql"),
    include_str!("../migrations/0003_paid_call.sql"),
    include_str!("../migrations/0004_revision_deleted.sql"),
    include_str!("../migrations/0005_reference_set.sql"),
];

pub(crate) fn version(db: &Connection) -> Result<usize> {
    Ok(db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? as usize)
}

/// 기존 라이브러리는 `backups/`에 사본을 만든 뒤 올린다. 실패하면 원래 상태로 돌아간다.
pub(crate) fn migrate(db: &mut Connection, root: &Path, migrations: &[&str]) -> Result<()> {
    let from = version(db)?;
    if from > migrations.len() {
        return Err(AppError::new(ErrorCode::LibraryTooNew)
            .with_detail(format!("library v{from}, app v{}", migrations.len())));
    }
    if from == migrations.len() {
        return Ok(());
    }
    let failed = |e: rusqlite::Error| AppError::new(ErrorCode::MigrationFailed).with_detail(e);
    if from > 0 {
        let backup = root
            .join("backups")
            .join(format!("catalog-v{from}-{}.db", now_ms()));
        db.execute("VACUUM INTO ?1", [backup.to_string_lossy()])
            .map_err(failed)?;
    }
    let tx = db.transaction().map_err(failed)?;
    for sql in &migrations[from..] {
        tx.execute_batch(sql).map_err(failed)?;
    }
    tx.commit().map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    const V2_OK: &str = "ALTER TABLE project ADD COLUMN color TEXT; PRAGMA user_version = 2;";
    const V2_BROKEN: &str = "ALTER TABLE project ADD COLUMN color TEXT; SELECT no_such();";

    fn v1_library() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("backups")).unwrap();
        let mut db = Connection::open(dir.path().join("catalog.db")).unwrap();
        migrate(&mut db, dir.path(), &MIGRATIONS[..1]).unwrap();
        db.execute(
            "INSERT INTO project(id, name, created_at) VALUES ('p', '야구', 1)",
            [],
        )
        .unwrap();
        (dir, db)
    }

    fn backups(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir.join("backups"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect()
    }

    #[test]
    fn tc_m24_01_upgrades_old_library_after_backup() {
        let (dir, mut db) = v1_library();
        assert!(
            backups(dir.path()).is_empty(),
            "새 라이브러리는 백업할 내용이 없다"
        );
        // 앱은 `\\?\` 형식의 경로를 넘긴다.
        let root = std::fs::canonicalize(dir.path()).unwrap();
        migrate(&mut db, &root, &[MIGRATIONS[0], V2_OK]).unwrap();
        assert_eq!(version(&db).unwrap(), 2);
        let name: String = db
            .query_row("SELECT name FROM project", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "야구");

        let saved = backups(dir.path());
        assert_eq!(saved.len(), 1);
        let old = Connection::open(&saved[0]).unwrap();
        assert_eq!(version(&old).unwrap(), 1);
    }

    #[test]
    fn tc_m24_01_failed_upgrade_keeps_old_data() {
        let (dir, mut db) = v1_library();
        let e = migrate(&mut db, dir.path(), &[MIGRATIONS[0], V2_BROKEN]).unwrap_err();
        assert_eq!(e.code, ErrorCode::MigrationFailed);
        assert_eq!(version(&db).unwrap(), 1);
        assert!(
            db.prepare("SELECT color FROM project").is_err(),
            "반쯤 바뀐 상태로 남으면 안 된다"
        );
        assert_eq!(backups(dir.path()).len(), 1);
    }

    #[test]
    fn tc_m24_02_newer_library_is_rejected_without_change() {
        let (dir, mut db) = v1_library();
        db.execute_batch("PRAGMA user_version = 99").unwrap();
        let e = migrate(&mut db, dir.path(), MIGRATIONS).unwrap_err();
        assert_eq!(e.code, ErrorCode::LibraryTooNew);
        assert_eq!(version(&db).unwrap(), 99);
        assert!(backups(dir.path()).is_empty());
    }

    /// 마이그레이션이 버전 번호를 올리는 것을 빠뜨리면 같은 SQL이 두 번 실행된다.
    #[test]
    fn migrations_set_their_own_version() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, dir.path(), MIGRATIONS).unwrap();
        assert_eq!(version(&db).unwrap(), MIGRATIONS.len());
    }

    #[test]
    fn libraries_from_the_first_release_can_be_opened() {
        let (dir, mut db) = v1_library();
        migrate(&mut db, dir.path(), MIGRATIONS).unwrap();
        assert_eq!(version(&db).unwrap(), MIGRATIONS.len());
        let name: String = db
            .query_row("SELECT name FROM project", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "야구");
        assert_eq!(backups(dir.path()).len(), 1);
    }

    #[test]
    fn schema_matches_design_document() {
        let doc = include_str!("../../../docs/data-model.md").replace("\r\n", "\n");
        for sql in MIGRATIONS {
            assert!(doc.contains(sql.replace("\r\n", "\n").trim()));
        }
    }
}
