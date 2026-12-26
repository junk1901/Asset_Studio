//! 유료 서비스로 그림을 만든다. 승인 한 건으로 요청을 한 번만 보내고, 접수되었는지 모르면 다시 보내지 않는다.

use std::time::{Duration, Instant};

use studio_adapters::provider::{Made, Permit, Progress, Provider, SubmitError};
use studio_core::{
    AppError, Category, ErrorCode, GenerateRequest, ImportOutcome, ImportReport, JobOutput,
    PaidState, Result, Service, SourceInfo, SourceOrigin, now_ms,
};
use studio_processing::Limits;
use studio_storage::{
    Library, Source, asset,
    paid::{self, Call},
};

use crate::{Item, import::probe_file};

/// 결과를 기다리는 시간. 지나도 접수 번호가 남아 있어 다시 누르면 이어서 확인한다.
const PATIENCE: Duration = Duration::from_secs(15 * 60);
/// 결과를 묻다가 이어서 이만큼 실패하면 그만둔다.
const MISSES: u32 = 5;
/// 같은 요청을 다시 보내 결과를 되찾을 수 있는 시간. 서비스는 결과를 하루만 둔다.
const RECOVERABLE_MS: i64 = 23 * 60 * 60 * 1000;

pub fn service_name(service: Service) -> &'static str {
    match service {
        Service::RetroDiffusion => "Retro Diffusion",
        Service::PixelLab => "PixelLab",
    }
}

/// 출처에 적는 주소. 화면의 `SERVICE_URL`과 같아야 한다.
fn service_url(service: Service) -> &'static str {
    match service {
        Service::RetroDiffusion => "https://retrodiffusion.ai",
        Service::PixelLab => "https://www.pixellab.ai",
    }
}

/// 작업 하나를 실행한다. 앱이 꺼졌다 켜진 뒤에 다시 불러도 된다.
pub fn run(
    lib: &Library,
    provider: &dyn Provider,
    (project_id, category): (&str, Category),
    request: &GenerateRequest,
    item: &Item,
) -> Result<String> {
    let node = item
        .attempt
        .as_ref()
        .map(|a| a.node_id.as_str())
        .unwrap_or_default();
    let call = lib
        .read(|c| paid::find(c, node, request))?
        .ok_or(ErrorCode::ApprovalNeeded)?;
    let recent = call
        .submitted_at
        .is_some_and(|at| now_ms() - at < RECOVERABLE_MS);
    let remote = match (call.state, &call.remote_id) {
        (PaidState::Running, Some(id)) => id.clone(),
        (PaidState::Approved, _) => {
            // 승인한 뒤에 값이 올랐으면 보내지 않는다.
            let now = provider.price(request)?.micros;
            if now > call.approved_micros {
                return Err(ErrorCode::PriceChanged.into());
            }
            item.cancel.check()?;
            submit(lib, provider, &call, request)?
        }
        // 사용자가 '다시'를 눌렀고, 서비스가 같은 이름의 요청을 한 번만 처리한다고 약속했다.
        (PaidState::Unknown, _) if provider.repeatable() && recent => {
            submit(lib, provider, &call, request)?
        }
        (PaidState::Failed, _) => {
            return Err(AppError::new(ErrorCode::ServiceRefused)
                .with_detail("비용을 다시 확인하고 새로 승인해 주세요"));
        }
        _ => return Err(unknown(request.service)),
    };
    let started = Instant::now();
    let mut misses = 0;
    let made = loop {
        // 잠깐 끊긴 것으로 그만두지 않는다. 무료로 묻는 것이라 여러 번 해도 된다.
        let answer = match provider.poll(&remote) {
            Err(e) if misses == MISSES => return Err(e),
            Err(_) => {
                misses += 1;
                Progress::Waiting
            }
            Ok(answer) => {
                misses = 0;
                answer
            }
        };
        match answer {
            Progress::Done(made) => break made,
            Progress::Failed(e) => {
                lib.write(|tx| paid::fail(tx, &call.id))?;
                return Err(e);
            }
            Progress::Waiting if started.elapsed() > PATIENCE => {
                return Err(AppError::new(ErrorCode::NetworkFailed)
                    .with_detail("아직 만드는 중입니다. 다시 누르면 이어서 확인합니다"));
            }
            Progress::Waiting => std::thread::sleep(provider.pause()),
        }
        item.cancel.check()?;
    };
    register(lib, (project_id, category), request, &call, &made, item)
}

