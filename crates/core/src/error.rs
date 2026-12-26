use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub type Result<T, E = AppError> = std::result::Result<T, E>;

/// 화면에 보여 줄 다음 행동.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum UserAction {
    Retry,
    ChooseFolder,
    UpdateApp,
    OpenLog,
    PickFile,
    KeepOriginalOnly,
    Refresh,
    EditInput,
    ReviewIssues,
    ReviewRights,
    ConfirmOverwrite,
    OpenSettings,
}

macro_rules! error_codes {
    ($($name:ident = $code:literal, $message:literal, [$($action:ident),+];)+) => {
        /// 바뀌지 않는 오류 코드. 이름을 바꾸면 저장된 작업 기록을 읽지 못한다.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
        #[ts(export)]
        pub enum ErrorCode {
            $(#[serde(rename = $code)] $name,)+
        }

        impl ErrorCode {
            pub const ALL: &'static [Self] = &[$(Self::$name,)+];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$name => $code,)+ }
            }

            pub fn message(self) -> &'static str {
                match self { $(Self::$name => $message,)+ }
            }

            pub fn actions(self) -> &'static [UserAction] {
                match self { $(Self::$name => &[$(UserAction::$action),+],)+ }
            }
        }
    };
}

error_codes! {
    LibraryLocked = "LIBRARY_LOCKED", "다른 창이나 프로세스가 이 라이브러리를 사용 중입니다", [Retry];
    LibraryNotFound = "LIBRARY_NOT_FOUND", "라이브러리 폴더를 찾을 수 없습니다", [Retry, ChooseFolder];
    LibraryTooNew = "LIBRARY_TOO_NEW", "더 새로운 버전의 앱에서 만든 라이브러리입니다. 앱을 업데이트해 주세요", [UpdateApp];
    MigrationFailed = "MIGRATION_FAILED", "라이브러리를 새 형식으로 바꾸지 못했습니다. 원래 데이터는 그대로입니다", [OpenLog];
    BlobCorrupt = "BLOB_CORRUPT", "저장된 파일의 내용이 기록과 다릅니다. 이 파일은 사용할 수 없습니다", [PickFile, OpenLog];
    BlobMissing = "BLOB_MISSING", "저장된 원본 파일이 없습니다", [PickFile, OpenLog];
    FileEmpty = "FILE_EMPTY", "빈 파일입니다", [PickFile];
    FileTruncated = "FILE_TRUNCATED", "파일이 중간에 끊겼거나 손상되었습니다. 원본을 다시 받아 주세요", [PickFile, KeepOriginalOnly];
    LimitExceeded = "LIMIT_EXCEEDED", "파일이 허용 크기를 넘었습니다", [PickFile, KeepOriginalOnly];
    SignatureMismatch = "SIGNATURE_MISMATCH", "확장자와 실제 형식이 다릅니다. 실제 형식으로 읽었습니다", [PickFile];
    ColorDepthReduced = "COLOR_DEPTH_REDUCED", "채널당 8비트보다 큰 색을 8비트로 줄여 작업합니다. 원본은 그대로입니다", [KeepOriginalOnly];
    ColorProfileIgnored = "COLOR_PROFILE_IGNORED", "색 프로필을 해석할 수 없어 sRGB로 봅니다", [KeepOriginalOnly];
    AnimationIgnored = "ANIMATION_IGNORED", "애니메이션 파일이라 첫 장면만 사용합니다", [KeepOriginalOnly];
    PartlySupported = "PARTLY_SUPPORTED", "읽지 못하는 요소가 있어 빼고 그렸습니다", [KeepOriginalOnly];
    SidecarMissing = "SIDECAR_MISSING", "함께 쓰는 파일이 없거나 열리지 않습니다", [PickFile, KeepOriginalOnly];
    ArchiveUnsafe = "ARCHIVE_UNSAFE", "압축 파일에 위험한 내용이 있어 열지 않았습니다", [PickFile];
    ExecutableFile = "EXECUTABLE_FILE", "실행 파일입니다. 보관만 할 수 있고 앱에서 실행하지 않습니다", [KeepOriginalOnly];
    FormatUnsupported = "FORMAT_UNSUPPORTED", "아직 읽을 수 없는 형식입니다", [KeepOriginalOnly];
    DecoderPanic = "DECODER_PANIC", "파일을 읽는 중 디코더에 문제가 생겼습니다", [KeepOriginalOnly, OpenLog];
    NotFound = "NOT_FOUND", "요청한 항목을 찾을 수 없습니다", [Refresh];
    InvalidInput = "INVALID_INPUT", "입력값이 올바르지 않습니다", [EditInput];
    NoAnimation = "NO_ANIMATION", "모델에 동작이 들어 있지 않습니다", [PickFile];
    PresetInvalid = "PRESET_INVALID", "프리셋 값이 올바르지 않습니다", [EditInput];
    PaletteInvalid = "PALETTE_INVALID", "팔레트 파일이 올바르지 않습니다", [PickFile];
    GridUncertain = "GRID_UNCERTAIN", "도트 격자를 뚜렷하게 찾지 못했습니다. 칸 크기를 직접 적거나 격자 맞추기를 꺼 주세요", [EditInput];
    InvalidState = "INVALID_STATE", "지금 상태에서는 할 수 없는 작업입니다", [Refresh];
    ApprovalBlocked = "APPROVAL_BLOCKED", "검사 오류가 있어 쓰기로 정할 수 없습니다. 고치거나 예외 사유를 적어 주세요", [ReviewIssues];
    RightsBlocked = "RIGHTS_BLOCKED", "권리가 확인되지 않은 에셋이 포함되어 내보낼 수 없습니다", [ReviewRights];
    NotApproved = "NOT_APPROVED", "쓰기로 하지 않은 결과는 내보낼 수 없습니다", [ReviewIssues];
    ExportConflict = "EXPORT_CONFLICT", "같은 이름의 파일이 이미 있습니다", [ConfirmOverwrite, ChooseFolder];
    ExportPathInvalid = "EXPORT_PATH_INVALID", "내보낼 경로가 허용되지 않습니다", [EditInput, ChooseFolder];
    PlanChanged = "PLAN_CHANGED", "확인한 뒤 내용이 바뀌었습니다. 다시 확인해 주세요", [Refresh];
    ToolMissing = "TOOL_MISSING", "외부 프로그램을 찾을 수 없습니다", [OpenSettings];
    ToolFailed = "TOOL_FAILED", "외부 프로그램이 일을 끝내지 못했습니다", [Retry, OpenSettings];
    ToolTimeout = "TOOL_TIMEOUT", "외부 프로그램이 너무 오래 걸려 멈췄습니다", [Retry];
    ApprovalNeeded = "APPROVAL_NEEDED", "먼저 승인해야 하는 일입니다", [OpenSettings];
    NetworkFailed = "NETWORK_FAILED", "서버와 연결하지 못했습니다", [Retry];
    HashMismatch = "HASH_MISMATCH", "파일이 등록된 것과 달라 쓰지 않았습니다", [Retry];
    ModelMissing = "MODEL_MISSING", "필요한 모델을 아직 받지 않았습니다", [OpenSettings];
    ModelFailed = "MODEL_FAILED", "모델을 실행하지 못했습니다", [Retry];
    KeyMissing = "KEY_MISSING", "API 키를 먼저 넣어 주세요", [OpenSettings];
    KeyRefused = "KEY_REFUSED", "서비스가 API 키를 받아들이지 않았습니다", [OpenSettings];
    BalanceLow = "BALANCE_LOW", "서비스 계정의 잔액이 모자랍니다", [Refresh];
    ServiceRefused = "SERVICE_REFUSED", "서비스가 요청을 처리하지 않았습니다", [EditInput];
    PriceChanged = "PRICE_CHANGED", "승인한 금액보다 비싸져 보내지 않았습니다", [Refresh];
    PaymentUnknown = "PAYMENT_UNKNOWN", "확인 필요: 요금이 나갔을 수 있어 다시 보내지 않았습니다. 서비스 사이트의 사용 내역을 확인해 주세요", [OpenLog];
    Cancelled = "CANCELLED", "작업을 취소했습니다", [Retry];
    Interrupted = "INTERRUPTED", "앱이 종료되어 작업이 중단되었습니다", [Retry];
    FileBusy = "FILE_BUSY", "다른 프로그램이 파일을 사용하고 있습니다", [Retry];
    Io = "IO_ERROR", "파일을 읽거나 쓰지 못했습니다", [Retry, OpenLog];
    Internal = "INTERNAL", "내부 처리 중 오류가 발생했습니다", [OpenLog];
}

