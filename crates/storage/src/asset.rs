use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{
    AppError, AssetDetail, AssetFilter, AssetPage, AssetRow, Category, ErrorCode, MediaKind,
    Result, RevisionState, RightsState, SourceInfo, SourceOrigin, new_id, now_ms,
};

use crate::{job::text, license, paid, revision, tag};

/// 파일 내용에서 다시 계산할 수 있는 정보.
#[derive(Debug, Clone)]
pub struct MediaMeta {
    pub kind: MediaKind,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub meta: serde_json::Value,
}

/// 판정 규칙을 바꾸면 올린다. 값이 낮은 행은 다시 계산할 대상이다.
const PROBE_VERSION: u32 = 5;

/// 이미 있으면 그대로 두되, 판정 규칙이 새로워졌거나 이제 더 알게 되었으면 바꾼다. 소리와 영상은 FFmpeg가,
/// 3D 모델은 함께 쓰는 파일이 있어야 다 알 수 있다.
pub fn insert_media(db: &Connection, hash: &str, m: &MediaMeta) -> Result<()> {
    db.execute(
        "INSERT INTO media_meta(blob_hash, kind, width, height, meta_json, probe_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(blob_hash) DO UPDATE SET
            kind = excluded.kind, width = excluded.width, height = excluded.height,
            meta_json = excluded.meta_json, probe_version = excluded.probe_version
         WHERE excluded.probe_version > probe_version
            OR excluded.meta_json -> '$.audio' IS NOT NULL AND meta_json -> '$.audio' IS NULL
            OR excluded.meta_json -> '$.video' IS NOT NULL AND meta_json -> '$.video' IS NULL
            OR excluded.meta_json ->> '$.model.size' IS NOT NULL
               AND meta_json ->> '$.model.size' IS NULL
            OR excluded.meta_json ->> '$.model.textures' > meta_json ->> '$.model.textures'",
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
    /// 함께 보관할 파일의 상대 경로와 해시.
    pub with: &'a [(&'a str, &'a str)],
    /// 시트라면 프레임 정보(`SheetMeta`)를 담은 파일.
    pub sheet: Option<&'a str>,
    pub source: &'a SourceInfo,
    pub original_path: &'a str,
    pub detail: serde_json::Value,
}

/// 같은 프로젝트에 이미 있는, 원본 내용이 같은 에셋. 함께 쓰는 파일도 모두 들어 있어야 한다.
pub fn find_original(
    db: &Connection,
    project_id: &str,
    hash: &str,
    with: &[(&str, &str)],
) -> Result<Option<String>> {
    let with: Vec<_> = with.iter().map(|(path, hash)| [path, hash]).collect();
    Ok(db
        .query_row(
            "SELECT a.id FROM asset a
             JOIN project_asset pa ON pa.asset_id = a.id AND pa.project_id = ?1
             JOIN revision r ON r.asset_id = a.id AND r.origin = 'original'
             JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
             WHERE f.blob_hash = ?2 AND a.deleted_at IS NULL
               AND NOT EXISTS (
                 SELECT 1 FROM json_each(?3) w WHERE NOT EXISTS (
                   SELECT 1 FROM revision_file s
                   WHERE s.revision_id = r.id AND s.role = 'sidecar'
                     AND s.rel_path = w.value ->> 0 AND s.blob_hash = w.value ->> 1))
             LIMIT 1",
            params![project_id, hash, serde_json::to_string(&with)?],
            |r| r.get(0),
        )
        .optional()?)
}

/// 에셋, 출처, 첫 리비전을 함께 만들고 에셋 ID를 돌려준다. 권리 상태는 출처로 정한다.
pub fn insert_original(db: &Connection, n: &NewOriginal<'_>) -> Result<String> {
    let (asset_id, revision_id) = (insert(db, n)?, new_id());
    db.execute(
        "INSERT INTO revision(id, asset_id, seq, origin, created_at) VALUES (?1, ?2, 1, 'original', ?3)",
        params![revision_id, asset_id, now_ms()],
    )?;
    let mut file = db.prepare(
        "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash) VALUES (?1, ?2, ?3, ?4)",
    )?;
    file.execute(params![revision_id, "primary", n.file_name, n.hash])?;
    for (path, hash) in n.with {
        file.execute(params![revision_id, "sidecar", path, hash])?;
    }
    if let Some(hash) = n.sheet {
        file.execute(params![
            revision_id,
            "sheet_json",
            revision::SHEET_FILE,
            hash
        ])?;
    }
    license::refresh(db, &asset_id)?;
    Ok(asset_id)
}

/// 다른 에셋으로 만든 새 에셋. 리비전은 `add`가 돌려받은 에셋 ID로 추가한다.
pub fn insert_derived(
    db: &Connection,
    project_id: &str,
    category: Category,
    name: &str,
    add: impl FnOnce(&str) -> Result<String>,
) -> Result<String> {
    let asset_id = insert(
        db,
        &NewOriginal {
            project_id,
            category,
            file_name: name,
            hash: "",
            with: &[],
            sheet: None,
            source: &SourceInfo {
                origin: SourceOrigin::Derived,
                url: None,
                creator: None,
                tool: None,
                tool_version: None,
            },
            original_path: "",
            detail: serde_json::json!({}),
        },
    )?;
    let revision_id = add(&asset_id)?;
    license::refresh(db, &asset_id)?;
    Ok(revision_id)
}

fn insert(db: &Connection, n: &NewOriginal<'_>) -> Result<String> {
    let (asset_id, now) = (new_id(), now_ms());
    let file = n.file_name.rsplit('/').next().unwrap_or_default();
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem).trim();
    let name: String = if stem.is_empty() { file } else { stem }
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
        "INSERT INTO project_asset(project_id, asset_id, added_at) VALUES (?1, ?2, ?3)",
        params![n.project_id, asset_id, now],
    )?;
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