fn unknown(service: Service) -> AppError {
    AppError::new(ErrorCode::PaymentUnknown).with_detail(service_name(service))
}

/// '보내는 중'을 디스크에 적은 다음에 보낸다. 그 사이에 앱이 꺼지면 `unknown`이 된다.
fn submit(
    lib: &Library,
    provider: &dyn Provider,
    call: &Call,
    request: &GenerateRequest,
) -> Result<String> {
    lib.write(|tx| paid::start(tx, &call.id, call.state))?;
    let permit = Permit {
        key: call.id.clone(),
    };
    let (state, result) = match provider.submit(permit, request) {
        Ok(id) => (PaidState::Running, Ok(id)),
        // 앞서 보낸 것이 접수되었는지 모르는 때에는, 이번에 닿지 않았어도 여전히 모른다.
        Err(SubmitError::NotSent(e)) => (call.state, Err(e)),
        Err(SubmitError::Rejected(e)) if call.state == PaidState::Approved => {
            (PaidState::Failed, Err(e))
        }
        Err(SubmitError::Rejected(e) | SubmitError::Unknown(e)) => {
            tracing::warn!(error = %e, "유료 요청이 접수되었는지 모릅니다");
            (PaidState::Unknown, Err(unknown(request.service)))
        }
    };
    let remote = result.as_deref().ok();
    lib.write(|tx| paid::sent(tx, &call.id, state, remote))?;
    result
}

/// 돈을 낸 결과이므로 취소를 눌렀어도 저장한다.
fn register(
    lib: &Library,
    (project_id, category): (&str, Category),
    request: &GenerateRequest,
    call: &Call,
    made: &Made,
    item: &Item,
) -> Result<String> {
    let file_name = format!("{}.png", title(&request.prompt, "생성한 그림"));
    let keep = studio_core::Cancel::default();
    let staged = lib.stage(item.job_id.as_deref(), &[Source::Bytes(&made.image)], &keep)?;
    let found = probe_file(&staged.path(0), &file_name, &Limits::default())?;
    if let Some(e) = found.error {
        return Err(e);
    }
    let media = asset::MediaMeta {
        kind: found.kind,
        width: found.width,
        height: found.height,
        meta: found.meta,
    };
    let source = SourceInfo {
        origin: SourceOrigin::AiGenerated,
        url: Some(service_url(request.service).to_owned()),
        creator: None,
        tool: Some(service_name(request.service).to_owned()),
        tool_version: Some(made.model.clone()),
    };
    staged.commit(&[&found.format], |tx, files| {
        let hash = &files[0].hash;
        asset::insert_media(tx, hash, &media)?;
        let id = match asset::find_original(tx, project_id, hash, &[])? {
            Some(id) => id,
            None => asset::insert_original(
                tx,
                &asset::NewOriginal {
                    project_id,
                    category,
                    file_name: &file_name,
                    hash,
                    with: &[],
                    sheet: None,
                    source: &source,
                    original_path: "",
                    detail: serde_json::json!({}),
                },
            )?,
        };
        paid::finish(tx, &call.id, &id, &made.model, made.micros)?;
        let report = ImportReport {
            file_name: file_name.clone(),
            outcome: ImportOutcome::Imported,
            asset_id: Some(id.clone()),
            format: found.format.clone(),
            grade: found.grade,
            width: found.width,
            height: found.height,
            warnings: vec![],
            error: None,
        };
        item.succeed(tx, &JobOutput::Import(report))?;
        Ok(id)
    })
}

