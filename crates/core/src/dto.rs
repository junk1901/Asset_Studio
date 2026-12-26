//! 화면과 주고받는 값. Rust 타입이 기준이고 TypeScript 타입은 자동으로 만든다.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AppError, Category, Decision, ExportUsage, ImportOutcome, JobKind, JobState, License,
    ModelNormalize, NodeState, PortType, Recipe, RenderLook, RevisionOrigin, RevisionState, Rights,
    RightsState, Service, Severity, SourceOrigin, StylePreset, SupportGrade, ToolKind, TurnVerdict,
};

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

impl ImportReport {
    /// 등록하지 않은 파일이면 그 이유를 오류로 돌려준다.
    pub fn error_if_rejected(self) -> crate::Result<()> {
        match (self.outcome, self.error) {
            (ImportOutcome::Rejected, Some(e)) => Err(e),
            _ => Ok(()),
        }
    }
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

/// 비교 결과와, 다른 픽셀만 표시한 그림.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Comparison {
    pub stats: DiffStats,
    /// `preview` 주소로 그림을 읽을 때 쓴다.
    pub diff_id: String,
}

/// 묶음의 한 자리에 놓을 그림.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ReferencePlace {
    /// 카메라의 방위각. 0은 앞, 90은 대상의 왼쪽, 180은 뒤, 270은 오른쪽이다.
    pub azimuth_deg: f64,
    pub revision_id: String,
}

/// 묶음에 놓인 그림 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceView {
    pub azimuth_deg: f64,
    pub revision_id: String,
    pub asset_id: String,
    /// 에셋의 이름.
    pub name: String,
    pub format: String,
    #[ts(type = "number")]
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// 묶음의 다른 그림과 키와 발 위치를 맞췄다.
    pub aligned: bool,
}

/// 같은 대상을 여러 방향에서 본 그림의 묶음.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceSet {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub created_at: i64,
    /// 방위각 순서다. 지운 그림은 빠진다.
    pub views: Vec<ReferenceView>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Job {
    pub id: String,
    pub kind: JobKind,
    pub state: JobState,
    pub project_id: Option<String>,
    pub total: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

/// 작업 안의 항목 하나. 가져오기라면 파일 하나다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobItem {
    pub key: String,
    pub label: String,
    pub state: NodeState,
    pub attempts: u32,
    /// 마지막 시도의 오류.
    pub error: Option<AppError>,
    pub output: Option<JobOutput>,
    /// 새로 만들지 않고 저장된 결과를 다시 썼다.
    pub reused: bool,
}

/// 성공한 항목이 만든 것.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum JobOutput {
    Import(ImportReport),
    Revision {
        revision_id: String,
        /// 예전 작업의 기록에는 없다.
        #[serde(default)]
        asset_id: Option<String>,
    },
    Export {
        export_id: String,
    },
    /// 이 PC에 받아 둔 모델 파일.
    Model {
        name: String,
    },
    /// 그래프 노드가 포트마다 만든 파일.
    Node {
        outputs: BTreeMap<String, PortValue>,
    },
}

/// 노드 사이를 오가는 값. 내용은 파일 저장소에 있다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PortValue {
    #[serde(rename = "type")]
    pub kind: PortType,
    pub hash: String,
}

/// 화면에 보내는 진행 상황. 놓쳐도 `Job`을 다시 조회하면 된다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobEvent {
    pub job_id: String,
    pub state: JobState,
    /// 끝난 항목 수. 실패한 항목도 센다. 항목이 하나면 그 안에서 끝난 몫일 수 있다(그림 96장 가운데 40장).
    pub done: u32,
    pub total: u32,
}

/// 묶음의 그림을 견준 결과. 어느 방향인지는 `findings`의 `evidence.azimuths`에 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceCheck {
    pub findings: Vec<Finding>,
    /// 그림마다의 점수. 묶음의 `views`와 순서가 같고 100이 가장 좋다.
    pub scores: Vec<u32>,
}

/// 검사 결과 하나. 같은 규칙은 한 번만 나오고 `evidence`에 개수와 첫 위치가 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Finding {
    pub rule_id: String,
    pub rule_version: u32,
    pub severity: Severity,
    pub message: String,
    #[ts(type = "Record<string, unknown>")]
    pub evidence: serde_json::Value,
}

/// 소리 파일에 적힌 정보.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AudioInfo {
    pub duration_ms: u32,
    pub channels: u32,
    pub sample_rate: u32,
}

/// 영상 파일에 적힌 정보.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VideoInfo {
    pub duration_ms: u32,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// 파일에 적힌 색의 규격. `bt709`처럼 적는다.
    pub color: Option<String>,
}

/// 빙 돌려 찍은 영상의 한 장. 방향은 첫 장이 0도이고 영상이 도는 쪽으로 커진다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TurnFrame {
    pub azimuth_deg: f64,
    pub verdict: TurnVerdict,
}