/// 목록에서 빼거나 되살린다. 파일은 그대로 남는다.
pub fn set_deleted(db: &Connection, ids: &[String], deleted: bool) -> Result<()> {
    let at = deleted.then(now_ms);
    for id in ids {
        crate::project::expect_one(
            db.execute(
                "UPDATE asset SET deleted_at = ?2 WHERE id = ?1",
                params![id, at],
            )?,
            id,
        )?;
    }
    Ok(())
}

/// 표시 이름과 분류.
pub fn label(db: &Connection, id: &str) -> Result<(String, Category)> {
    Ok(db.query_row(
        "SELECT display_name, category FROM asset WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, text(r, 1)?)),
    )?)
}

pub fn in_project(db: &Connection, id: &str, project_id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM project_asset WHERE asset_id = ?1 AND project_id = ?2)",
        [id, project_id],
        |r| r.get(0),
    )?)
}

/// 묶음에 쓰려고 키를 맞춘 그림은 게임에 쓸 결과가 아니라 최신으로 치지 않는다.
const ROW: &str = "SELECT a.id, a.display_name, a.category, a.rights_state, a.created_at,
       r.seq, r.id, r.state, b.format, b.size, m.width, m.height,
       (SELECT id FROM revision o WHERE o.asset_id = a.id AND o.deleted_at IS NULL
          AND (o.recipe_json IS NULL OR o.recipe_json ->> '$.nodes[0].type' LIKE 'sheet!_%' ESCAPE '!'
               OR o.recipe_json ->> '$.nodes[0].type' IN ('svg_raster', 'background_remove', 'model_render',
                                                            'depth_estimate', 'video_frame'))
        ORDER BY o.seq DESC LIMIT 1),
       (SELECT json_group_array(g.name ORDER BY g.name) FROM asset_tag t
          JOIN tag g ON g.id = t.tag_id WHERE t.asset_id = a.id)
     FROM asset a
     JOIN revision r ON r.asset_id = a.id
       AND r.seq = (SELECT max(seq) FROM revision x
                    WHERE x.asset_id = a.id AND x.deleted_at IS NULL
                      AND COALESCE(x.recipe_json ->> '$.nodes[0].type', '') <> 'reference_align')
     JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
     JOIN blob b ON b.hash = f.blob_hash
     LEFT JOIN media_meta m ON m.blob_hash = b.hash";

fn row(r: &Row<'_>) -> rusqlite::Result<AssetRow> {
    Ok(AssetRow {
        id: r.get(0)?,
        name: r.get(1)?,
        category: text(r, 2)?,
        rights: text(r, 3)?,
        created_at: r.get(4)?,
        revision_count: r.get(5)?,
        revision_id: r.get(6)?,
        state: text(r, 7)?,
        format: r.get(8)?,
        size: r.get::<_, i64>(9)? as u64,
        width: r.get(10)?,
        height: r.get(11)?,
        base_id: r.get(12)?,
        tags: serde_json::from_str(&r.get::<_, String>(13)?).unwrap_or_default(),
    })
}

