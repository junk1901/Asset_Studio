//! 내보낼 때 쓰는 파일 이름 규칙. Windows에서 문제가 되는 이름을 모두 막는다.

use crate::{AppError, ErrorCode, Result};

/// 내보내기가 쓰는 임시 폴더 이름의 앞부분. 사용자 경로에는 쓸 수 없다.
pub const WORK_PREFIX: &str = ".asset-studio-";

fn allowed(c: char) -> bool {
    !c.is_control() && !r#"<>:"/\|?*"#.contains(c)
}

/// 확장자가 있어도 장치 이름으로 해석되는 이름.
fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            let mut c = n.chars();
            matches!(c.next(), Some('1'..='9' | '¹' | '²' | '³')) && c.next().is_none()
        })
    };
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT")
}

/// `/`로 구분한 상대 경로가 폴더를 벗어나지 않고 Windows에서 쓸 수 있는지 확인한다.
pub fn check_relative(path: &str) -> Result<()> {
    let bad = |name: &str| {
        name.is_empty()
            || !name.chars().all(allowed)
            || name.ends_with(['.', ' '])
            || name.encode_utf16().count() > 255
            || reserved(name)
            || name.to_lowercase().starts_with(WORK_PREFIX)
    };
    if path.split('/').any(bad) {
        return Err(AppError::new(ErrorCode::ExportPathInvalid).with_detail(path));
    }
    Ok(())
}

/// 표시 이름을 파일 이름(확장자 제외)으로 바꾼다.
pub fn safe_file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if allowed(c) { c } else { '_' })
        .collect();
    let clean = clean.trim_start().trim_end_matches(['.', ' ']);
    if clean.is_empty() || reserved(clean) || clean.to_lowercase().starts_with(WORK_PREFIX) {
        format!("_{clean}")
    } else {
        clean.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc_m23_03_unsafe_relative_paths_are_rejected() {
        for ok in [
            "a.png",
            "캐릭터/투수 1.png",
            "a.b/c.png",
            "console/com10.png",
        ] {
            check_relative(ok).unwrap_or_else(|e| panic!("{ok}: {e}"));
        }
        let long = format!("{}.png", "가".repeat(256));
        for bad in [
            "",
            "/a.png",
            "\\a.png",
            "C:/a.png",
            "C:a.png",
            "../a.png",
            "a/../../b.png",
            "a/./b.png",
            "a//b.png",
            "a\\..\\b.png",
            "a.png/",
            "a./b.png",
            "a /b.png",
            "a.png ",
            "a.png.",
            "CON.png",
            "con",
            "aux.tar.png",
            "x/NUL.png",
            "COM1.png",
            "lpt9.png",
            "com¹.png",
            "CONIN$",
            "nul .png",
            "a?.png",
            "a:b.png",
            "a\0.png",
            "a\n.png",
            "a|b.png",
            ".asset-studio-1/a.png",
            &long,
        ] {
            let e = check_relative(bad).expect_err(bad);
            assert_eq!(e.code, ErrorCode::ExportPathInvalid, "{bad}");
        }
    }

    #[test]
    fn any_display_name_becomes_a_valid_file_name() {
        for (name, want) in [
            ("투수 대기", "투수 대기"),
            ("a/b\\c:d", "a_b_c_d"),
            ("..", "_"),
            ("con", "_con"),
            ("끝. ", "끝"),
            (" 앞", "앞"),
            ("", "_"),
            (".asset-studio-x", "_.asset-studio-x"),
        ] {
            let got = safe_file_name(name);
            assert_eq!(got, want);
            check_relative(&format!("{got}.png")).unwrap();
        }
    }
}
