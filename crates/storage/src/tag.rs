//! 에셋에 붙이는 태그와 글자 검색.

use rusqlite::{Connection, OptionalExtension, params};
use studio_core::{AppError, ErrorCode, Result};

/// `?5`에 담은 낱말(`words`)이 이름이나 태그에 모두 들어 있는가.
///
/// ponytail: 색인 없이 모두 훑는다. 10만 건에서 느려지면 두 글자 색인을 만든다.
pub(crate) const MATCH: &str = "NOT EXISTS (SELECT 1 FROM json_each(?5) w WHERE NOT (
    instr(lower(a.display_name), w.value ->> 0) OR instr(lower(a.display_name), w.value ->> 1)
    OR EXISTS (SELECT 1 FROM asset_tag t JOIN tag g ON g.id = t.tag_id
               WHERE t.asset_id = a.id AND instr(lower(g.name), w.value ->> 0))))";

/// 찾을 낱말. macOS에서 온 파일은 이름의 한글이 자모로 풀려 있어 두 가지로 찾는다.
pub(crate) fn words(text: &str) -> String {
    let words: Vec<_> = text
        .split_whitespace()
        .map(|w| w.to_ascii_lowercase())
        .map(|w| [jamo(&w), w])
        .map(|[loose, w]| [w, loose])
        .collect();
    serde_json::json!(words).to_string()
}

/// 완성된 한글을 첫소리, 가운뎃소리, 끝소리로 푼다. (유니코드 NFD)
fn jamo(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let at = u32::from(c).wrapping_sub(0xAC00);
        if at >= 11172 {
            out.push(c);
            continue;
        }
        let parts = [0x1100 + at / 588, 0x1161 + at % 588 / 28, 0x11A7 + at % 28];
        let used = if at.is_multiple_of(28) { 2 } else { 3 };
        out.extend(parts[..used].iter().filter_map(|p| char::from_u32(*p)));
    }
    out
}

fn clean(name: &str) -> Result<&str> {
    let name = name.trim();
    let bad = name.is_empty()
        || name.chars().count() > 30
        || name.contains(',')
        || name.chars().any(char::is_control);
    if bad {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("태그는 1~30자이고 쉼표를 쓸 수 없습니다"));
    }
    Ok(name)
}

/// 여러 에셋에 한꺼번에 붙이고 뗀다. 대소문자만 다른 태그는 같은 태그로 본다.
pub fn change(db: &Connection, assets: &[String], add: &[String], remove: &[String]) -> Result<()> {
    for name in add {
        let name = clean(name)?;
        let known = db
            .query_row(
                "SELECT id FROM tag WHERE name = ?1 COLLATE NOCASE",
                [name],
                |r| r.get(0),
            )
            .optional()?;
        let id: i64 = match known {
            Some(id) => id,
            None => {
                db.execute("INSERT INTO tag(name) VALUES (?1)", [name])?;
                db.last_insert_rowid()
            }
        };
        for asset in assets {
            db.execute(
                "INSERT OR IGNORE INTO asset_tag(asset_id, tag_id) VALUES (?1, ?2)",
                params![asset, id],
            )?;
        }
    }
    for name in remove {
        for asset in assets {
            db.execute(
                "DELETE FROM asset_tag WHERE asset_id = ?1
                   AND tag_id IN (SELECT id FROM tag WHERE name = ?2)",
                params![asset, name],
            )?;
        }
    }
    db.execute(
        "DELETE FROM tag WHERE id NOT IN (SELECT tag_id FROM asset_tag)",
        [],
    )?;
    Ok(())
}

/// 이미 쓰고 있는 태그. 가나다순이다.
pub fn list(db: &Connection) -> Result<Vec<String>> {
    Ok(db
        .prepare("SELECT name FROM tag ORDER BY name")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Library, asset, asset::tests::add, project};
    use studio_core::{AssetFilter, Category};

    fn names(lib: &Library, text: &str) -> Vec<String> {
        let f = AssetFilter {
            text: Some(text.into()),
            ..Default::default()
        };
        let page = lib.read(|c| asset::list(c, &f, None, 100)).unwrap();
        assert_eq!(page.total, Some(page.rows.len() as u32));
        page.rows.into_iter().map(|r| r.name).collect()
    }

    fn library(all: &[&str]) -> (tempfile::TempDir, Library, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let p = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let ids = (0..).zip(all).map(|(n, name)| {
            let id = add(&lib, &p, n, Category::Prop);
            lib.write(|tx| asset::rename(tx, &id, name)).unwrap();
            id
        });
        let ids = ids.collect();
        (dir, lib, ids)
    }

    #[test]
    fn tc_m03_02_two_letters_find_every_match() {
        let apart = jamo("파란한복");
        let (_dir, lib, ids) = library(&[
            "한복 여자",
            "남자한복_01",
            &apart,
            "한 벌 복장",
            "Hero 100%",
            "모자",
        ]);
        lib.write(|tx| change(tx, &ids[5..], &["한복소품".into()], &[]))
            .unwrap();
        assert_eq!(
            names(&lib, "한복"),
            ["모자", &apart, "남자한복_01", "한복 여자"]
        );
        assert_eq!(
            names(&lib, "여자 한복"),
            ["한복 여자"],
            "낱말의 순서는 상관없다"
        );
        assert_eq!(names(&lib, "hero"), ["Hero 100%"]);
        assert_eq!(
            names(&lib, "0%"),
            ["Hero 100%"],
            "기호도 글자 그대로 찾는다"
        );
        assert_eq!(names(&lib, "_"), ["남자한복_01"]);
        assert_eq!(names(&lib, "  ").len(), 6);
        assert!(names(&lib, "없는말").is_empty());
    }

    #[test]
    fn tags_are_shared_and_disappear_when_unused() {
        let (_dir, lib, ids) = library(&["a", "b"]);
        let change = |on: &[String], add: &[&str], remove: &[&str]| {
            let own = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
            lib.write(|tx| change(tx, on, &own(add), &own(remove)))
        };
        change(&ids, &[" 마을 ", "UI"], &[]).unwrap();
        change(&ids[..1], &["ui", "밤"], &["마을"]).unwrap();
        let tags = |i: usize| lib.read(|c| asset::detail(c, &ids[i])).unwrap().row.tags;
        assert_eq!(
            (tags(0), tags(1)),
            (
                vec!["UI".into(), "밤".into()],
                vec!["UI".into(), "마을".into()]
            )
        );
        change(&ids, &[], &["마을", "밤"]).unwrap();
        assert_eq!(lib.read(list).unwrap(), ["UI"]);
        for bad in ["", "a,b", &"가".repeat(31)] {
            assert!(change(&ids, &[bad], &[]).is_err(), "{bad}");
        }
    }
}
