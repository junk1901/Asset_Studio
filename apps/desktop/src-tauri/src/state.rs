use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use studio_adapters::provider::Services;
use studio_core::{AppError, ErrorCode, JobEvent, Picked, Result, new_id};
use studio_storage::Library;
use studio_workflow::{
    bundle::{self, Unit},
    import::long_path,
    jobs::Jobs,
    settings::Settings,
};
use tauri::{AppHandle, Manager, ipc::Channel};

/// 웹 화면에는 넘기지 않는, 앱이 떠 있는 동안의 상태.
pub struct App {
    settings_file: PathBuf,
    settings: Mutex<Settings>,
    pub services: Arc<Services>,
    open: Mutex<Option<Open>>,
    /// 마지막으로 라이브러리를 여는 데 실패한 이유.
    problem: Mutex<Option<AppError>>,
    picked: Mutex<HashMap<String, Vec<PathBuf>>>,
    units: Mutex<HashMap<String, Vec<Unit>>>,
    previews: Mutex<VecDeque<(String, Vec<u8>)>>,
    listener: Arc<Mutex<Option<Channel<JobEvent>>>>,
}

struct Open {
    // 필드는 순서대로 버려진다. 작업을 먼저 멈춰야 라이브러리 잠금이 풀린다.
    jobs: Arc<Jobs>,
    lib: Arc<Library>,
}