/// 글의 앞부분을 파일 이름으로 쓴다. 쓸 수 있는 글자가 없으면 `empty`다.
pub(crate) fn title(prompt: &str, empty: &str) -> String {
    let clean = |c: char| {
        if c.is_control() || r#"\/:*?"<>|."#.contains(c) {
            ' '
        } else {
            c
        }
    };
    let words: String = prompt.chars().map(clean).collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(40).collect();
    match short.trim() {
        "" => empty.into(),
        s => s.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    use studio_adapters::{
        mock::Server,
        provider::{Api, Secret},
    };
    use studio_core::GeneratePrice;
    use studio_storage::job;

    const KEY: &str = "test-key-0123456789";

    /// 가장 단순한 서비스. 시험용 서버에 진짜 HTTP로 묻는다.
    struct Simple(Api, bool);

    impl Provider for Simple {
        fn price(&self, _: &GenerateRequest) -> Result<GeneratePrice> {
            let v = self.0.free("/price", None)?;
            Ok(GeneratePrice {
                micros: v["micros"].as_u64().unwrap(),
                balance: None,
                free_left: None,
                guessed: false,
            })
        }
        fn submit(
            &self,
            permit: Permit,
            _: &GenerateRequest,
        ) -> std::result::Result<String, SubmitError> {
            let v = self
                .0
                .paid("/make", &json!({}), &[("Idempotency-Key", &permit.key)])?;
            Ok(v["id"].as_str().unwrap().to_owned())
        }
        fn poll(&self, id: &str) -> Result<Progress> {
            let v = self.0.free(&format!("/task/{id}"), None)?;
            Ok(match v["state"].as_str().unwrap() {
                "done" => Progress::Done(Made {
                    image: Env::picture(7),
                    micros: Some(40_000),
                    model: "m1".into(),
                }),
                "failed" => Progress::Failed(ErrorCode::ServiceRefused.into()),
                _ => Progress::Waiting,
            })
        }
        fn repeatable(&self) -> bool {
            self.1
        }
        fn pause(&self) -> Duration {
            Duration::from_millis(1)
        }
    }

    fn simple(url: &str) -> Simple {
        let key = Secret::new(KEY).unwrap();
        Simple(Api::new(url, "X-Key", "", key), false)
    }

    fn request() -> GenerateRequest {
        GenerateRequest {
            service: Service::RetroDiffusion,
            style: "s".into(),
            prompt: "파란 갑옷을 입은 기사, 옆모습. 32x32".into(),
            width: 32,
            height: 32,
            transparent: true,
            seed: None,
        }
    }

    /// 50000까지 승인했다.
    fn approved(env: &Env) -> Item {
        let item = env.item();
        let node = &item.attempt.as_ref().unwrap().node_id;
        env.lib
            .write(|tx| paid::approve(tx, node, &request(), 50_000))
            .unwrap();
        item
    }

    fn go(env: &Env, p: &Simple, item: &Item) -> Result<String> {
        let at = (env.project.as_str(), Category::Character);
        run(&env.lib, p, at, &request(), item)
    }

    fn state(env: &Env, item: &Item) -> PaidState {
        let node = &item.attempt.as_ref().unwrap().node_id;
        env.lib
            .read(|c| paid::find(c, node, &request()))
            .unwrap()
            .unwrap()
            .state
    }

    /// `make`는 생성 요청에 대한 대답이다.
    fn server(make: impl Fn() -> Option<(u16, String)> + Send + 'static) -> Server {
        Server::start(move |r| {
            let text = match r.line.as_str() {
                "GET /price" => r#"{"micros":50000}"#.to_owned(),
                "POST /make" => return make().map(|(s, t)| (s, t.into_bytes())),
                _ => r#"{"state":"done"}"#.to_owned(),
            };
            Some((200, text.into_bytes()))
        })
    }

    fn accepts() -> Option<(u16, String)> {
        Some((202, r#"{"id":"t1"}"#.into()))
    }

    #[test]
    fn tc_m18_04_nothing_is_sent_without_approval() {
        let env = Env::new();
        let s = server(accepts);
        let p = simple(&s.url);
        let e = go(&env, &p, &env.item()).unwrap_err();
        assert_eq!(e.code, ErrorCode::ApprovalNeeded);
        // 승인한 것과 내용이 다르면 승인이 없는 것과 같다.
        let item = approved(&env);
        let other = GenerateRequest {
            width: 64,
            ..request()
        };
        let at = (env.project.as_str(), Category::Character);
        let e = run(&env.lib, &p, at, &other, &item).unwrap_err();
        assert_eq!(e.code, ErrorCode::ApprovalNeeded);
        assert_eq!(s.seen().len(), 0);
    }

    #[test]
    fn approved_request_is_sent_once_and_kept_with_prompt_model_and_cost() {
        let env = Env::new();
        let s = server(accepts);
        let item = approved(&env);
        let id = go(&env, &simple(&s.url), &item).unwrap();
        let made = env
            .lib
            .read(|c| paid::for_asset(c, &id))
            .unwrap()
            .expect("요청 기록");
        assert_eq!(made.request, request());
        assert_eq!(
            (made.model.as_str(), made.spent_micros),
            ("m1", Some(40_000))
        );
        let d = env.lib.read(|c| asset::detail(c, &id)).unwrap();
        assert_eq!(d.row.name, "파란 갑옷을 입은 기사, 옆모습 32x32");
        assert_eq!(d.source.origin, SourceOrigin::AiGenerated);
        assert_eq!(d.source.tool.as_deref(), Some("Retro Diffusion"));
        assert_eq!(d.source.url.as_deref(), Some("https://retrodiffusion.ai"));
        // 같은 승인으로 한 번 더 보낼 수 없다.
        assert!(go(&env, &simple(&s.url), &item).is_err());
        assert_eq!(s.count("POST /make"), 1);
    }

    #[test]
    fn tc_m18_05_lost_answer_is_never_sent_again() {
        let mut env = Env::new();
        let s = server(|| None);
        let item = approved(&env);
        let e = go(&env, &simple(&s.url), &item).unwrap_err();
        assert_eq!(e.code, ErrorCode::PaymentUnknown);
        assert_eq!(state(&env, &item), PaidState::Unknown);
        // 앱을 다시 켠다.
        env.reopen();
        let e = go(&env, &simple(&s.url), &item).unwrap_err();
        assert_eq!(e.code, ErrorCode::PaymentUnknown);
        assert!(e.message.contains("확인 필요"));
        assert_eq!(s.count("POST /make"), 1);
    }

    #[test]
    fn tc_m18_05_closing_while_sending_needs_a_check() {
        let mut env = Env::new();
        let s = server(accepts);
        let item = approved(&env);
        let node = item.attempt.as_ref().unwrap().node_id.clone();
        let id = env.lib.read(|c| paid::find(c, &node, &request()));
        let id = id.unwrap().unwrap().id;
        env.lib
            .write(|tx| paid::start(tx, &id, PaidState::Approved))
            .unwrap();
        env.reopen();
        assert_eq!(state(&env, &item), PaidState::Unknown);
        let e = go(&env, &simple(&s.url), &item).unwrap_err();
        assert_eq!(e.code, ErrorCode::PaymentUnknown);
        assert_eq!(s.count("POST /make"), 0);
    }

    #[test]
    fn service_that_promises_one_charge_can_be_asked_again_with_the_same_key() {
        let env = Env::new();
        let first = AtomicBool::new(true);
        let s = server(move || {
            if first.swap(false, Ordering::SeqCst) {
                None
            } else {
                accepts()
            }
        });
        let p = Simple(simple(&s.url).0, true);
        let item = approved(&env);
        assert!(go(&env, &p, &item).is_err());
        go(&env, &p, &item).unwrap();
        let keys: Vec<_> = s
            .seen()
            .into_iter()
            .filter(|r| r.line == "POST /make")
            .map(|r| {
                let line = r.head.to_lowercase();
                let at = line.find("idempotency-key").unwrap();
                line[at..].lines().next().unwrap().to_owned()
            })
            .collect();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], keys[1]);
    }

    #[test]
    fn restart_while_waiting_only_asks_for_the_result() {
        let mut env = Env::new();
        let s = Server::start(|r| {
            let (status, text) = match r.line.as_str() {
                "GET /price" => (200, r#"{"micros":1}"#),
                "POST /make" => (202, r#"{"id":"t1"}"#),
                _ => (503, "{}"),
            };
            Some((status, text.into()))
        });
        let item = approved(&env);
        assert!(go(&env, &simple(&s.url), &item).is_err());
        assert_eq!(state(&env, &item), PaidState::Running);
        env.reopen();
        let later = server(|| panic!("다시 보내면 안 된다"));
        go(&env, &simple(&later.url), &item).unwrap();
        assert_eq!(state(&env, &item), PaidState::Succeeded);
        assert_eq!(later.count("GET /task/t1"), 1);
        assert_eq!(later.seen().len(), 1);
    }

    #[test]
    fn refusals_and_offline_do_not_look_like_payments() {
        let env = Env::new();
        // 닿지 않았으면 승인이 그대로 남는다.
        let item = approved(&env);
        assert!(go(&env, &simple("http://127.0.0.1:1"), &item).is_err());
        assert_eq!(state(&env, &item), PaidState::Approved);
        let busy = server(|| Some((429, "{}".into())));
        assert!(go(&env, &simple(&busy.url), &item).is_err());
        assert_eq!(state(&env, &item), PaidState::Approved);
        // 거절하면 새로 승인해야 한다.
        let no = server(|| Some((402, "{}".into())));
        let e = go(&env, &simple(&no.url), &item).unwrap_err();
        assert_eq!(e.code, ErrorCode::BalanceLow);
        assert_eq!(state(&env, &item), PaidState::Failed);
        assert!(go(&env, &simple(&no.url), &item).is_err());
        assert_eq!(no.count("POST /make"), 1);
        // 승인한 값보다 비싸면 보내지 않는다.
        let dear = Server::start(|_| Some((200, br#"{"micros":50001}"#.to_vec())));
        let e = go(&env, &simple(&dear.url), &approved(&env)).unwrap_err();
        assert_eq!(e.code, ErrorCode::PriceChanged);
        assert_eq!(dear.count("POST"), 0);
    }

    #[test]
    fn tc_m18_06_key_is_not_written_into_the_library() {
        let env = Env::new();
        let log = env.dir.path().join("lib/app.log");
        let file = std::fs::File::create(&log).unwrap();
        let sub = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(std::sync::Mutex::new(file))
            .finish();
        // 다른 시험이 동시에 돌아도 빠짐없이 적히도록 이 시험 프로그램 전체에 건다.
        tracing::subscriber::set_global_default(sub).unwrap();
        // 서비스가 키를 되돌려주는 나쁜 경우까지.
        let echo = |status| server(move || Some((status, json!({"error": KEY}).to_string())));
        for status in [401, 500] {
            let item = approved(&env);
            let e = go(&env, &simple(&echo(status).url), &item).unwrap_err();
            env.lib
                .write(|tx| job::fail(tx, item.attempt.as_ref().unwrap(), &e))
                .unwrap();
        }
        go(&env, &simple(&server(accepts).url), &approved(&env)).unwrap();
        let (mut left, mut files) = (vec![env.dir.path().to_owned()], 0);
        while let Some(path) = left.pop() {
            if path.is_dir() {
                left.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
            } else if let Ok(bytes) = std::fs::read(&path) {
                files += 1;
                let found = bytes.windows(KEY.len()).any(|w| w == KEY.as_bytes());
                assert!(!found, "{}", path.display());
            }
        }
        assert!(files > 3);
        assert!(std::fs::metadata(log).unwrap().len() > 0);
    }

    #[test]
    fn names_come_from_the_prompt() {
        assert_eq!(title("a/b: \"c\"\n d", ""), "a b c d");
        assert_eq!(title(" ... ", "생성한 그림"), "생성한 그림");
        assert_eq!(title(&"가".repeat(100), "").chars().count(), 40);
    }
}
