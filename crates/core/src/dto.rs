//! 화면과 주고받는 값. Rust 타입이 기준이고 TypeScript 타입은 자동으로 만든다.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AppError, Category, ImportOutcome, SourceOrigin, StylePreset, SupportGrade};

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

/// 에셋의 출처. 사용자가 입력하며 모르는 항목은 비워 둔다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SourceInfo {
    pub origin: SourceOrigin,
    pub url: Option<String>,
    pub creator: Option<String>,
    pub tool: Option<String>,
    pub tool_version: Option<String>,
}

/// 여러 파일에 함께 적용하는 가져오기 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ImportOptions {
    pub project_id: String,
    pub category: Category,
    pub source: SourceInfo,
    /// 읽을 수 없는 파일도 보관한다.
    pub keep_unreadable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ImportReport {
    pub file_name: String,
    pub outcome: ImportOutcome,
    /// 새로 만든 에셋. `duplicate`이면 이미 있던 에셋이다.
    pub asset_id: Option<String>,
    pub format: String,
    pub grade: SupportGrade,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub warnings: Vec<AppError>,
    pub error: Option<AppError>,
}

/// 두 이미지의 차이.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DiffStats {
    pub changed: u64,
    pub total: u64,
    pub max_channel_diff: u8,
    /// 달라진 영역 `[x, y, 폭, 높이]`.
    pub bounds: Option<[u32; 4]>,
    /// 크기가 달라 한쪽을 늘려서 비교했다.
    pub scaled: bool,
}

/// 저장된 프리셋 리비전. `spec`은 바뀌지 않는다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetRevision {
    pub id: String,
    pub preset_id: String,
    pub name: String,
    pub seq: u32,
    pub spec: StylePreset,
    pub created_at: i64,
}
