//! 같은 대상을 여러 방향에서 본 그림의 묶음.

use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{
    AppError, ErrorCode, ReferencePlace, ReferenceSet, ReferenceView, Result, new_id, now_ms,
};

use crate::project::{clean_name, expect_one};

fn from_row(r: &Row<'_>) -> rusqlite::Result<ReferenceSet> {
    Ok(ReferenceSet {
        id: r.get("id")?,
        project_id: r.get("project_id")?,
        name: r.get("name")?,
        created_at: r.get("created_at")?,
        views: vec![],
    })
}

/// 놓인 그림을 채운다. 지운 에셋이나 결과는 빠졌다가 되살리면 돌아온다.
fn fill(db: &Connection, mut set: ReferenceSet) -> Result<ReferenceSet> {
    let mut q = db.prepare(
        "SELECT v.azimuth_deg, r.id, a.id, a.display_name, b.format, b.size, m.width, m.height,
           COALESCE(r.recipe_json ->> '$.nodes[0].type' = 'reference_align', 0)
         FROM reference_view v
         JOIN revision r ON r.id = v.revision_id AND r.deleted_at IS NULL
         JOIN asset a ON a.id = r.asset_id AND a.deleted_at IS NULL
         JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
         JOIN blob b ON b.hash = f.blob_hash
         JOIN media_meta m ON m.blob_hash = b.hash
         WHERE v.set_id = ?1 ORDER BY v.azimuth_deg",
    )?;
    set.views = q
        .query_map([&set.id], |r| {
            Ok(ReferenceView {
                azimuth_deg: r.get(0)?,
                revision_id: r.get(1)?,
                asset_id: r.get(2)?,
                name: r.get(3)?,
                format: r.get(4)?,
                size: r.get::<_, i64>(5)? as u64,
                width: r.get(6)?,
                height: r.get(7)?,
                aligned: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(set)
}

pub fn get(db: &Connection, id: &str) -> Result<ReferenceSet> {
    let set = db
        .query_row("SELECT * FROM reference_set WHERE id = ?1", [id], from_row)
        .optional()?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))?;
    fill(db, set)
}

/// 프로젝트의 묶음. 최신이 먼저고, 지운 것은 빠진다.
pub fn list(db: &Connection, project_id: &str) -> Result<Vec<ReferenceSet>> {
    let mut q = db.prepare(
        "SELECT * FROM reference_set WHERE project_id = ?1 AND deleted_at IS NULL ORDER BY id DESC",
    )?;
    let sets: Vec<_> = q
        .query_map([project_id], from_row)?
        .collect::<rusqlite::Result<_>>()?;
    sets.into_iter().map(|set| fill(db, set)).collect()
}

/// 묶음을 새로 만들거나(`id`가 없을 때) 이름과 놓은 그림을 모두 바꾼다.
pub fn save(
    db: &Connection,
    id: Option<&str>,
    project_id: &str,
    name: &str,
    places: &[ReferencePlace],
) -> Result<ReferenceSet> {
    let name = clean_name(name)?;
    let bad = |detail: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(detail));
    let id = match id {
        Some(id) => {
            expect_one(
                db.execute(
                    "UPDATE reference_set SET name = ?3 WHERE id = ?1 AND project_id = ?2",
                    [id, project_id, name],
                )?,
                id,
            )?;
            db.execute("DELETE FROM reference_view WHERE set_id = ?1", [id])?;
            id.to_owned()
        }
        None => {
            let id = new_id();
            db.execute(
                "INSERT INTO reference_set(id, project_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, project_id, name, now_ms()],
            )?;
            id
        }
    };
    for (i, place) in places.iter().enumerate() {
        if !(0.0..360.0).contains(&place.azimuth_deg) {
            return bad("방향은 0도부터 360도 사이여야 합니다");
        }
        if places[..i]
            .iter()
            .any(|p| p.azimuth_deg == place.azimuth_deg)
        {
            return bad("한 방향에는 그림을 하나만 놓을 수 있습니다");
        }
        let picture: bool = db.query_row(
            "SELECT EXISTS (SELECT 1 FROM revision r
               JOIN project_asset p ON p.asset_id = r.asset_id AND p.project_id = ?2
               JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
               JOIN media_meta m ON m.blob_hash = f.blob_hash
               WHERE r.id = ?1 AND m.width IS NOT NULL)",
            [&place.revision_id, project_id],
            |r| r.get(0),
        )?;
        if !picture {
            return bad("이 프로젝트에 있는 그림만 묶을 수 있습니다");
        }
        db.execute(
            "INSERT INTO reference_view(set_id, azimuth_deg, revision_id) VALUES (?1, ?2, ?3)",
            params![id, place.azimuth_deg, place.revision_id],
        )?;
    }
    get(db, &id)
}

