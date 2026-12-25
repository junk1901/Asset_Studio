//! 이 PC에 있는 외부 프로그램 찾기.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    time::Duration,
};

use studio_core::{AppError, Cancel, ErrorCode, Result, ToolInfo, ToolKind};

use crate::process::{Run, check_exe, run};

/// 실행 파일의 이름과, 흔히 깔리는 폴더.
fn places(kind: ToolKind) -> (&'static str, &'static [&'static str]) {
    match kind {
        ToolKind::Aseprite => (
            "Aseprite.exe",
            &["Aseprite", r"Steam\steamapps\common\Aseprite"],
        ),
    }
}

/// 있을 만한 곳. 여기에 없으면 사용자가 직접 고른다.
fn candidates(kind: ToolKind) -> Vec<PathBuf> {
    let (exe, folders) = places(kind);
    let roots = ["ProgramFiles", "ProgramFiles(x86)"];
    let known = roots
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|root| folders.iter().map(move |f| Path::new(&root).join(f)));
    let path = std::env::var_os("PATH").unwrap_or_default();
    known
        .chain(std::env::split_paths(&path))
        .map(|folder| folder.join(exe))
        .filter(|p| check_exe(p).is_ok())
        .collect()
}

/// 실행해서 그 프로그램이 맞는지 확인하고 버전을 읽는다.
pub fn probe(kind: ToolKind, exe: &Path) -> Result<String> {
    let said = run(&Run {
        exe,
        args: &[OsStr::new("--version")],
        dir: &std::env::temp_dir(),
        limit: Duration::from_secs(10),
        cancel: &Cancel::default(),
    })?;
    let ToolKind::Aseprite = kind;
    said.lines()
        .find_map(|l| l.trim().strip_prefix("Aseprite "))
        .map(|v| v.chars().take(40).collect())
        .ok_or_else(|| {
            AppError::new(ErrorCode::ToolFailed)
                .with_detail(format!("Aseprite가 아닙니다: {}", exe.display()))
        })
}

/// 사용자가 고른 것을 쓰고, 고르지 않았으면 찾아본다.
pub fn find(kind: ToolKind, chosen: Option<&Path>) -> ToolInfo {
    look(
        kind,
        chosen.map_or_else(|| candidates(kind), |p| vec![p.into()]),
    )
}

fn look(kind: ToolKind, places: Vec<PathBuf>) -> ToolInfo {
    let mut info = ToolInfo {
        kind,
        path: None,
        version: None,
        problem: Some(ErrorCode::ToolMissing.into()),
    };
    for exe in places {
        info.path = Some(exe.display().to_string());
        match probe(kind, &exe) {
            Ok(version) => {
                (info.version, info.problem) = (Some(version), None);
                break;
            }
            Err(e) => info.problem = Some(e),
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::tests::fake;

    #[test]
    fn tc_m18_01_missing_tool_is_reported_and_found_one_is_probed() {
        let missing = look(ToolKind::Aseprite, vec![]);
        assert_eq!((missing.path, missing.version), (None, None));
        assert_eq!(missing.problem.unwrap().code, ErrorCode::ToolMissing);

        let gone = look(ToolKind::Aseprite, vec![r"C:\없음\Aseprite.exe".into()]);
        assert_eq!(gone.problem.unwrap().code, ErrorCode::ToolMissing);

        let found = look(ToolKind::Aseprite, vec![fake()]);
        assert_eq!(found.version.as_deref(), Some("1.3.0-시험"));
        assert!(found.problem.is_none());
    }

    #[test]
    fn other_programs_are_not_taken_for_the_tool() {
        let system = std::env::var_os("SystemRoot").unwrap();
        let other = Path::new(&system).join(r"System32\where.exe");
        assert!(probe(ToolKind::Aseprite, &other).is_err());
    }
}
