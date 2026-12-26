//! 도메인 타입과 규칙. 파일, DB, 네트워크에 접근하지 않는다.

pub mod cancel;
pub mod dto;
pub mod error;
pub mod license;
pub mod palette;
pub mod path;
pub mod preset;
pub mod recipe;
pub mod sheet;
pub mod types;

pub use cancel::Cancel;
pub use dto::*;
pub use error::{AppError, ErrorCode, Result, UserAction};
pub use license::{License, LicenseTerms, Notice, Rights};
pub use preset::*;
pub use recipe::{
    BackgroundRemove, ModelNormalize, ModelRender, OggEncode, Recipe, ReferenceAlign, RenderClip,
    RenderLook, SheetAseprite, SheetPack, SheetRow, SheetSplit, SheetUnfold, SvgRaster,
};
pub use sheet::{Rect, SheetFrame, SheetMeta, SheetTag};
pub use types::*;

/// 시간순으로 정렬되는 새 ID(UUID v7).
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// 지금 시각. UTC 밀리초.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