/// 빙 돌려 찍은 영상을 살펴본 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Turntable {
    pub frames: Vec<TurnFrame>,
    /// 한 바퀴를 도는 것을 찾았다. 아니면 처음부터 끝까지를 한 바퀴로 친 방향이다.
    pub loops: bool,
    /// 모든 장을 한 줄에 `columns`장씩 놓은 미리보기 그림.
    pub sheet: String,
    pub columns: u32,
    /// 미리보기에서 한 장의 크기.
    pub tile: (u32, u32),
}

/// 영상에서 꺼낼 한 장과 놓을 방향.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TurnPick {
    pub frame: u32,
    pub azimuth_deg: f64,
}

/// 3D 파일에 적힌 정보. 같은 메시를 여러 번 놓아도 한 번만 센다.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelInfo {
    pub meshes: u32,
    /// 파일에 적힌 정점 수. glTF는 노멀이나 UV가 갈라지는 곳에서 정점을 나누어 다른 형식보다 많다.
    pub vertices: u32,
    pub faces: u32,
    pub triangles: u32,
    pub materials: Vec<String>,
    pub textures: u32,
    pub bones: u32,
    pub clips: Vec<Clip>,
    /// 폭, 높이, 깊이. Y축이 위다. 함께 쓰는 파일이 없어 잴 수 없으면 없다.
    pub size: Option<[f32; 3]>,
    /// 거짓이면 파일에 단위가 없어 `size`가 몇 m인지 모른다.
    pub in_meters: bool,
}

/// 3D 파일에 든 애니메이션 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Clip {
    pub name: String,
    pub duration_ms: u32,
}

/// 그릴 동작. `clip`은 `ModelInfo::clips`의 차례다. `looped`는 `RenderClip`에 적은 뜻과 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClipChoice {
    pub clip: u32,
    pub looped: bool,
}

/// 모델을 그리는 방법. `clip`이 없으면 멈춘 기본 자세를 그린다. `fit`이 있으면 먼저 모델을 그렇게 맞춘다.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RenderChoice {
    pub clip: Option<ClipChoice>,
    pub fit: Option<ModelNormalize>,
    pub look: RenderLook,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Revision {
    pub id: String,
    pub asset_id: String,
    pub seq: u32,
    pub parent_id: Option<String>,
    pub origin: RevisionOrigin,
    pub state: RevisionState,
    pub recipe: Option<Recipe>,
    pub file_name: String,
    pub hash: String,
    pub format: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// 프레임으로 펼칠 수 있는 움직이는 그림인가.
    pub animated: bool,
    /// FFmpeg로 읽은 소리만 있다.
    pub audio: Option<AudioInfo>,
    /// FFmpeg로 읽은 영상만 있다.
    pub video: Option<VideoInfo>,
    /// 읽을 수 있는 3D 파일만 있다.
    pub model: Option<ModelInfo>,
    pub created_at: i64,
}

