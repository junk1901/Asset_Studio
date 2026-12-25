use rusqlite::{Connection, Row, params};
use studio_core::{AppError, ErrorCode, Project, Result, new_id, now_ms};

fn from_row(r: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get("id")?,
        name: r.get("name")?,
        description: r.get("description")?,
        preset_revision_id: r.get("preset_revision_id")?,
        export_profile_id: r.get("export_profile_id")?,
        created_at: r.get("created_at")?,
        archived_at: r.get("archived_at")?,
    })
}

/// 앞뒤 공백을 지운 이름. 비었거나 100자를 넘으면 거부한다.
pub(crate) fn clean_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail("이름은 1~100자여야 합니다"));
    }
    Ok(name)
}

/// 한 행이 바뀌지 않았다면 그 ID가 없다는 뜻이다.
pub(crate) fn expect_one(changed: usize, id: &str) -> Result<()> {
    if changed == 1 {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::NotFound).with_detail(id))
    }
}

pub fn create(db: &Connection, name: &str, description: &str) -> Result<Project> {
    let id = new_id();
    db.execute(
        "INSERT INTO project(id, name, description, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, clean_name(name)?, description.trim(), now_ms()],
    )?;
    get(db, &id)
}

pub fn get(db: &Connection, id: &str) -> Result<Project> {
    use rusqlite::OptionalExtension;
    db.query_row("SELECT * FROM project WHERE id = ?1", [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))
}

pub fn list(db: &Connection) -> Result<Vec<Project>> {
    let mut q = db.prepare("SELECT * FROM project ORDER BY archived_at IS NOT NULL, id DESC")?;
    Ok(q.query_map([], from_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn rename(db: &Connection, id: &str, name: &str) -> Result<()> {
    expect_one(
        db.execute(
            "UPDATE project SET name = ?2 WHERE id = ?1",
            [id, clean_name(name)?],
        )?,
        id,
    )
}

pub fn set_archived(db: &Connection, id: &str, archived: bool) -> Result<()> {
    let at = archived.then(now_ms);
    expect_one(
        db.execute(
            "UPDATE project SET archived_at = ?2 WHERE id = ?1",
            params![id, at],
        )?,
        id,
    )
}

/// 프로젝트가 쓸 프리셋 리비전을 고정한다. 프리셋에 새 리비전이 생겨도 따라가지 않는다.
pub fn set_preset(db: &Connection, id: &str, preset_revision_id: Option<&str>) -> Result<()> {
    if let Some(revision) = preset_revision_id {
        crate::preset::get(db, revision)?;
    }
    expect_one(
        db.execute(
            "UPDATE project SET preset_revision_id = ?2 WHERE id = ?1",
            params![id, preset_revision_id],
        )?,
        id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;

    #[test]
    fn tc_m01_01_projects_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = {
            let lib = Library::create(dir.path()).unwrap();
            lib.write(|tx| {
                let a = create(tx, "  Star Player ", "야구")?;
                let b = create(tx, "한복 이야기", "")?;
                rename(tx, &a.id, "Star Player 2")?;
                set_archived(tx, &b.id, true)?;
                Ok((a.id, b.id))
            })
            .unwrap()
        };
        let lib = Library::open(dir.path()).unwrap();
        let list = lib.read(list).unwrap();
        assert_eq!(list.len(), 2);
        let get = |id: &str| list.iter().find(|p| p.id == id).unwrap();
        assert_eq!(get(&a).name, "Star Player 2");
        assert!(get(&a).archived_at.is_none());
        assert_eq!(get(&b).name, "한복 이야기");
        assert!(get(&b).archived_at.is_some());
    }

    #[test]
    fn rejects_blank_name_and_unknown_id() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let e = lib.write(|tx| create(tx, "   ", "")).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        let e = lib.write(|tx| rename(tx, "없는 ID", "이름")).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }
}