/// 미리보기는 저장하지 않는다. 전후 비교에 필요한 만큼만 둔다.
const PREVIEWS: usize = 4;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl App {
    /// 명령줄의 `--library <폴더>`나 지난번에 쓰던 라이브러리를 연다. `--settings <파일>`을 주면
    /// 평소 설정 대신 그 파일을 쓴다. `--test-server <주소>`를 주면 유료
    /// 요청을 그 서버에만 보내고 API 키를 Windows에 저장하지 않는다.
    pub fn new(app: &AppHandle) -> Self {
        let after = |name: &str| {
            let mut args = std::env::args_os().skip_while(|a| a != name);
            args.nth(1).map(PathBuf::from)
        };
        let settings_file = after("--settings").unwrap_or_else(|| {
            let folder = app.path().app_local_data_dir().unwrap_or_default();
            folder.join("settings.json")
        });
        let state = Self {
            settings: Mutex::new(Settings::load(&settings_file)),
            settings_file,
            services: Arc::new(match after("--test-server") {
                Some(url) => Services::testing(&url.to_string_lossy()),
                None => Services::real(),
            }),
            open: Mutex::default(),
            problem: Mutex::default(),
            picked: Mutex::default(),
            units: Mutex::default(),
            previews: Mutex::default(),
            listener: Arc::default(),
        };
        let last = state.settings().library;
        let result = match after("--library") {
            Some(path) => state.switch(&path, Library::create),
            None => last.map_or(Ok(()), |p| state.switch(&p, Library::open)),
        };
        if let Err(e) = result {
            tracing::warn!(error = %e, "라이브러리를 열지 못했습니다");
            *lock(&state.problem) = Some(e);
        }
        state
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    /// 받은 모델을 두는 곳. 라이브러리와 달리 다른 PC로 옮기지 않는다.
    pub fn models(&self) -> PathBuf {
        self.settings_file.with_file_name("models")
    }

    /// 바꾼 설정이 올바르고 저장되었을 때만 쓴다.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings) -> Result<()>) -> Result<()> {
        let mut current = lock(&self.settings);
        let mut new = current.clone();
        change(&mut new)?;
        new.save(&self.settings_file)?;
        *current = new;
        Ok(())
    }

    pub fn open_library(&self, path: &Path) -> Result<()> {
        self.switch(path, Library::open)?;
        self.save(path)
    }

    /// 빈 폴더면 만들고, 이미 라이브러리면 연다.
    pub fn create_library(&self, path: &Path) -> Result<()> {
        self.switch(path, Library::create)?;
        self.save(path)
    }

    fn switch(&self, path: &Path, open: impl FnOnce(&Path) -> Result<Library>) -> Result<()> {
        let mut current = lock(&self.open);
        if current.as_ref().is_some_and(|o| o.lib.root() == path) {
            return Ok(());
        }
        // 새 라이브러리를 여는 데 실패하면 지금 것을 그대로 쓴다.
        let lib = Arc::new(open(path)?);
        let listener = self.listener.clone();
        let jobs = Jobs::start_with(
            lib.clone(),
            self.services.clone(),
            self.settings().amounts(),
            move |event| {
                let mut channel = lock(&listener);
                if channel.as_ref().is_some_and(|c| c.send(event).is_err()) {
                    *channel = None;
                }
            },
        )?;
        *current = Some(Open {
            jobs: Arc::new(jobs),
            lib,
        });
        *lock(&self.problem) = None;
        lock(&self.previews).clear();
        Ok(())
    }

    /// 다음에 켤 때 열 라이브러리. 명령줄로 연 것은 한 번만 쓰므로 저장하지 않는다.
    fn save(&self, path: &Path) -> Result<()> {
        self.change_settings(|s| {
            s.library = Some(path.into());
            Ok(())
        })
    }

    pub fn library(&self) -> Result<Arc<Library>> {
        lock(&self.open)
            .as_ref()
            .map(|o| o.lib.clone())
            .ok_or_else(not_open)
    }

    pub fn jobs(&self) -> Result<Arc<Jobs>> {
        lock(&self.open)
            .as_ref()
            .map(|o| o.jobs.clone())
            .ok_or_else(not_open)
    }

    pub fn problem(&self) -> Option<AppError> {
        lock(&self.problem).clone()
    }

    pub fn close(&self) {
        *lock(&self.open) = None;
    }

    pub fn listen(&self, channel: Channel<JobEvent>) {
        *lock(&self.listener) = Some(channel);
    }

    /// 사용자가 고른 경로를 보관하고, 화면에는 이름과 토큰만 준다.
    pub fn remember(&self, paths: Vec<PathBuf>) -> Picked {
        let paths: Vec<_> = paths.into_iter().map(long_path).collect();
        let names = paths
            .iter()
            .map(|p| match p.file_name() {
                Some(name) if !p.is_dir() => name.to_string_lossy().into_owned(),
                _ => p.display().to_string(),
            })
            .collect();
        let token = new_id();
        lock(&self.picked).insert(token.clone(), paths);
        Picked { token, names }
    }

    /// 고른 파일, 폴더, ZIP에서 가져올 것을 찾아 보관한다. 폴더가 크면 오래 걸린다.
    pub fn remember_units(&self, paths: Vec<PathBuf>) -> Picked {
        let units = bundle::scan(paths.into_iter().map(long_path).collect());
        let names = units.iter().map(|u| u.label.clone()).collect();
        let token = new_id();
        lock(&self.units).insert(token.clone(), units);
        Picked { token, names }
    }

    pub fn units(&self, token: &str) -> Result<Vec<Unit>> {
        let found = lock(&self.units).get(token).cloned();
        found.ok_or_else(pick_again)
    }

    pub fn paths(&self, token: &str) -> Result<Vec<PathBuf>> {
        let found = lock(&self.picked).get(token).cloned();
        found.ok_or_else(pick_again)
    }

    pub fn path(&self, token: &str) -> Result<PathBuf> {
        self.paths(token)?
            .into_iter()
            .next()
            .ok_or_else(|| ErrorCode::NotFound.into())
    }

    pub fn keep_preview(&self, png: Vec<u8>) -> String {
        let mut previews = lock(&self.previews);
        if previews.len() == PREVIEWS {
            previews.pop_front();
        }
        let id = new_id();
        previews.push_back((id.clone(), png));
        id
    }

    pub fn preview(&self, id: &str) -> Option<Vec<u8>> {
        lock(&self.previews)
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, png)| png.clone())
    }
}

fn pick_again() -> AppError {
    AppError::new(ErrorCode::NotFound).with_detail("파일을 다시 골라 주세요")
}

fn not_open() -> AppError {
    AppError::new(ErrorCode::InvalidState).with_detail("라이브러리를 먼저 열어 주세요")
}

/// 앱 로그를 파일 하나에 남긴다. 5MB를 넘으면 다음 실행 때 새로 시작한다.
pub fn start_log(app: &AppHandle) {
    let Ok(folder) = app.path().app_log_dir() else {
        return;
    };
    let path = folder.join("asset-studio.log");
    let keep = fs::metadata(&path).is_ok_and(|m| m.len() < 5_000_000);
    let file = fs::create_dir_all(&folder).and_then(|()| {
        fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(keep)
            .truncate(!keep)
            .open(path)
    });
    if let Ok(file) = file {
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Mutex::new(file))
            .init();
    }
}