/// 조건에 맞는 에셋을 최신순으로 `limit`개까지 읽는다. `after`는 앞 쪽의 `next`다.
pub fn list(
    db: &Connection,
    f: &AssetFilter,
    after: Option<&str>,
    limit: u32,
) -> Result<AssetPage> {
    let matching = format!(
        "{ROW} WHERE (a.deleted_at IS NOT NULL) = ?6
           AND (?1 IS NULL OR EXISTS (SELECT 1 FROM project_asset p WHERE p.asset_id = a.id AND p.project_id = ?1))
           AND (?2 IS NULL OR a.category = ?2)
           AND (?3 IS NULL OR a.rights_state = ?3)
           AND (?4 IS NULL OR r.state = ?4)
           AND {}",
        tag::MATCH
    );
    let words = tag::words(f.text.as_deref().unwrap_or_default());
    let filter = params![
        f.project_id,
        f.category.map(Category::as_str),
        f.rights.map(RightsState::as_str),
        f.state.map(RevisionState::as_str),
        words,
        f.deleted
    ];
    // 전체를 훑는 일이라 쪽마다 되풀이하지 않는다. 1만 건의 끝으로 갈 때 가장 오래 걸리던 일이다.
    let total = match after {
        Some(_) => None,
        None => Some(
            db.query_row(&format!("SELECT count(*) FROM ({matching})"), filter, |r| {
                r.get(0)
            })?,
        ),
    };
    // 시간순 ID라 ID만으로 순서와 위치가 정해진다. 하나 더 읽어 다음 쪽이 있는지 본다.
    let mut q = db.prepare(&format!(
        "{matching} AND (?7 IS NULL OR a.id < ?7) ORDER BY a.id DESC LIMIT ?8"
    ))?;
    let mut args = filter.to_vec();
    let more = limit.saturating_add(1);
    args.extend([&after as &dyn rusqlite::ToSql, &more]);
    let mut rows: Vec<_> = q
        .query_map(&args[..], row)?
        .collect::<rusqlite::Result<_>>()?;
    let next = (rows.len() > limit as usize).then(|| {
        rows.truncate(limit as usize);
        rows.last().map(|r| r.id.clone())
    });
    Ok(AssetPage {
        rows,
        total,
        next: next.flatten(),
    })
}

