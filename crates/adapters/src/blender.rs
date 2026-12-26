//! Blender로 FBX, OBJ, glTF를 GLB로 바꾼다. Blender는 앱과 함께 나가는 `scripts/blender/run.py`만 실행하고,
//! 앱과는 `job.json`과 `result.json`으로만 이야기한다.

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use studio_core::{AppError, Cancel, ErrorCode, Result};

use crate::process::{Run, run};

/// 설정에서 찾은 프로그램과, 앱과 함께 설치된 스크립트.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Blender {
    pub exe: PathBuf,
    pub script: PathBuf,
}

/// Blender가 읽은 것. 앱이 읽은 값과 맞대어 본다.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Seen {
    pub meshes: u32,
    pub vertices: u32,
    pub faces: u32,
    pub triangles: u32,
    pub materials: Vec<String>,
    pub bones: u32,
    pub clips: Vec<String>,
}

#[derive(Debug)]
pub struct Made {
    pub glb: Vec<u8>,
    pub seen: Seen,
}

#[derive(Default, Deserialize)]
struct Answer {
    error: Option<String>,
    seen: Option<Seen>,
}

/// `dir` 안의 `input`을 GLB로 바꾼다. 함께 쓰는 파일도 `dir`에 있어야 한다.
pub fn to_glb(
    blender: &Blender,
    dir: &Path,
    input: &str,
    max: u64,
    cancel: &Cancel,
) -> Result<Made> {
    let output = "out.glb";
    let job = serde_json::json!({
        "schema": "asset-studio/blender-job@1",
        "kind": "convert",
        "input": input,
        "output": output,
    });
    let failed =
        || AppError::new(ErrorCode::ToolFailed).with_detail("Blender가 결과를 만들지 않았습니다");
    let seen = ask(blender, dir, &job.to_string(), cancel)?
        .seen
        .ok_or_else(failed)?;
    let output = dir.join(output);
    if fs::metadata(&output).map_err(|_| failed())?.len() > max {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail("out.glb"));
    }
    Ok(Made {
        glb: fs::read(output)?,
        seen,
    })
}

/// 일을 시키고 답을 읽는다. 끝났다고 해도 답이 없으면 비어 있다.
fn ask(blender: &Blender, dir: &Path, job: &str, cancel: &Cancel) -> Result<Answer> {
    if !blender.script.is_file() {
        return Err(AppError::new(ErrorCode::ToolMissing).with_detail(blender.script.display()));
    }
    fs::write(dir.join("job.json"), job)?;
    let result = dir.join("result.json");
    let _ = fs::remove_file(&result);
    let before = [
        "-b",
        "--factory-startup",
        "--disable-autoexec",
        "--offline-mode",
        "--python-exit-code",
        "1",
        "-P",
    ]
    .map(OsStr::new);
    let after = [blender.script.as_ref(), "--".as_ref(), "job.json".as_ref()];
    let ran = run(&Run {
        exe: &blender.exe,
        args: &[&before[..], &after].concat(),
        dir,
        limit: Duration::from_secs(600),
        cancel,
    });
    let answer = fs::read(result).ok();
    let answer: Answer = answer
        .and_then(|a| serde_json::from_slice(&a).ok())
        .unwrap_or_default();
    match (ran, &answer.error) {
        (Err(e), Some(why)) if e.code == ErrorCode::ToolFailed => Err(e.with_detail(why)),
        (Err(e), _) => Err(e),
        (Ok(_), _) => Ok(answer),
    }
}