/// 사용자에게 보여 줄 수 있는 오류. `detail`은 로그와 "자세히 보기"에만 쓴다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
    pub retriable: bool,
    pub actions: Vec<UserAction>,
}

impl AppError {
    pub fn new(code: ErrorCode) -> Self {
        let actions = code.actions().to_vec();
        Self {
            code,
            message: code.message().to_owned(),
            detail: None,
            retriable: actions.contains(&UserAction::Retry),
            actions,
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl ToString) -> Self {
        self.detail = Some(detail.to_string());
        self
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code.as_str(), self.message)?;
        if let Some(detail) = &self.detail {
            write!(f, " ({detail})")?;
        }
        Ok(())
    }
}

impl From<ErrorCode> for AppError {
    fn from(code: ErrorCode) -> Self {
        Self::new(code)
    }
}

// anyhow와 같은 방식이다. AppError가 std::error::Error를 구현하지 않기 때문에
// 모든 외부 오류를 `?`로 바꿀 수 있다.
impl<E: std::error::Error + 'static> From<E> for AppError {
    fn from(error: E) -> Self {
        let any: &dyn std::any::Any = &error;
        let code = if let Some(io) = any.downcast_ref::<std::io::Error>() {
            match io.raw_os_error() {
                // 다른 프로그램이 파일을 열어 두었거나 일부를 잠갔다.
                Some(32 | 33) => ErrorCode::FileBusy,
                _ => ErrorCode::Io,
            }
        } else {
            ErrorCode::Internal
        };
        Self::new(code).with_detail(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc_m24_11_every_code_has_korean_message_and_action() {
        for code in ErrorCode::ALL {
            let e = AppError::new(*code);
            assert!(
                e.message.chars().any(|c| ('가'..='힣').contains(&c)),
                "{code:?}에 한국어 문구가 없다"
            );
            assert!(!e.actions.is_empty(), "{code:?}에 다음 행동이 없다");
            assert_eq!(
                e.retriable,
                e.actions.contains(&UserAction::Retry),
                "{code:?}: 재시도 가능 여부와 버튼이 다르다"
            );
        }
    }

    #[test]
    fn serialises_code_as_stable_name() {
        let v = serde_json::to_value(AppError::new(ErrorCode::LibraryLocked)).unwrap();
        assert_eq!(v["code"], "LIBRARY_LOCKED");
        assert_eq!(v["retriable"], true);
    }

    #[test]
    fn a_locked_file_is_told_apart_from_other_file_errors() {
        // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_ACCESS_DENIED
        for (os, code) in [
            (32, ErrorCode::FileBusy),
            (33, ErrorCode::FileBusy),
            (5, ErrorCode::Io),
        ] {
            let e: AppError = std::io::Error::from_raw_os_error(os).into();
            assert_eq!(e.code, code);
        }
    }

    #[test]
    fn detail_is_kept_separate_from_message() {
        let e = AppError::new(ErrorCode::Io).with_detail("os error 5");
        assert!(!e.message.contains("os error 5"));
        assert_eq!(e.detail.as_deref(), Some("os error 5"));
    }
}