pub fn detail(db: &Connection, id: &str) -> Result<AssetDetail> {
    let row = db
        .query_row(&format!("{ROW} WHERE a.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))?;
    let (original_path, missing, deleted): (_, Option<String>, _) = db.query_row(
        "SELECT original_path, detail_json ->> '$.missing', deleted_at IS NOT NULL
         FROM asset_source JOIN asset ON id = asset_id WHERE asset_id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let files = db
        .prepare(
            "SELECT f.rel_path FROM revision r JOIN revision_file f ON f.revision_id = r.id
             WHERE r.asset_id = ?1 AND r.origin = 'original' AND f.role = 'sidecar'
             ORDER BY f.rel_path",
        )?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(AssetDetail {
        row,
        deleted,
        source: license::source(db, id)?,
        original_path,
        files,
        missing_files: missing.map_or(Ok(vec![]), |m| serde_json::from_str(&m))?,
        licenses: license::for_asset(db, id)?,
        missing: license::state(db, id)?.1,
        revisions: revision::list(db, id)?,
        generated: paid::for_asset(db, id)?,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Library, project};
    use studio_core::SourceOrigin;

    pub(crate) fn add(lib: &Library, project_id: &str, n: u32, category: Category) -> String {
        let source = SourceInfo {
            origin: SourceOrigin::SelfMade,
            url: None,
            creator: n.is_multiple_of(2).then(|| "나".into()),
            tool: None,
            tool_version: None,
        };
        let hash = format!("{n:064x}");
        lib.write(|tx| {
            tx.execute(
                "INSERT INTO blob(hash, size, format, created_at) VALUES (?1, 1, 'png', 0)",
                [&hash],
            )?;
            let meta = serde_json::json!({});
            insert_media(
                tx,
                &hash,
                &MediaMeta {
                    kind: MediaKind::Image,
                    width: Some(n),
                    height: Some(1),
                    meta: meta.clone(),
                },
            )?;
            insert_original(
                tx,
                &NewOriginal {
                    project_id,
                    category,
                    file_name: &format!("그림 {n}.png"),
                    hash: &hash,
                    with: &[],
                    sheet: None,
                    source: &source,
                    original_path: "C:/원본",
                    detail: meta,
                },
            )
        })
        .unwrap()
    }

    #[test]
    fn listing_filters_and_pages_without_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let [a, b] = ["가", "나"].map(|n| lib.write(|tx| project::create(tx, n, "")).unwrap().id);
        let ids: Vec<_> = (0..25)
            .map(|n| {
                add(
                    &lib,
                    &a,
                    n,
                    if n < 5 {
                        Category::Tile
                    } else {
                        Category::Prop
                    },
                )
            })
            .collect();
        add(&lib, &b, 99, Category::Tile);

        let all = AssetFilter {
            project_id: Some(a.clone()),
            ..Default::default()
        };
        let (mut seen, mut after) = (vec![], None);
        loop {
            let first = after.is_none();
            let page = lib.read(|c| list(c, &all, after.as_deref(), 10)).unwrap();
            assert_eq!(page.total, first.then_some(25), "개수는 첫 쪽에서만 센다");
            seen.extend(page.rows.into_iter().map(|r| r.id));
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        assert!(
            seen.iter().eq(ids.iter().rev()),
            "최신이 먼저이고 빠지거나 겹치지 않는다"
        );

        let total = |f: AssetFilter| lib.read(|c| list(c, &f, None, 1)).unwrap().total.unwrap();
        assert_eq!(
            total(AssetFilter {
                category: Some(Category::Tile),
                ..Default::default()
            }),
            6
        );
        assert_eq!(
            total(AssetFilter {
                category: Some(Category::Tile),
                ..all.clone()
            }),
            5
        );
        assert_eq!(
            total(AssetFilter {
                rights: Some(RightsState::Cleared),
                ..all.clone()
            }),
            13
        );
        assert_eq!(
            total(AssetFilter {
                state: Some(RevisionState::Approved),
                ..all
            }),
            0
        );
    }

    #[test]
    fn tc_m03_07_deleted_assets_leave_the_list_and_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let p = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let ids = [1, 2, 3].map(|n| add(&lib, &p, n, Category::Prop));
        let set = |ids: &[String], deleted| lib.write(|tx| set_deleted(tx, ids, deleted));
        let shown = |deleted| {
            let f = AssetFilter {
                project_id: Some(p.clone()),
                deleted,
                ..Default::default()
            };
            let page = lib.read(|c| list(c, &f, None, 10)).unwrap();
            assert_eq!(page.total, Some(page.rows.len() as u32));
            page.rows.into_iter().map(|r| r.id).collect::<Vec<_>>()
        };
        set(&ids[..2], true).unwrap();
        assert_eq!(shown(false), ids[2..]);
        assert_eq!(shown(true), [&*ids[1], &*ids[0]]);
        // 이것으로 만든 그림에서 출처를 고치러 올 수 있어야 한다.
        let detail = |id: &str| lib.read(|c| detail(c, id)).unwrap();
        assert!(detail(&ids[0]).deleted && !detail(&ids[2]).deleted);
        // 지운 파일을 다시 가져오면 새 에셋이 된다.
        let same = |n: u32| {
            let hash = format!("{n:064x}");
            lib.read(|c| find_original(c, &p, &hash, &[])).unwrap()
        };
        assert_eq!((same(1), same(3)), (None, Some(ids[2].clone())));

        let mixed = [ids[2].clone(), "없음".into()];
        assert_eq!(set(&mixed, true).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(
            shown(false),
            ids[2..],
            "하나라도 없으면 아무것도 지우지 않는다"
        );
        set(&ids[..1], false).unwrap();
        assert_eq!(shown(false), [&*ids[2], &*ids[0]]);
    }

    #[test]
    fn detail_collects_everything_about_one_asset() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let p = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let id = add(&lib, &p, 7, Category::Prop);
        let d = lib.read(|c| detail(c, &id)).unwrap();
        assert_eq!(
            (d.row.name.as_str(), d.row.width, d.row.revision_count),
            ("그림 7", Some(7), 1)
        );
        assert_eq!(
            (d.original_path.as_deref(), d.missing.as_slice()),
            (Some("C:/원본"), &["creator".to_owned()][..])
        );
        assert_eq!((d.revisions.len(), d.licenses.len()), (1, 0));
        assert_eq!(d.row.base_id, d.revisions[0].id);
        assert_eq!(d.source, lib.read(|c| license::source(c, &id)).unwrap());
        assert_eq!(
            lib.read(|c| detail(c, "없음")).unwrap_err().code,
            ErrorCode::NotFound
        );
    }
}
