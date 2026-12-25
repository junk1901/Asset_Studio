//! 작업 실행기. 상태는 DB에 남기므로 앱이 꺼져도 이어서 실행할 수 있다.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use studio_core::{
    AppError, Cancel, ErrorCode, ExportRequest, ImportOptions, Job, JobEvent, JobItem, JobKind,
    JobState, NodeState, Recipe, Result,
};
use studio_processing::guard;
use studio_storage::{Library, job, revision};

use crate::{Item, export, import::import_file, pipeline};

/// 다시 실행하는 데 필요한 모든 입력. `job.graph_json`에 저장한다.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobSpec {
    Import {
        paths: Vec<PathBuf>,
        options: ImportOptions,
    },
    Pipeline {
        project_id: String,
        inputs: Vec<PipelineInput>,
        recipe: Recipe,
    },
    Export {
        request: ExportRequest,
        /// 사용자가 확인한 계획. 실행할 때 내용이 달라졌으면 거부한다.
        plan_hash: String,
        overwrite: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineInput {
    pub revision_id: String,
    pub label: String,
}

impl JobSpec {
    /// 여러 리비전에 같은 레시피를 적용하는 작업. 레시피와 ID를 미리 확인한다.
    pub fn pipeline(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        recipe: Recipe,
    ) -> Result<Self> {
        recipe.validate()?;
        let inputs = lib.read(|c| {
            revision_ids
                .iter()
                .map(|id| {
                    let label = revision::get(c, id)?.file_name;
                    Ok(PipelineInput {
                        revision_id: id.clone(),
                        label,
                    })
                })
                .collect::<Result<_>>()
        })?;
        Ok(Self::Pipeline {
            project_id: project_id.to_owned(),
            inputs,
            recipe,
        })
    }

    fn kind(&self) -> JobKind {
        match self {
            Self::Import { .. } => JobKind::Import,
            Self::Pipeline { .. } => JobKind::Pipeline,
            Self::Export { .. } => JobKind::Export,
        }
    }

    fn project_id(&self) -> &str {
        match self {
            Self::Import { options, .. } => &options.project_id,
            Self::Pipeline { project_id, .. } => project_id,
            Self::Export { request, .. } => &request.project_id,
        }
    }

    fn labels(&self) -> Vec<String> {
        let name = |p: &PathBuf| {
            p.file_name()
                .unwrap_or(p.as_os_str())
                .to_string_lossy()
                .into_owned()
        };
        match self {
            Self::Import { paths, .. } => paths.iter().map(name).collect(),
            Self::Pipeline { inputs, .. } => inputs.iter().map(|i| i.label.clone()).collect(),
            Self::Export { request, .. } => vec![request.target_dir.clone()],
        }
    }

    /// 항목 하나를 실행한다. 결과를 등록할 때 `item.succeed`를 같은 트랜잭션에서 부른다.
    fn run(&self, lib: &Library, index: usize, item: &Item) -> Result<()> {
        match self {
            Self::Import { paths, options } => {
                import_file(lib, &paths[index], options, item)?.error_if_rejected()
            }
            Self::Pipeline { inputs, recipe, .. } => {
                pipeline::run(lib, &inputs[index].revision_id, recipe, item).map(drop)
            }
            Self::Export {
                request,
                plan_hash,
                overwrite,
            } => export::run(lib, request, plan_hash, *overwrite, item).map(drop),
        }
    }
}

type Sink = Box<dyn Fn(JobEvent) + Send + Sync>;

struct Shared {
    lib: Arc<Library>,
    cancels: Mutex<HashMap<String, Cancel>>,
    closing: AtomicBool,
    sink: Sink,
}

/// 작업을 차례로 하나씩 실행한다. 버리면 실행 중인 작업을 멈추고, 그 작업은 다음 시작 때
/// `interrupted`로 나타난다.
// ponytail: 작업 스레드는 하나다. 메모리 예산과 동시 실행은 T2-02에서 더한다.
pub struct Jobs {
    shared: Arc<Shared>,
    queue: Option<mpsc::Sender<String>>,
    worker: Option<JoinHandle<()>>,
}

impl Jobs {
    pub fn start(
        lib: Arc<Library>,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        lib.write(|tx| job::recover(tx))?;
        // 화면이 멈추지 않도록 물리 코어 하나를 남긴다. SMT라 논리 코어의 절반을 물리 코어로 본다.
        let cores = std::thread::available_parallelism().map_or(2, usize::from) / 2;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(cores.saturating_sub(1).max(1))
            .build()?;
        let shared = Arc::new(Shared {
            lib,
            cancels: Mutex::default(),
            closing: AtomicBool::new(false),
            sink: Box::new(sink),
        });
        let (queue, waiting) = mpsc::channel::<String>();
        let worker = std::thread::Builder::new().name("jobs".into()).spawn({
            let shared = shared.clone();
            move || {
                for id in waiting {
                    if shared.closing.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Err(e) = pool.install(|| shared.run(&id)) {
                        shared.abandon(&id, &e);
                    }
                    shared.cancels().remove(&id);
                }
            }
        })?;
        Ok(Self {
            shared,
            queue: Some(queue),
            worker: Some(worker),
        })
    }

    pub fn submit(&self, spec: &JobSpec) -> Result<String> {
        let labels = spec.labels();
        if labels.is_empty() {
            return Err(
                AppError::new(ErrorCode::InvalidInput).with_detail("처리할 항목이 없습니다")
            );
        }
        let graph = serde_json::to_string(spec)?;
        let id = self.shared.lib.write(|tx| {
            job::create(
                tx,
                spec.kind(),
                Some(spec.project_id()),
                &graph,
                labels.len(),
            )
        })?;
        self.enqueue(&id)?;
        Ok(id)
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        if self.shared.lib.write(|tx| job::cancel_queued(tx, id))? {
            let job = self.get(id)?;
            self.shared.emit(
                id,
                JobState::Cancelled,
                job.succeeded + job.failed,
                job.total,
            );
        } else if let Some(cancel) = self.shared.cancels().get(id) {
            cancel.cancel();
        }
        Ok(())
    }

    /// 성공하지 못한 항목만 다시 실행한다.
    pub fn retry(&self, id: &str) -> Result<()> {
        self.shared.lib.write(|tx| job::requeue(tx, id))?;
        self.enqueue(id)
    }

    pub fn get(&self, id: &str) -> Result<Job> {
        self.shared.lib.read(|c| job::get(c, id))
    }

    pub fn list(&self, limit: u32) -> Result<Vec<Job>> {
        self.shared.lib.read(|c| job::list(c, limit))
    }

    pub fn items(&self, id: &str) -> Result<Vec<JobItem>> {
        let (graph, nodes) = self
            .shared
            .lib
            .read(|c| Ok((job::graph(c, id)?, job::nodes(c, id)?)))?;
        let labels = serde_json::from_str::<JobSpec>(&graph)?.labels();
        Ok(nodes
            .into_iter()
            .map(|n| JobItem {
                key: n.index.to_string(),
                label: labels.get(n.index).cloned().unwrap_or_default(),
                state: n.state,
                attempts: n.attempts,
                error: n.error,
                output: n.output,
            })
            .collect())
    }

    fn enqueue(&self, id: &str) -> Result<()> {
        self.shared
            .cancels()
            .insert(id.to_owned(), Cancel::default());
        self.queue
            .as_ref()
            .and_then(|q| q.send(id.to_owned()).ok())
            .ok_or_else(|| {
                AppError::new(ErrorCode::Internal).with_detail("작업 실행기가 멈췄습니다")
            })
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Relaxed);
        self.shared.cancels().values().for_each(Cancel::cancel);
        self.queue = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Shared {
    fn cancels(&self) -> MutexGuard<'_, HashMap<String, Cancel>> {
        self.cancels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, id: &str, state: JobState, done: u32, total: u32) {
        (self.sink)(JobEvent {
            job_id: id.to_owned(),
            state,
            done,
            total,
        });
    }

    fn run(&self, id: &str) -> Result<()> {
        if !self.lib.write(|tx| job::claim(tx, id))? {
            return Ok(()); // 기다리는 동안 취소되었다.
        }
        let cancel = self.cancels().get(id).cloned().unwrap_or_default();
        let (graph, nodes) = self
            .lib
            .read(|c| Ok((job::graph(c, id)?, job::nodes(c, id)?)))?;
        let spec: JobSpec = serde_json::from_str(&graph)?;
        let total = nodes.len() as u32;
        let left: Vec<_> = nodes
            .into_iter()
            .filter(|n| n.state == NodeState::Pending)
            .collect();
        let mut done = total - left.len() as u32;
        let mut failed = false;
        let mut throttle = Throttle::default();
        self.emit(id, JobState::Running, done, total);

        for node in left {
            if cancel.is_cancelled() {
                break;
            }
            let attempt = self.lib.write(|tx| job::begin(tx, &node.id))?;
            let item = Item {
                job_id: Some(id.to_owned()),
                attempt: Some(attempt.clone()),
                cancel: cancel.clone(),
            };
            if let Err(e) = guard(ErrorCode::Internal, || {
                spec.run(&self.lib, node.index, &item)
            }) {
                // 앱을 닫는 중이면 기록을 그대로 두고 다음 시작 때 복구한다.
                if self.closing.load(Ordering::Relaxed) {
                    return Ok(());
                }
                self.lib.write(|tx| job::fail(tx, &attempt, &e))?;
                if e.code == ErrorCode::Cancelled {
                    break;
                }
                failed = true;
            }
            done += 1;
            if throttle.allow(Instant::now()) {
                self.emit(id, JobState::Running, done, total);
            }
        }
        if self.closing.load(Ordering::Relaxed) && done < total {
            return Ok(());
        }
        let state = match (done < total, failed) {
            (true, _) => JobState::Cancelled,
            (false, true) => JobState::Failed,
            (false, false) => JobState::Succeeded,
        };
        self.lib.write(|tx| job::finish(tx, id, state))?;
        self.emit(id, state, done, total);
        Ok(())
    }

    /// 항목이 아니라 실행기 자체가 실패했다. 라이브러리에 쓸 수 없을 때라 기록도 실패할 수 있다.
    fn abandon(&self, id: &str, error: &AppError) {
        tracing::error!(job = id, %error, "작업을 중단했습니다");
        let _ = self.lib.write(|tx| job::finish(tx, id, JobState::Failed));
        self.emit(id, JobState::Failed, 0, 0);
    }
}

/// 진행 이벤트를 초당 10회 이하로 줄인다. 상태가 바뀌는 이벤트에는 쓰지 않는다.
#[derive(Default)]
struct Throttle(Option<Instant>);

impl Throttle {
    fn allow(&mut self, now: Instant) -> bool {
        let ok = self
            .0
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(100));
        if ok {
            self.0 = Some(now);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};
    use studio_core::{Category, JobOutput, SourceInfo, SourceOrigin};
    use studio_processing::{Rgba, RgbaImage, encode_png};
    use studio_storage::project;

    struct Env {
        dir: tempfile::TempDir,
        project: String,
    }

    impl Env {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let lib = Library::create(&dir.path().join("lib")).unwrap();
            let project = lib.write(|tx| project::create(tx, "시험", "")).unwrap().id;
            Self { dir, project }
        }
        fn open(&self) -> Arc<Library> {
            Arc::new(Library::open(&self.dir.path().join("lib")).unwrap())
        }
        /// 서로 다른 그림 `n`장.
        fn pictures(&self, n: u32) -> Vec<PathBuf> {
            (0..n)
                .map(|i| {
                    let im = RgbaImage::from_pixel(4, 4, Rgba([i as u8, (i >> 8) as u8, 1, 255]));
                    let path = self.dir.path().join(format!("{i}.png"));
                    fs::write(&path, encode_png(&im).unwrap()).unwrap();
                    path
                })
                .collect()
        }
        fn spec(&self, paths: Vec<PathBuf>) -> JobSpec {
            JobSpec::Import {
                paths,
                options: ImportOptions {
                    project_id: self.project.clone(),
                    category: Category::Prop,
                    source: SourceInfo {
                        origin: SourceOrigin::Unknown,
                        url: None,
                        creator: None,
                        tool: None,
                        tool_version: None,
                    },
                    keep_unreadable: false,
                },
            }
        }
    }

    fn count(lib: &Library, table: &str) -> u32 {
        lib.read(|c| Ok(c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?))
            .unwrap()
    }

    fn start(lib: &Arc<Library>) -> (Jobs, mpsc::Receiver<JobEvent>) {
        let (tx, rx) = mpsc::channel();
        (
            Jobs::start(lib.clone(), move |e| drop(tx.send(e))).unwrap(),
            rx,
        )
    }

    fn wait(rx: &mpsc::Receiver<JobEvent>) -> JobEvent {
        loop {
            let e = rx
                .recv_timeout(Duration::from_secs(30))
                .expect("작업이 끝나지 않았다");
            if !matches!(e.state, JobState::Queued | JobState::Running) {
                return e;
            }
        }
    }

    fn folder_is_empty(lib: &Library, name: &str) -> bool {
        fs::read_dir(lib.root().join(name))
            .unwrap()
            .next()
            .is_none()
    }

    #[test]
    fn failed_items_do_not_stop_others_and_retry_runs_only_them() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let mut paths = env.pictures(3);
        let late = env.dir.path().join("나중에.png");
        paths.insert(1, late.clone());
        let id = jobs.submit(&env.spec(paths)).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Failed, 4, 4));
        let items = jobs.items(&id).unwrap();
        assert_eq!(items[1].label, "나중에.png");
        assert_eq!(items[1].state, NodeState::Failed);
        assert_eq!(items[1].error.as_ref().unwrap().code, ErrorCode::Io);
        assert_eq!(items[1].output, None);
        let Some(JobOutput::Import(report)) = &items[0].output else {
            panic!("파일별 보고서가 남아야 한다: {:?}", items[0]);
        };
        assert_eq!(report.outcome, studio_core::ImportOutcome::Imported);
        assert!(report.asset_id.is_some());
        assert_eq!(count(&lib, "asset"), 3);

        fs::copy(env.dir.path().join("0.png"), &late).unwrap();
        fs::write(&late, encode_png(&RgbaImage::new(9, 9)).unwrap()).unwrap();
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        let items = jobs.items(&id).unwrap();
        assert_eq!(
            items.iter().map(|i| i.attempts).collect::<Vec<_>>(),
            [1, 2, 1, 1]
        );
        assert_eq!(count(&lib, "asset"), 4);
        assert_eq!(jobs.retry(&id).unwrap_err().code, ErrorCode::InvalidState);
    }

    #[test]
    fn tc_m19_02_cancel_leaves_no_output_or_temporary_files() {
        let env = Env::new();
        let lib = env.open();
        // 첫 진행 이벤트가 온 순간, 즉 첫 항목을 시작하기 전에 취소한다.
        let (tx, rx) = mpsc::channel();
        let slot: Arc<Mutex<Option<Arc<Jobs>>>> = Arc::default();
        let seen = slot.clone();
        let jobs = Arc::new(
            Jobs::start(lib.clone(), move |e: JobEvent| {
                if e.state == JobState::Running
                    && let Some(jobs) = seen.lock().unwrap().as_ref()
                {
                    jobs.cancel(&e.job_id).unwrap();
                }
                drop(tx.send(e));
            })
            .unwrap(),
        );
        *slot.lock().unwrap() = Some(jobs.clone());
        let id = jobs.submit(&env.spec(env.pictures(5))).unwrap();
        assert_eq!(wait(&rx).state, JobState::Cancelled);
        assert_eq!(
            (
                count(&lib, "asset"),
                count(&lib, "blob"),
                count(&lib, "import_journal")
            ),
            (0, 0, 0)
        );
        assert!(folder_is_empty(&lib, "staging") && folder_is_empty(&lib, "work"));
        assert_eq!(jobs.get(&id).unwrap().state, JobState::Cancelled);

        // 취소한 작업도 다시 실행할 수 있다.
        *slot.lock().unwrap() = None;
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(count(&lib, "asset"), 5);
    }

    #[test]
    fn closing_the_app_marks_running_and_waiting_jobs_interrupted() {
        let env = Env::new();
        let lib = env.open();
        let (first, second) = {
            let (jobs, rx) = start(&lib);
            let first = jobs.submit(&env.spec(env.pictures(300))).unwrap();
            let second = jobs.submit(&env.spec(env.pictures(2))).unwrap();
            rx.recv().unwrap();
            (first, second)
        };
        let done = count(&lib, "asset");
        assert!(done < 300);
        let (jobs, rx) = start(&lib);
        for id in [&first, &second] {
            assert_eq!(jobs.get(id).unwrap().state, JobState::Interrupted);
        }
        jobs.retry(&first).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(
            count(&lib, "asset"),
            300,
            "이미 끝난 항목을 다시 등록하지 않는다"
        );
    }

    #[test]
    fn pipeline_job_converts_each_input_once() {
        use crate::testing::Env;
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let source = || Env::source(SourceOrigin::SelfMade);
        let ids: Vec<_> = (0..3)
            .map(|i| {
                env.import(&format!("{i}.png"), &Env::picture(i), source())
                    .1
            })
            .collect();
        let (jobs, rx) = start(&env.lib);
        let before = env.count("revision");
        let spec = JobSpec::pipeline(&env.lib, &env.project, &ids, recipe.clone()).unwrap();
        let id = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(env.count("revision"), before + 3);
        let item = jobs.items(&id).unwrap().remove(2);
        assert_eq!(item.label, "2.png");
        let Some(JobOutput::Revision { revision_id }) = item.output else {
            panic!("만든 리비전을 알 수 있어야 한다");
        };
        let made = env.lib.read(|c| revision::get(c, &revision_id)).unwrap();
        assert_eq!(made.parent_id.as_ref(), Some(&ids[2]));
        let e = JobSpec::pipeline(&env.lib, &env.project, &["없음".into()], recipe).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }

    #[test]
    fn export_job_reports_why_it_was_refused() {
        use crate::testing::Env;
        use studio_core::ExportUsage;
        let env = Env::new();
        let (_, id) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let (jobs, rx) = start(&env.lib);
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: env.dir.path().to_string_lossy().into_owned(),
            usage: ExportUsage::Commercial,
            items: vec![studio_core::ExportItemRequest {
                revision_id: id,
                path: None,
            }],
        };
        let spec = JobSpec::Export {
            request,
            plan_hash: String::new(),
            overwrite: false,
        };
        let job = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        let error = jobs.items(&job).unwrap().remove(0).error.unwrap();
        assert_eq!(error.code, ErrorCode::NotApproved);
    }

    /// 자식 프로세스를 실제로 강제 종료한다. 정리 코드가 전혀 실행되지 않는 경우를 확인한다.
    #[test]
    fn tc_m19_01_killed_process_can_be_resumed() {
        const ROOT: &str = "STUDIO_TEST_KILL_ROOT";
        if let Ok(root) = std::env::var(ROOT) {
            let spec: JobSpec =
                serde_json::from_str(&fs::read_to_string(format!("{root}/spec.json")).unwrap())
                    .unwrap();
            let lib = Arc::new(Library::open(&Path::new(&root).join("lib")).unwrap());
            let jobs = Jobs::start(lib, |_| {}).unwrap();
            jobs.submit(&spec).unwrap();
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        let env = Env::new();
        let spec = env.spec(env.pictures(1500));
        fs::write(
            env.dir.path().join("spec.json"),
            serde_json::to_string(&spec).unwrap(),
        )
        .unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "jobs::tests::tc_m19_01_killed_process_can_be_resumed",
                "--exact",
            ])
            .env(ROOT, env.dir.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let blobs = env.dir.path().join("lib/blobs");
        let begin = Instant::now();
        while fs::read_dir(&blobs).unwrap().count() < 3 {
            assert!(
                begin.elapsed() < Duration::from_secs(30),
                "자식이 시작하지 않았다"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        child.kill().unwrap();
        child.wait().unwrap();

        let lib = env.open();
        assert_eq!(count(&lib, "import_journal"), 0);
        assert!(folder_is_empty(&lib, "staging"));
        let before = count(&lib, "asset");
        assert!(before < 1500, "종료 전에 작업이 끝나 버렸다");
        let (jobs, _rx) = start(&lib);
        let job = jobs.list(10).unwrap().remove(0);
        assert_eq!(job.state, JobState::Interrupted);
        assert_eq!(
            job.succeeded, before,
            "등록한 에셋과 성공 기록이 같아야 한다"
        );
        // 남은 항목을 모두 돌리면 오래 걸리므로 다시 실행되는 것까지만 본다.
        jobs.retry(&job.id).unwrap();
        while count(&lib, "asset") <= before {
            assert!(begin.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
        let twice: u32 = lib
            .read(|c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM (SELECT blob_hash FROM revision_file GROUP BY blob_hash HAVING count(*) > 1)",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(twice, 0);
    }

    #[test]
    fn tc_m19_05_progress_is_limited_to_ten_per_second() {
        let begin = Instant::now();
        let mut throttle = Throttle::default();
        let sent = (0..1000)
            .filter(|i| throttle.allow(begin + Duration::from_millis(*i)))
            .count();
        assert!((5..=10).contains(&sent), "{sent}");
    }

    #[test]
    fn tc_m19_05_last_state_always_arrives() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        jobs.submit(&env.spec(env.pictures(30))).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Succeeded, 30, 30));
    }
}