/// 승인·반려 요청. 오류가 있는 결과를 승인하려면 규칙 이름과 사유가 모두 필요하다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DecisionRequest {
    pub revision_id: String,
    /// 원본을 승인할 때 어느 프로젝트의 규격으로 검사할지 정한다.
    pub project_id: String,
    pub decision: Decision,
    pub note: String,
    pub waived_rules: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ExportItemRequest {
    pub revision_id: String,
    /// 내보낼 폴더 기준 경로. 비우면 분류와 에셋 이름으로 정한다.
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ExportRequest {
    pub project_id: String,
    pub target_dir: String,
    pub usage: ExportUsage,
    /// 비우면 프로젝트의 승인된 그림과 OGG를 모두 내보낸다.
    pub items: Vec<ExportItemRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExportPlanItem {
    pub revision_id: String,
    pub asset_id: String,
    pub asset_name: String,
    pub path: String,
    /// 시트라면 함께 쓰는 Aseprite 형식의 프레임 정보.
    pub sheet_path: Option<String>,
    pub rights: Rights,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExportPlan {
    /// 사용자가 확인한 내용의 해시. 실행할 때 달라졌으면 다시 확인받는다.
    pub plan_hash: String,
    pub items: Vec<ExportPlanItem>,
    /// 이미 있어서 바뀌는 파일.
    pub conflicts: Vec<String>,
    /// 권리 문제로 이 용도로는 내보낼 수 없다.
    pub blocked: bool,
}

/// 목록 조건. 비운 항목은 거르지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AssetFilter {
    pub project_id: Option<String>,
    pub category: Option<Category>,
    pub rights: Option<RightsState>,
    /// 최신 리비전의 상태.
    pub state: Option<RevisionState>,
    /// 이름이나 태그에 들어 있는 글자. 빈칸으로 나눈 낱말이 모두 있어야 한다.
    pub text: Option<String>,
    /// 지운 에셋만 본다. 아니면 지우지 않은 것만 본다.
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetRow {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub rights: RightsState,
    pub created_at: i64,
    pub revision_count: u32,
    /// 변환을 시작할 리비전. 원본이거나, 프레임으로 나눈 시트다.
    pub base_id: String,
    /// 최신 리비전.
    pub revision_id: String,
    pub state: RevisionState,
    pub format: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// 가나다순.
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetPage {
    pub rows: Vec<AssetRow>,
    /// 조건에 맞는 전체 개수. 첫 쪽에서만 센다.
    pub total: Option<u32>,
    /// 다음 쪽을 읽을 때 넘길 값. 마지막 쪽이면 없다.
    pub next: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetDetail {
    pub row: AssetRow,
    /// 지운 에셋도 되살리거나, 이것으로 만든 그림의 출처를 고치러 열 수 있다.
    pub deleted: bool,
    pub source: SourceInfo,
    pub original_path: Option<String>,
    /// 원본과 함께 보관한 파일의 상대 경로.
    pub files: Vec<String>,
    /// 원본이 가리키지만 가져올 때 없었던 파일.
    pub missing_files: Vec<String>,
    pub licenses: Vec<License>,
    /// 권리를 확인하는 데 빠진 항목.
    pub missing: Vec<String>,
    /// 최신이 먼저다.
    pub revisions: Vec<Revision>,
    /// 이 앱에서 유료 서비스로 만들었을 때만 있다.
    pub generated: Option<Generated>,
}

/// 사용자가 고른 파일. 경로 대신 토큰을 넘겨 화면이 임의 경로를 만들지 못하게 한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Picked {
    pub token: String,
    /// 화면에 보여 줄 이름. 폴더는 전체 경로다.
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PreviewInfo {
    /// `preview` 주소로 그림을 읽을 때 쓴다.
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LibraryInfo {
    /// 열려 있는 라이브러리. 없으면 아직 열지 않은 것이다.
    pub root: Option<String>,
    pub default_root: String,
    /// 시작할 때 라이브러리를 열지 못한 이유.
    pub problem: Option<AppError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProjectChange {
    Name(String),
    Archived(bool),
    /// 프리셋 리비전. `null`이면 해제한다.
    Preset(Option<String>),
}

/// 작업에 쓸 자원의 상한. 비우면 이 PC에 맞춘 값을 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ResourceLimits {
    pub threads: Option<u32>,
    pub memory_gb: Option<u32>,
}

/// 외부 프로그램을 찾은 결과. `problem`이 없으면 쓸 수 있다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolInfo {
    pub kind: ToolKind,
    pub path: Option<String>,
    pub version: Option<String>,
    pub problem: Option<AppError>,
}

/// 유료 서비스에 보낼 요청. 승인할 때 본 것과 같은 내용만 보낸다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct GenerateRequest {
    pub service: Service,
    /// 서비스가 정한 그림체나 모델의 이름.
    pub style: String,
    pub prompt: String,
    pub width: u32,
    pub height: u32,
    pub transparent: bool,
    pub seed: Option<u32>,
}

/// 무료로 확인한 비용. 100만분의 1달러 단위다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GeneratePrice {
    #[ts(type = "number")]
    pub micros: u64,
    /// 계정에 남은 돈. 알려 주지 않는 서비스도 있다.
    #[ts(type = "number | null")]
    pub balance: Option<u64>,
    /// 돈 대신 쓰는 무료나 구독 횟수가 얼마나 남았는지. 없는 서비스도 있다.
    pub free_left: Option<u32>,
    /// 서비스가 알려 준 금액이 아니라 가격표로 어림한 것이다. 실제 금액은 만든 뒤에야 안다.
    pub guessed: bool,
}

/// 에셋을 만들 때 보낸 유료 요청. 금액은 100만분의 1달러 단위다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Generated {
    pub request: GenerateRequest,
    pub model: String,
    #[ts(type = "number")]
    pub approved_micros: u64,
    /// 실제로 나간 금액. 서비스가 알려 주지 않으면 없다.
    #[ts(type = "number | null")]
    pub spent_micros: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ServiceInfo {
    pub service: Service,
    pub has_key: bool,
}

/// 승인하면 인터넷에서 받는 파일.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelFile {
    pub name: String,
    pub source: String,
    pub license: String,
    #[ts(type = "number")]
    pub size: u64,
    pub sha256: String,
    /// 이 PC에 있다.
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingsView {
    pub limits: ResourceLimits,
    /// 비웠을 때 쓰는 값.
    pub usual: ResourceLimits,
    pub max: ResourceLimits,
    pub tools: Vec<ToolInfo>,
    /// 배경 제거에 필요한 파일.
    pub background: Vec<ModelFile>,
    /// 깊이를 뽑는 데 필요한 파일.
    pub depth: Vec<ModelFile>,
}
