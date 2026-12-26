//! Aseprite로 ASE 파일을 시트로 펼친다. 앱이 직접 읽지 못하는 타일맵과 섞기 방식까지 그린다.

use std::{ffi::OsStr, fs, path::Path, time::Duration};

use studio_core::{AppError, Cancel, ErrorCode, Result};

use crate::process::{Run, run};

/// 시트 그림과, 프레임 정보가 든 JSON.
pub struct Sheet {
    pub image: Vec<u8>,
    pub data: Vec<u8>,
}

/// `dir`에 원본의 사본을 만들어 준다. 프로그램이 원본을 바꿀 수 없다.
pub fn sheet(exe: &Path, file: &[u8], dir: &Path, max: u64, cancel: &Cancel) -> Result<Sheet> {
    fs::write(dir.join("in.aseprite"), file)?;
    let args = [
        "-b",
        "in.aseprite",
        "--sheet-type",
        "packed",
        "--format",
        "json-array",
        "--list-tags",
        "--sheet",
        "out.png",
        "--data",
        "out.json",
    ]
    .map(OsStr::new);
    run(&Run {
        exe,
        args: &args,
        dir,
        limit: Duration::from_secs(300),
        cancel,
        tick: &|| {},
    })?;
    let read = |name: &str| {
        let path = dir.join(name);
        let size = fs::metadata(&path).map(|m| m.len()).map_err(|_| {
            AppError::new(ErrorCode::ToolFailed).with_detail("Aseprite가 시트를 만들지 않았습니다")
        })?;
        if size > max {
            return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(name));
        }
        Ok(fs::read(path)?)
    };
    Ok(Sheet {
        image: read("out.png")?,
        data: read("out.json")?,
    })
}
