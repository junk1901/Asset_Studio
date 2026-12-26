//! 이 PC에 있는 외부 프로그램 찾기.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    time::Duration,
};

use studio_core::{AppError, Cancel, ErrorCode, Result, ToolInfo, ToolKind};

use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
};

use crate::process::{Run, check_exe, run};

/// 실행 파일의 이름과, 흔히 깔리는 폴더.
fn places(kind: ToolKind) -> (&'static str, &'static [&'static str]) {
    match kind {
        ToolKind::Aseprite => (
            "Aseprite.exe",
            &["Aseprite", r"Steam\steamapps\common\Aseprite"],
        ),
        ToolKind::Ffmpeg => ("ffmpeg.exe", &[r"ffmpeg\bin"]),
        ToolKind::Blender => ("blender.exe", &[r"Blender Foundation\Blender 5.2"]),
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
        .chain(registered())
        .map(|folder| folder.join(exe))
        .filter(|p| check_exe(p).is_ok())
        .collect()
}

/// Windows에 지금 등록된 PATH. 앱이 켜질 때 받은 PATH에는 그 뒤에 설치한 프로그램이 없다.
fn registered() -> Vec<PathBuf> {
    let system = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    [
        (HKEY_LOCAL_MACHINE, system),
        (HKEY_CURRENT_USER, "Environment"),
    ]
    .into_iter()
    .filter_map(|(root, key)| {
        let key = RegKey::predef(root).open_subkey(key).ok()?;
        key.get_value::<String, _>("Path").ok()
    })
    .flat_map(|path| {
        let path = expand(&path, |name| std::env::var(name).ok());
        std::env::split_paths(&path).collect::<Vec<_>>()
    })
    .collect()
}

/// `%이름%`을 값으로 바꾼다. 모르는 이름은 그대로 둔다.
fn expand(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut parts = text.split('%');
    let mut out = parts.next().unwrap_or_default().to_string();
    while let Some(name) = parts.next() {
        match (value(name), parts.next()) {
            (Some(value), Some(after)) => out.extend([value.as_str(), after]),
            (None, Some(after)) => out.extend(["%", name, "%", after]),
            (_, None) => out.extend(["%", name]),
        }
    }
    out
}

/// 실행해서 그 프로그램이 맞는지 확인하고 버전을 읽는다.
pub fn probe(kind: ToolKind, exe: &Path) -> Result<String> {
    let ask = |args: &[&str]| {
        run(&Run {
            exe,
            args: &args.iter().map(OsStr::new).collect::<Vec<_>>(),
            dir: &std::env::temp_dir(),
            limit: Duration::from_secs(10),
            cancel: &Cancel::default(),
            tick: &|| {},
        })
    };
    let (name, flag, start) = match kind {
        ToolKind::Aseprite => ("Aseprite", "--version", "Aseprite "),
        ToolKind::Ffmpeg => ("FFmpeg", "-version", "ffmpeg version "),
        ToolKind::Blender => ("Blender", "--version", "Blender "),
    };
    let failed = |why: String| AppError::new(ErrorCode::ToolFailed).with_detail(why);
    let said = ask(&[flag])?;
    let version: String = said
        .lines()
        .find_map(|l| l.trim().strip_prefix(start))
        .map(|v| v.chars().take(40).collect())
        .ok_or_else(|| failed(format!("{name}가 아닙니다: {}", exe.display())))?;
    match kind {
        ToolKind::Aseprite => return Ok(version),
        // 버전마다 파일을 읽고 쓰는 방식이 달라, 시험한 것만 쓴다.
        ToolKind::Blender if version.starts_with("5.2.") => return Ok(version),
        ToolKind::Blender => {
            return Err(failed(format!(
                "Blender 5.2 LTS에서만 시험했습니다. 이것은 {version}입니다"
            )));
        }
        ToolKind::Ffmpeg => {}
    }
    check_exe(&exe.with_file_name("ffprobe.exe"))?;
    let made = ask(&["-hide_banner", "-encoders"])?;
    let can = |l: &str| l.split_whitespace().nth(1) == Some("libvorbis");
    if !made.lines().any(can) {
        return Err(failed(
            "OGG(Vorbis)를 만드는 libvorbis가 없는 FFmpeg입니다".into(),
        ));
    }
    let version = version.split(' ').next().unwrap_or_default();
    Ok(format!("{version} ({})", licence(&said)))
}

/// 빌드할 때 고른 것에 따라 FFmpeg의 라이선스가 달라진다.
fn licence(said: &str) -> &'static str {
    let has = |flag: &str| said.split_whitespace().any(|w| w == flag);
    match (has("--enable-gpl"), has("--enable-version3")) {
        _ if has("--enable-nonfree") => "재배포 금지",
        (true, true) => "GPLv3",
        (true, false) => "GPLv2 이상",
        (false, true) => "LGPLv3",
        (false, false) => "LGPLv2.1 이상",
    }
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
    use crate::{ffmpeg, process::tests::fake};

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
    fn tc_m16_03_ffmpeg_must_be_able_to_make_vorbis() {
        let dir = tempfile::tempdir().unwrap();
        let exe = ffmpeg::fake(&fake(), &dir.path().join("full"));
        assert_eq!(probe(ToolKind::Ffmpeg, &exe).unwrap(), "9.1-시험 (GPLv3)");

        let without = ffmpeg::fake(&fake(), &dir.path().join("lgpl"));
        let e = probe(ToolKind::Ffmpeg, &without).unwrap_err();
        assert!(e.detail.unwrap().contains("Vorbis"));

        std::fs::remove_file(exe.with_file_name("ffprobe.exe")).unwrap();
        let e = probe(ToolKind::Ffmpeg, &exe).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolMissing);
        assert!(e.detail.unwrap().contains("ffprobe.exe"));
    }

    #[test]
    fn programs_installed_after_the_app_started_are_found() {
        // 이 폴더는 언제나 등록되어 있고, 등록된 글은 %SystemRoot%로 시작한다.
        let system = std::env::var("SystemRoot").unwrap() + r"\System32";
        let known = registered();
        let same = |p: &PathBuf| p.as_os_str().eq_ignore_ascii_case(&system);
        assert!(known.iter().any(same), "{known:?}");
    }

    #[test]
    fn names_in_a_registered_path_are_filled_in() {
        let value = |name: &str| (name == "HOME").then(|| r"C:\나".to_string());
        assert_eq!(expand(r"%HOME%\bin;D:\x", value), r"C:\나\bin;D:\x");
        assert_eq!(expand(r"%NO%\a;%HOME%", value), r"%NO%\a;C:\나");
        assert_eq!(expand("100%", value), "100%");
    }

    #[test]
    fn licence_is_read_from_how_it_was_built() {
        let said = |c: &str| licence(&format!("ffmpeg version 9\nconfiguration: {c}"));
        assert_eq!(said("--enable-gpl --enable-version3"), "GPLv3");
        assert_eq!(said("--enable-gpl"), "GPLv2 이상");
        assert_eq!(said("--enable-version3"), "LGPLv3");
        assert_eq!(said("--enable-shared"), "LGPLv2.1 이상");
        assert_eq!(said("--enable-gpl --enable-nonfree"), "재배포 금지");
    }

    #[test]
    fn other_programs_are_not_taken_for_the_tool() {
        let system = std::env::var_os("SystemRoot").unwrap();
        let other = Path::new(&system).join(r"System32\where.exe");
        for kind in ToolKind::ALL {
            assert!(probe(*kind, &other).is_err(), "{kind:?}");
        }
    }
}