/// 그 방향의 그림을 같은 에셋의 다른 리비전으로 바꾼다. 그사이 사용자가 그림을 빼거나 바꿨으면 그대로 둔다.
pub fn replace(db: &Connection, id: &str, azimuth_deg: f64, revision_id: &str) -> Result<()> {
    db.execute(
        "UPDATE reference_view SET revision_id = ?3
         WHERE set_id = ?1 AND azimuth_deg = ?2
           AND (SELECT asset_id FROM revision WHERE id = revision_id)
             = (SELECT asset_id FROM revision WHERE id = ?3)",
        params![id, azimuth_deg, revision_id],
    )?;
    Ok(())
}

/// 묶음을 빼거나 되살린다. 그림은 그대로 남는다.
pub fn set_deleted(db: &Connection, id: &str, deleted: bool) -> Result<()> {
    expect_one(
        db.execute(
            "UPDATE reference_set SET deleted_at = ?2 WHERE id = ?1",
            params![id, deleted.then(now_ms)],
        )?,
        id,
    )
}

#[cfg(test)]
mod tests {
    use studio_core::Category;

    use super::*;
    use crate::{
        Library,
        asset::{self, tests::add},
        project, revision,
    };

    fn place(azimuth_deg: f64, revision_id: &str) -> ReferencePlace {
        ReferencePlace {
            azimuth_deg,
            revision_id: revision_id.into(),
        }
    }

    #[test]
    fn a_set_keeps_one_picture_for_each_direction() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let mine = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let other = lib.write(|tx| project::create(tx, "나", "")).unwrap().id;
        let assets = [1, 2, 3].map(|n| add(&lib, &mine, n, Category::Character));
        let [front, left, back] = [0, 1, 2].map(|i| {
            lib.read(|c| revision::list(c, &assets[i])).unwrap()[0]
                .id
                .clone()
        });
        let store = |id: Option<&str>, project: &str, places: &[ReferencePlace]| {
            lib.write(|tx| save(tx, id, project, " 소녀 ", places))
        };
        let shown = |set: &ReferenceSet| {
            let views = set.views.iter();
            views
                .map(|v| (v.azimuth_deg, v.revision_id.clone()))
                .collect::<Vec<_>>()
        };

        let set = store(None, &mine, &[place(180.0, &back), place(0.0, &front)]).unwrap();
        assert_eq!(set.name, "소녀");
        assert_eq!(
            shown(&set),
            [(0.0, front.clone()), (180.0, back.clone())],
            "앞에서부터 돌아가는 순서"
        );
        assert_eq!(set.views[0].asset_id, assets[0]);

        // 고치면 놓은 그림이 통째로 바뀐다.
        let set = store(
            Some(&set.id),
            &mine,
            &[place(0.0, &front), place(90.0, &left)],
        )
        .unwrap();
        assert_eq!(shown(&set), [(0.0, front.clone()), (90.0, left.clone())]);
        assert_eq!(
            lib.read(|c| list(c, &mine)).unwrap(),
            std::slice::from_ref(&set)
        );
        assert_eq!(lib.read(|c| list(c, &other)).unwrap(), []);

        // 틀린 것은 아무것도 바꾸지 않는다.
        for (project, places, code) in [
            (
                &mine,
                vec![place(0.0, &front), place(0.0, &back)],
                ErrorCode::InvalidInput,
            ),
            (&mine, vec![place(360.0, &front)], ErrorCode::InvalidInput),
            (
                &mine,
                vec![place(f64::NAN, &front)],
                ErrorCode::InvalidInput,
            ),
            (&mine, vec![place(0.0, "없음")], ErrorCode::InvalidInput),
            (&other, vec![place(0.0, &front)], ErrorCode::NotFound),
        ] {
            let e = store(Some(&set.id), project, &places).unwrap_err();
            assert_eq!(e.code, code);
        }
        let e = store(None, &other, &[place(0.0, &front)]).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput, "다른 프로젝트의 그림");
        assert_eq!(lib.read(|c| get(c, &set.id)).unwrap(), set);

        // 그림이나 묶음을 지웠다가 되살린다.
        let gone = |deleted| {
            lib.write(|tx| asset::set_deleted(tx, &assets[1..2], deleted))
                .unwrap();
            shown(&lib.read(|c| get(c, &set.id)).unwrap()).len()
        };
        assert_eq!((gone(true), gone(false)), (1, 2));
        lib.write(|tx| set_deleted(tx, &set.id, true)).unwrap();
        assert_eq!(lib.read(|c| list(c, &mine)).unwrap(), []);
        lib.write(|tx| set_deleted(tx, &set.id, false)).unwrap();
        assert_eq!(lib.read(|c| list(c, &mine)).unwrap(), [set]);
        let e = lib.write(|tx| set_deleted(tx, "없음", true)).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }
}