/// 시험용 실행 파일을 Blender의 이름으로 `dir`에 놓는다.
#[cfg(any(test, feature = "mock"))]
pub fn fake(tool: &Path, dir: &Path) -> Blender {
    std::fs::create_dir_all(dir).expect("폴더");
    let [exe, script] = ["blender.exe", "run.py"].map(|n| dir.join(n));
    std::fs::copy(tool, &exe).expect("blender");
    std::fs::write(&script, "").expect("스크립트");
    Blender { exe, script }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{process::tests::fake as tool, tool::probe};
    use studio_core::ToolKind;

    const MAX: u64 = 1 << 20;

    #[test]
    fn tc_m10_01_blender_gets_a_job_and_answers_with_a_result() {
        let dir = tempfile::tempdir().unwrap();
        let blender = fake(&tool(), &dir.path().join("bin"));
        let make = |text: &str, max| {
            fs::write(dir.path().join("in.obj"), text).unwrap();
            to_glb(&blender, dir.path(), "in.obj", max, &Cancel::default())
        };
        let made = make("v 0 0 0", MAX).unwrap();
        assert!(made.glb.starts_with(b"glTF"));
        assert_eq!((made.seen.triangles, made.seen.bones), (24, 2));

        let e = make("broken", MAX).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolFailed);
        assert_eq!(e.detail.as_deref(), Some("까닭"), "Blender가 적은 까닭");
        // 앞의 결과가 남아 있어도 이번 것으로 보지 않는다.
        let e = make("silent", MAX).unwrap_err();
        assert_eq!(
            e.code,
            ErrorCode::ToolFailed,
            "끝났다고 해도 결과가 없으면 실패다"
        );
        assert_eq!(make("", 10).unwrap_err().code, ErrorCode::LimitExceeded);

        fs::remove_file(&blender.script).unwrap();
        let gone = to_glb(&blender, dir.path(), "in.obj", MAX, &Cancel::default());
        assert!(gone.unwrap_err().detail.unwrap().contains("run.py"));
    }

    #[test]
    fn only_versions_that_were_tried_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let ok = fake(&tool(), &dir.path().join("bin"));
        assert_eq!(probe(ToolKind::Blender, &ok.exe).unwrap(), "5.2.6 LTS");
        let new = fake(&tool(), &dir.path().join("5.3"));
        let e = probe(ToolKind::Blender, &new.exe).unwrap_err();
        assert!(e.detail.unwrap().contains("5.2"));
    }

    /// 앱과 함께 나가는 스크립트를 실제 Blender로 실행한다. 실행: `STUDIO_BLENDER`에 blender.exe의 경로를
    /// 적고 `cargo test -p studio-adapters real_blender -- --ignored`.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_01_real_blender_refuses_what_is_not_on_the_list() {
        let exe = std::env::var_os("STUDIO_BLENDER").expect("STUDIO_BLENDER가 필요합니다");
        let blender = Blender {
            exe: exe.into(),
            script: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/blender/run.py"),
        };
        println!("{}", probe(ToolKind::Blender, &blender.exe).unwrap());
        let good = r#""schema":"asset-studio/blender-job@1","kind":"convert","input":"in/a.obj","output":"a.glb""#;
        let ask = |job: String| {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("in")).unwrap();
            fs::write(
                dir.path().join("in/a.obj"),
                "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3",
            )
            .unwrap();
            let done = super::ask(&blender, dir.path(), &job, &Cancel::default());
            let done = done.map(|answer| assert_eq!(answer.seen.unwrap().triangles, 1));
            done.map_err(|e| e.detail.unwrap()).err()
        };
        assert_eq!(ask(format!("{{{good}}}")), None);
        for (job, why) in [
            (format!(r#"{{{good},"script":"x"}}"#), "script"),
            (good_with(good, "convert", "exec"), "모르는 일"),
            (good_with(good, "in/a.obj", "../a.obj"), "밖을"),
            (good_with(good, "a.glb", "C:/a.glb"), "밖을"),
            (good_with(good, "job@1", "job@2"), "모르는 job"),
        ] {
            let said = ask(job).expect("거부해야 한다");
            assert!(said.contains(why), "{said}");
        }
    }

    fn good_with(good: &str, from: &str, to: &str) -> String {
        format!("{{{}}}", good.replace(from, to))
    }
}
