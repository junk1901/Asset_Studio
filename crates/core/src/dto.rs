//! 화면과 주고받는 값. Rust 타입이 기준이고 TypeScript 타입은 자동으로 만든다.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub preset_revision_id: Option<String>,
    pub export_profile_id: Option<String>,
    pub created_at: i64,
    pub archived_at: Option<i64>,
}
