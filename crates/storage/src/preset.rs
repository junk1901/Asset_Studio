use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{AppError, ErrorCode, PresetRevision, Result, StylePreset, new_id, now_ms};

use crate::project::clean_name;

const SELECT: &str = "SELECT r.id, r.preset_id, p.name, r.seq, r.spec_json, r.created_at
     FROM style_preset_revision r JOIN style_preset p ON p.id = r.preset_id";

fn from_row(r: &Row<'_>) -> rusqlite::Result<(PresetRevision, String)> {
    let revision = PresetRevision {
        id: r.get(0)?,
        preset_id: r.get(1)?,
        name: r.get(2)?,
        seq: r.get(3)?,
        spec: StylePreset::default(),
        created_at: r.get(5)?,
    };
    Ok((revision, r.get(4)?))
}

fn with_spec((mut revision, json): (PresetRevision, String)) -> Result<PresetRevision> {
    revision.spec = serde_json::from_str(&json)
        .map_err(|e| AppError::new(ErrorCode::PresetInvalid).with_detail(e))?;
    Ok(revision)
}

/// 이름이 같은 프리셋에 새 리비전을 더한다. 내용이 최신과 같으면 최신 리비전을 그대로 돌려준다.
pub fn save(db: &Connection, name: &str, spec: &StylePreset) -> Result<PresetRevision> {
    let name = clean_name(name)?;
    spec.validate()?;
    if let Some(id) = &spec.palette_revision_id
        && !is_palette(db, id)?
    {
        return Err(AppError::new(ErrorCode::PresetInvalid).with_detail(format!(
            "palette_revision_id: 팔레트 리비전이 아닙니다 ({id})"
        )));
    }
    let latest = db
        .query_row(
            &format!("{SELECT} WHERE p.name = ?1 ORDER BY r.seq DESC LIMIT 1"),
            [name],
            from_row,
        )
        .optional()?
        .map(with_spec)
        .transpose()?;
    let (preset_id, seq) = match latest {
        Some(latest) if latest.spec == *spec => return Ok(latest),
        Some(latest) => (latest.preset_id, latest.seq + 1),
        None => {
            let id = new_id();
            db.execute(
                "INSERT INTO style_preset(id, name, created_at) VALUES (?1, ?2, ?3)",
                params![id, name, now_ms()],
            )?;
            (id, 1)
        }
    };
    let id = new_id();
    db.execute(
        "INSERT INTO style_preset_revision(id, preset_id, seq, spec_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, preset_id, seq, serde_json::to_string(spec)?, now_ms()],
    )?;
    get(db, &id)
}

fn is_palette(db: &Connection, revision_id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM revision_file f JOIN media_meta m ON m.blob_hash = f.blob_hash
                       WHERE f.revision_id = ?1 AND f.role = 'primary' AND m.kind = 'palette')",
        [revision_id],
        |r| r.get(0),
    )?)
}

pub fn get(db: &Connection, revision_id: &str) -> Result<PresetRevision> {
    db.query_row(
        &format!("{SELECT} WHERE r.id = ?1"),
        [revision_id],
        from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(revision_id))
    .and_then(with_spec)
}

/// 프리셋마다 최신 리비전 하나씩.
pub fn list(db: &Connection) -> Result<Vec<PresetRevision>> {
    let mut q = db.prepare(&format!(
        "{SELECT} WHERE r.seq = (SELECT max(seq) FROM style_preset_revision WHERE preset_id = p.id)
         ORDER BY p.name"
    ))?;
    let rows = q
        .query_map([], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(with_spec).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Library, project};

    #[test]
    fn tc_m01_02_new_revision_does_not_move_projects() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let mut spec = StylePreset::default();
        let (project, v1) = lib
            .write(|tx| {
                let v1 = save(tx, "128px 기본", &spec)?;
                let p = project::create(tx, "야구", "")?;
                project::set_preset(tx, &p.id, Some(&v1.id))?;
                Ok((p.id, v1))
            })
            .unwrap();
        spec.canvas.width = 64;
        spec.canvas.height = 64;
        spec.anchor.x = 32;
        spec.anchor.y = 60;
        let v2 = lib.write(|tx| save(tx, "128px 기본", &spec)).unwrap();
        assert_eq!((v1.seq, v2.seq), (1, 2));
        assert_eq!(v1.preset_id, v2.preset_id);

        let p = lib.read(|c| project::get(c, &project)).unwrap();
        assert_eq!(p.preset_revision_id.as_deref(), Some(v1.id.as_str()));
        assert_eq!(
            lib.read(|c| get(c, &v1.id)).unwrap().spec,
            StylePreset::default()
        );
        // 목록에는 이름마다 최신 리비전만 나온다.
        assert_eq!(lib.read(list).unwrap(), [v2]);
    }

    #[test]
    fn saving_the_same_values_reuses_the_revision() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let a = lib
            .write(|tx| save(tx, "가", &StylePreset::default()))
            .unwrap();
        let b = lib
            .write(|tx| save(tx, "가", &StylePreset::default()))
            .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn stored_revision_cannot_be_changed() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        lib.write(|tx| save(tx, "가", &StylePreset::default()))
            .unwrap();
        let r = lib.write(|tx| Ok(tx.execute("UPDATE style_preset_revision SET seq = 9", [])?));
        assert!(r.unwrap_err().detail.unwrap().contains("immutable"));
    }

    #[test]
    fn palette_must_be_a_stored_palette() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let spec = StylePreset {
            palette_revision_id: Some("없음".into()),
            ..Default::default()
        };
        let e = lib.write(|tx| save(tx, "가", &spec)).unwrap_err();
        assert_eq!(e.code, ErrorCode::PresetInvalid);
        assert!(lib.read(list).unwrap().is_empty());
    }
}
