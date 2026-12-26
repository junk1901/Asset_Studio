//! 외부 프로그램 하나를 실행한다. 셸을 거치지 않고, 끝나거나 멈추면 그 프로그램이 띄운 것까지
//! 모두 정리한다.

use std::{
    ffi::OsStr,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread::{JoinHandle, sleep, spawn},
    time::{Duration, Instant},
};

use process_wrap::std::{CommandWrap, CreationFlags, JobObject, KillOnDrop};
use studio_core::{AppError, Cancel, ErrorCode, Result};

/// 검은 명령 창을 띄우지 않는다.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// 프로그램이 쓴 글에서 기억하는 길이.
const KEEP: u64 = 1 << 20;

pub struct Run<'a> {
    pub exe: &'a Path,
    pub args: &'a [&'a OsStr],
    /// 프로그램이 일하는 폴더. 끝난 뒤 지워도 되는 곳을 준다.
    pub dir: &'a Path,
    pub limit: Duration,
    pub cancel: &'a Cancel,
    /// 기다리는 동안 자주 부른다. 얼마나 했는지 볼 때 쓴다.
    pub tick: &'a dyn Fn(),
}

/// 실행해도 되는 경로인지 본다. 배치 파일은 인자를 셸이 다시 해석하므로 받지 않는다.
pub fn check_exe(exe: &Path) -> Result<()> {
    let bad = |why: &str| {
        let detail = format!("{why}: {}", exe.display());
        Err(AppError::new(ErrorCode::InvalidInput).with_detail(detail))
    };
    if !exe.is_absolute() {
        return bad("드라이브부터 적은 경로가 아닙니다");
    }
    if !exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return bad("exe 파일이 아닙니다");
    }
    if !exe.is_file() {
        return Err(AppError::new(ErrorCode::ToolMissing).with_detail(exe.display()));
    }
    Ok(())
}

/// 앞부분만 기억하고 나머지는 읽어 버린다. 읽지 않으면 프로그램이 멈춘다.
fn listen(from: Option<impl Read + Send + 'static>) -> JoinHandle<Vec<u8>> {
    spawn(move || {
        let mut kept = vec![];
        if let Some(mut from) = from {
            let _ = from.by_ref().take(KEEP).read_to_end(&mut kept);
            let _ = std::io::copy(&mut from, &mut std::io::sink());
        }
        kept
    })
}

fn text(heard: JoinHandle<Vec<u8>>) -> String {
    String::from_utf8_lossy(&heard.join().unwrap_or_default()).into_owned()
}

/// 끝까지 실행하고 화면에 쓴 글을 돌려준다.
pub fn run(run: &Run<'_>) -> Result<String> {
    check_exe(run.exe)?;
    run.cancel.check()?;
    let mut command = Command::new(run.exe);
    command
        .args(run.args)
        .current_dir(run.dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // 앱이 갑자기 꺼져도 Windows가 함께 정리한다.
    let mut child = CommandWrap::from(command)
        .wrap(CreationFlags(CREATE_NO_WINDOW))
        .wrap(KillOnDrop)
        .wrap(JobObject)
        .spawn()
        .map_err(|e| {
            AppError::new(ErrorCode::ToolFailed).with_detail(format!("{}: {e}", run.exe.display()))
        })?;
    let (out, err) = (listen(child.stdout().take()), listen(child.stderr().take()));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let late = started.elapsed() > run.limit;
        if late || run.cancel.is_cancelled() {
            child.kill()?;
            run.cancel.check()?;
            return Err(AppError::new(ErrorCode::ToolTimeout)
                .with_detail(format!("{}초", run.limit.as_secs())));
        }
        (run.tick)();
        sleep(Duration::from_millis(20));
    };
    let (out, err) = (text(out), text(err));
    if !status.success() {
        let said = if err.trim().is_empty() { &out } else { &err };
        let said: String = said.trim().chars().take(500).collect();
        return Err(AppError::new(ErrorCode::ToolFailed).with_detail(format!("{status}. {said}")));
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    /// `cargo test`가 함께 만드는 시험용 실행 파일.
    pub(crate) fn fake() -> PathBuf {
        let me = std::env::current_exe().unwrap();
        me.ancestors()
            .map(|d| d.join("examples/fake_tool.exe"))
            .find(|p| p.is_file())
            .expect("cargo build -p studio-adapters --example fake_tool")
    }

    fn call(args: &[&str], dir: &Path, limit: Duration, cancel: &Cancel) -> Result<String> {
        let args: Vec<_> = args.iter().map(OsStr::new).collect();
        run(&Run {
            exe: &fake(),
            args: &args,
            dir,
            limit,
            cancel,
            tick: &|| {},
        })
    }

    const MINUTE: Duration = Duration::from_secs(60);

    /// 손자가 파일을 잡을 때까지 기다린다.
    fn held(file: &Path) {
        let until = Instant::now() + Duration::from_secs(20);
        while !file.exists() || fs::File::open(file).is_ok() {
            assert!(Instant::now() < until, "손자가 시작하지 않았습니다");
            sleep(Duration::from_millis(20));
        }
    }

    /// 멈춘 프로그램이 잡고 있던 파일을 Windows가 놓아 주기까지 조금 걸린다.
    fn released(file: &Path) {
        let until = Instant::now() + Duration::from_secs(5);
        while let Err(e) = fs::remove_file(file) {
            assert!(Instant::now() < until, "손자가 남아 파일을 잡고 있다: {e}");
            sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn tc_m18_02_cancel_leaves_no_process_behind() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("held");
        let cancel = Cancel::default();
        let e = std::thread::scope(|s| {
            let running = s.spawn(|| call(&["family"], dir.path(), MINUTE, &cancel));
            held(&file);
            cancel.cancel();
            running.join().unwrap().unwrap_err()
        });
        assert_eq!(e.code, ErrorCode::Cancelled);
        released(&file);
    }

    #[test]
    fn late_program_is_stopped_with_its_children() {
        let dir = tempfile::tempdir().unwrap();
        // PC가 바쁘면 프로그램 셋이 뜨는 데 2초가 넘게 걸리기도 한다.
        let limit = Duration::from_secs(5);
        let e = call(&["family"], dir.path(), limit, &Cancel::default()).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolTimeout);
        let file = dir.path().join("held");
        assert!(file.exists(), "손자가 시작한 뒤에 멈췄다");
        released(&file);
    }

    #[test]
    fn arguments_and_output_pass_through_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let ok = |args: &[&str]| call(args, dir.path(), MINUTE, &Cancel::default());
        let e = ok(&["fail", "빈칸 있음", "a\" & calc", "%PATH%"]).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolFailed);
        let said = e.detail.unwrap();
        assert!(said.contains("빈칸 있음|a\" & calc|%PATH%"), "{said}");
        let loud = ok(&["loud"]).unwrap();
        assert_eq!(loud.len() as u64 / KEEP, 1, "많이 써도 앞부분만 기억한다");
    }

    #[test]
    fn only_full_paths_to_programs_are_run() {
        let dir = tempfile::tempdir().unwrap();
        let batch = dir.path().join("a.bat");
        fs::write(&batch, "").unwrap();
        let code = |p: &Path| check_exe(p).unwrap_err().code;
        assert_eq!(code(&batch), ErrorCode::InvalidInput);
        assert_eq!(code(Path::new("fake_tool.exe")), ErrorCode::InvalidInput);
        assert_eq!(code(&dir.path().join("없음.exe")), ErrorCode::ToolMissing);
        check_exe(&fake()).unwrap();
    }
}
