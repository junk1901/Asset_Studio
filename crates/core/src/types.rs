use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// DB에 저장하는 문자열과 1:1로 대응하는 열거형을 만든다.
macro_rules! str_enum {
    ($(#[$doc:meta])* $name:ident { $($(#[$attr:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
        #[ts(export)]
        pub enum $name {
            $($(#[$attr])* #[serde(rename = $text)] $variant,)+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text,)+ }
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::AppError;
            fn from_str(s: &str) -> crate::Result<Self> {
                match s {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(crate::AppError::new(crate::ErrorCode::InvalidInput)
                        .with_detail(format!("{}: {s}", stringify!($name)))),
                }
            }
        }
    };
}

pub(crate) use str_enum;

str_enum!(Category {
    Character = "character", Prop = "prop", Building = "building",
    Background = "background", Tile = "tile", Ui = "ui",
    Vfx = "vfx", Audio = "audio", Palette = "palette", Reference = "reference",
    BaseMesh = "base_mesh", Other = "other",
});
str_enum!(
    /// 에셋을 얻은 방법.
    SourceOrigin {
        SelfMade = "self_made", Store = "store", Editor = "editor",
        AiGenerated = "ai_generated", Derived = "derived", Unknown = "unknown",
    }
);
str_enum!(
    /// 유료 생성 서비스.
    Service { RetroDiffusion = "retro_diffusion", PixelLab = "pixellab" }
);
str_enum!(
    /// 유료 요청 하나의 상태. `unknown`이면 사람이 확인하기 전에 다시 보내지 않는다.
    PaidState {
        Approved = "approved", Submitting = "submitting", Unknown = "unknown",
        Running = "running", Succeeded = "succeeded", Failed = "failed",
    }
);
str_enum!(
    /// 영상의 한 장을 쓸 수 있는지.
    TurnVerdict {
        Good = "good", Duplicate = "duplicate", Blurred = "blurred", Distorted = "distorted",
    }
);
str_enum!(RightsState {
    Unknown = "unknown", ReviewRequired = "review_required",
    Cleared = "cleared", Restricted = "restricted",
});
str_enum!(RevisionOrigin {
    Original = "original", Derived = "derived", ExternalEdit = "external_edit",
});
str_enum!(RevisionState {
    Draft = "draft", InReview = "in_review", Approved = "approved",
    Rejected = "rejected", Superseded = "superseded",
});
str_enum!(
    /// 앱이 부를 수 있는 외부 프로그램.
    ToolKind { Aseprite = "aseprite", Ffmpeg = "ffmpeg", Blender = "blender" }
);
str_enum!(JobKind {
    Import = "import", Pipeline = "pipeline", Export = "export", Maintenance = "maintenance",
    Generate = "generate",
});
str_enum!(JobState {
    Queued = "queued", Running = "running", AwaitingReview = "awaiting_review",
    Succeeded = "succeeded", Failed = "failed", Cancelled = "cancelled",
    Interrupted = "interrupted",
});
str_enum!(NodeState {
    Pending = "pending", Running = "running", AwaitingReview = "awaiting_review",
    Succeeded = "succeeded", Failed = "failed", Cancelled = "cancelled", Skipped = "skipped",
});
str_enum!(Severity { Error = "error", Warn = "warn", Info = "info" });
str_enum!(Decision { Approved = "approved", Rejected = "rejected", Revoked = "revoked" });
str_enum!(
    /// 라이선스 조건. 모르면 `Unknown`이며 허용으로 해석하지 않는다.
    Permission { Yes = "yes", No = "no", Unknown = "unknown" }
);
str_enum!(MediaKind {
    Image = "image", Sheet = "sheet", Model = "model", Audio = "audio", Video = "video",
    Palette = "palette", Document = "document", Other = "other",
});
str_enum!(
    /// 파일을 어디까지 다룰 수 있는지. 보관 → 미리보기 → 변환 순으로 넓어진다.
    SupportGrade { Store = "store", Preview = "preview", Transform = "transform" }
);
str_enum!(ImportOutcome {
    Imported = "imported", StoredOnly = "stored_only",
    Duplicate = "duplicate", Rejected = "rejected",
});
str_enum!(
    /// `binary`는 투명·불투명 두 단계로, `keep`은 임계값 이상의 투명도를 그대로 둔다.
    AlphaMode { Binary = "binary", Keep = "keep" }
);
str_enum!(
    /// 상업용은 모든 입력의 권리가 확인되어야 내보낼 수 있다.
    ExportUsage { Commercial = "commercial", NonCommercial = "non_commercial" }
);
str_enum!(
    /// 노드 포트의 종류. 서로 다른 종류는 이을 수 없다.
    PortType {
        Image = "image", ImageSeq = "image_seq", Mask = "mask", Palette = "palette",
        RefSet = "ref_set", GeometryMap = "geometry_map", Video = "video", Model = "model",
        TextureSet = "texture_set", Sheet = "sheet", Audio = "audio", Report = "report",
    }
);
str_enum!(VerticalAlign { Center = "center", Bottom = "bottom" });

#[cfg(test)]
mod tests {
    use super::*;

    /// DB의 CHECK 제약, serde 이름, `as_str`이 서로 어긋나지 않는지 본다.
    #[test]
    fn enum_text_round_trips() {
        for s in JobState::ALL {
            assert_eq!(serde_json::to_value(s).unwrap(), s.as_str());
            assert_eq!(s.as_str().parse::<JobState>().unwrap(), *s);
        }
        assert!("Running".parse::<JobState>().is_err());
    }

    #[test]
    fn ids_sort_by_creation() {
        let ids: Vec<_> = (0..100).map(|_| crate::new_id()).collect();
        assert!(ids.is_sorted());
        assert_eq!(ids[0].len(), 36);
    }
}
