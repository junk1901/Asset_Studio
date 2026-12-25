use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{
    AppError, ErrorCode, License, LicenseTerms, Result, RightsState, SourceInfo, license::evaluate,
    new_id, now_ms,
};

use crate::{job::text, project::expect_one};

const SELECT: &str =
    "SELECT l.id, l.name, l.spdx, l.source_url, l.creator, l.commercial_use, l.modification,
       l.attribution_text, l.share_alike, l.terms_captured_at, l.proof_blob, l.created_at
     FROM license_record l";

fn from_row(r: &Row<'_>) -> rusqlite::Result<License> {
    Ok(License {
        id: r.get(0)?,
        terms: LicenseTerms {
            name: r.get(1)?,
            spdx: r.get(2)?,
            source_url: r.get(3)?,
            creator: r.get(4)?,
            commercial_use: text(r, 5)?,
            modification: text(r, 6)?,
            attribution_text: r.get(7)?,
            share_alike: r.get(8)?,
            terms_captured_at: r.get(9)?,
        },
        proof_hash: r.get(10)?,
        created_at: r.get(11)?,
    })
}

pub fn create(db: &Connection, t: &LicenseTerms, proof_hash: Option<&str>) -> Result<License> {
    let name = crate::project::clean_name(&t.name)?;
    let id = new_id();
    db.execute(
        "INSERT INTO license_record(id, name, spdx, source_url, creator, commercial_use, modification,
                                    attribution_text, share_alike, terms_captured_at, proof_blob, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            name,
            t.spdx,
            t.source_url,
            t.creator,
            t.commercial_use.as_str(),
            t.modification.as_str(),
            t.attribution_text,
            t.share_alike,
            t.terms_captured_at,
            proof_hash,
            now_ms()
        ],
    )?;
    Ok(db.query_row(&format!("{SELECT} WHERE l.id = ?1"), [&id], from_row)?)
}

pub fn list(db: &Connection) -> Result<Vec<License>> {
    let mut q = db.prepare(&format!("{SELECT} ORDER BY l.id"))?;
    Ok(q.query_map([], from_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn for_asset(db: &Connection, asset_id: &str) -> Result<Vec<License>> {
    let mut q = db.prepare(&format!(
        "{SELECT} JOIN asset_license a ON a.license_id = l.id WHERE a.asset_id = ?1 ORDER BY l.id"
    ))?;
    Ok(q.query_map([asset_id], from_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn attach(db: &Connection, asset_id: &str, license_id: &str) -> Result<()> {
    source(db, asset_id)?;
    db.execute(
        "INSERT OR IGNORE INTO asset_license(asset_id, license_id) VALUES (?1, ?2)",
        [asset_id, license_id],
    )?;
    refresh(db, asset_id)
}

pub fn detach(db: &Connection, asset_id: &str, license_id: &str) -> Result<()> {
    expect_one(
        db.execute(
            "DELETE FROM asset_license WHERE asset_id = ?1 AND license_id = ?2",
            [asset_id, license_id],
        )?,
        license_id,
    )?;
    refresh(db, asset_id)
}

pub fn source(db: &Connection, asset_id: &str) -> Result<SourceInfo> {
    db.query_row(
        "SELECT origin, url, creator, tool, tool_version FROM asset_source WHERE asset_id = ?1",
        [asset_id],
        |r| {
            Ok(SourceInfo {
                origin: text(r, 0)?,
                url: r.get(1)?,
                creator: r.get(2)?,
                tool: r.get(3)?,
                tool_version: r.get(4)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(asset_id))
}

pub fn set_source(db: &Connection, asset_id: &str, s: &SourceInfo) -> Result<()> {
    expect_one(
        db.execute(
            "UPDATE asset_source SET origin = ?2, url = ?3, creator = ?4, tool = ?5, tool_version = ?6
             WHERE asset_id = ?1",
            params![asset_id, s.origin.as_str(), s.url, s.creator, s.tool, s.tool_version],
        )?,
        asset_id,
    )?;
    refresh(db, asset_id)
}

/// 이 에셋만의 권리 상태. 입력으로 쓴 다른 에셋은 보지 않는다.
pub fn state(db: &Connection, asset_id: &str) -> Result<(RightsState, Vec<String>)> {
    Ok(evaluate(&source(db, asset_id)?, &for_asset(db, asset_id)?))
}

/// 목록에서 거를 때 쓰는 값을 기록과 맞춘다.
pub fn refresh(db: &Connection, asset_id: &str) -> Result<()> {
    db.execute(
        "UPDATE asset SET rights_state = ?2 WHERE id = ?1",
        [asset_id, state(db, asset_id)?.0.as_str()],
    )?;
    Ok(())
}
