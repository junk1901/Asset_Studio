//! 유료 생성 서비스. 요청을 보내도 되는지는 `studio_workflow::generate`가 정한다.

use std::{collections::HashMap, fmt, sync::Mutex, time::Duration};

use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::Value;
use studio_core::{AppError, ErrorCode, GeneratePrice, GenerateRequest, Result, Service};
use ureq::Agent;

use crate::http;

mod pixellab;
mod retro_diffusion;

/// API 키. 화면, 로그, DB에 나가지 않도록 내용을 보여 주는 길을 이 크레이트 안에만 둔다.
#[derive(Clone)]
pub struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(가림)")
    }
}

impl Secret {
    pub fn new(text: &str) -> Result<Self> {
        let text = text.trim();
        let fine = (8..=512).contains(&text.len())
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:+/=~".contains(&b));
        if fine {
            Ok(Self(text.to_owned()))
        } else {
            Err(AppError::new(ErrorCode::InvalidInput).with_detail("API 키의 모양이 아닙니다"))
        }
    }

    /// 서비스가 돌려준 글에 키가 섞여 있으면 가린다.
    fn hide(&self, text: &str) -> String {
        text.replace(&self.0, "(가림)")
    }
}

/// 키를 두는 곳.
pub enum Keys {
    /// Windows 자격 증명 관리자.
    Windows,
    /// 시험할 때만 쓴다. 앱을 끄면 사라진다.
    Memory(Mutex<HashMap<Service, Secret>>),
}

// 앱 이름이 바뀌어도 그대로 둔다. 바꾸면 저장해 둔 키를 찾지 못한다.
const OWNER: &str = "Asset Studio";

fn entry(service: Service) -> Result<keyring::Entry> {
    keyring::Entry::new(OWNER, service.as_str()).map_err(store_failed)
}

fn store_failed(e: keyring::Error) -> AppError {
    // 오류에 키의 내용이 들어 있을 수 있어 종류만 남긴다.
    let kind = match e {
        keyring::Error::NoEntry => return ErrorCode::KeyMissing.into(),
        keyring::Error::NoStorageAccess(_) => "Windows 자격 증명 관리자를 열지 못했습니다",
        _ => "Windows 자격 증명 관리자를 쓰지 못했습니다",
    };
    AppError::new(ErrorCode::Internal).with_detail(kind)
}

impl Keys {
    pub fn get(&self, service: Service) -> Result<Secret> {
        match self {
            Self::Windows => Secret::new(&entry(service)?.get_password().map_err(store_failed)?),
            Self::Memory(all) => all
                .lock()
                .ok()
                .and_then(|all| all.get(&service).cloned())
                .ok_or_else(|| ErrorCode::KeyMissing.into()),
        }
    }

    pub fn set(&self, service: Service, key: Secret) -> Result<()> {
        match self {
            Self::Windows => entry(service)?.set_password(&key.0).map_err(store_failed),
            Self::Memory(all) => {
                all.lock()
                    .map_err(|_| ErrorCode::Internal)?
                    .insert(service, key);
                Ok(())
            }
        }
    }

    /// 없어도 성공이다.
    pub fn remove(&self, service: Service) -> Result<()> {
        match self {
            Self::Windows => match entry(service)?.delete_credential() {
                Err(keyring::Error::NoEntry) | Ok(()) => Ok(()),
                Err(e) => Err(store_failed(e)),
            },
            Self::Memory(all) => {
                all.lock()
                    .map_err(|_| ErrorCode::Internal)?
                    .remove(&service);
                Ok(())
            }
        }
    }
}

/// 서비스에 연결하는 데 필요한 것.
pub struct Services {
    pub keys: Keys,
    /// 시험용 서버의 주소. 있으면 진짜 서비스로는 보내지 않는다.
    test_server: Option<String>,
}

impl Services {
    pub fn real() -> Self {
        Self {
            keys: Keys::Windows,
            test_server: None,
        }
    }

    /// 키를 저장하지 않고, 이 PC에 띄운 서버에만 보낸다.
    pub fn testing(server: &str) -> Self {
        let local = http::is_local(server).then_some(server);
        Self {
            keys: Keys::Memory(Mutex::default()),
            test_server: Some(local.unwrap_or("http://127.0.0.1:9").to_owned()),
        }
    }

    pub fn connect(&self, service: Service) -> Result<Box<dyn Provider>> {
        let key = self.keys.get(service)?;
        let base = |real: &str| self.test_server.clone().unwrap_or_else(|| real.to_owned());
        match service {
            Service::RetroDiffusion => Ok(Box::new(retro_diffusion::connect(
                &base(retro_diffusion::BASE),
                key,
            ))),
            Service::PixelLab => Ok(Box::new(pixellab::connect(&base(pixellab::BASE), key))),
        }
    }
}

/// 서비스에 묻기 전에 확인할 수 있는 것.
fn check(request: &GenerateRequest, (min, max): (u32, u32)) -> Result<()> {
    let bad = |why: String| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    if request.prompt.trim().is_empty() || request.prompt.chars().count() > MAX_PROMPT {
        return bad(format!(
            "설명은 1자부터 {MAX_PROMPT}자까지 적을 수 있습니다"
        ));
    }
    if ![request.width, request.height]
        .iter()
        .all(|side| (min..=max).contains(side))
    {
        return bad(format!("너비와 높이는 {min}부터 {max}픽셀까지입니다"));
    }
    Ok(())
}
const MAX_PROMPT: usize = 2000;

/// 접수 번호는 주소에 붙이므로 다른 경로로 바뀔 수 있는 글자를 받지 않는다.
fn task_id(value: &Value) -> std::result::Result<String, SubmitError> {
    let fine = |s: &&str| {
        (1..=128).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    value
        .as_str()
        .filter(fine)
        .map(str::to_owned)
        .ok_or_else(|| SubmitError::Unknown(unreadable("접수 번호")))
}

fn unreadable(what: &str) -> AppError {
    AppError::new(ErrorCode::ServiceRefused)
        .with_detail(format!("서비스의 대답에서 {what}를 읽지 못했습니다"))
}

fn picture(value: &Value) -> Result<Vec<u8>> {
    let text = value.as_str().unwrap_or_default();
    let text = text.split_once("base64,").map_or(text, |(_, rest)| rest);
    match BASE64_STANDARD.decode(text) {
        Ok(bytes) if !bytes.is_empty() => Ok(bytes),
        _ => Err(unreadable("그림 데이터")),
    }
}

/// 달러를 100만분의 1 단위로 바꾼다. 견적보다 많이 나오지 않게 올림한다.
pub fn micros(dollars: f64) -> Option<u64> {
    let all = (dollars * 1e6 - 1e-3).ceil();
    (dollars >= 0.0 && all < 1e15).then_some(all.max(0.0) as u64)
}

/// 생성 요청을 한 번 보낼 권리. 승인 기록을 '보내는 중'으로 바꾼 뒤에만 만든다.
pub struct Permit {
    /// 승인마다 하나뿐인 이름. 같은 이름으로 온 요청을 한 번만 처리하는 서비스에 함께 보낸다.
    pub key: String,
}

#[derive(Debug)]
pub enum SubmitError {
    /// 서비스에 닿지 않았거나 접수하지 않았다. 다시 보내도 된다.
    NotSent(AppError),
    /// 거절했다. 요금이 없다.
    Rejected(AppError),
    /// 접수되었는지 모른다. 다시 보내면 요금이 두 번 나갈 수 있다.
    Unknown(AppError),
}

#[derive(Debug)]
pub struct Made {
    pub image: Vec<u8>,
    pub micros: Option<u64>,
    pub model: String,
}

#[derive(Debug)]
pub enum Progress {
    Waiting,
    Done(Made),
    /// 서비스가 만들지 못했다.
    Failed(AppError),
}

pub trait Provider: Sync {
    /// 무료로 비용을 확인한다. 요청에 문제가 있으면 여기서 알린다.
    fn price(&self, request: &GenerateRequest) -> Result<GeneratePrice>;

    /// 돈이 드는 유일한 함수. 접수 번호를 돌려준다.
    fn submit(
        &self,
        permit: Permit,
        request: &GenerateRequest,
    ) -> std::result::Result<String, SubmitError>;

    /// 무료로 진행을 확인한다.
    fn poll(&self, id: &str) -> Result<Progress>;

    /// 같은 `Permit::key`로 다시 보내도 요금이 한 번만 나간다고 서비스가 약속한 경우에만 참이다.
    fn repeatable(&self) -> bool {
        false
    }

    fn pause(&self) -> Duration {
        Duration::from_secs(3)
    }
}

/// 그림을 base64로 담아도 넉넉하다.
const MAX_ANSWER: u64 = 64 << 20;
/// 이보다 오래 쉬라고 하면 기다리지 않고 알린다.
const MAX_REST: Duration = Duration::from_secs(30);

/// 서비스 하나에 요청을 보내는 도구. 키를 다른 주소로 보내지 않도록 주소 이동을 따라가지 않는다.
pub struct Api {
    agent: Agent,
    base: String,
    header: &'static str,
    prefix: &'static str,
    key: Secret,
}

/// 대답을 받지 못했다. `sent`가 거짓이면 요청이 서비스에 닿지 않은 것이 확실하다.
struct Lost {
    sent: bool,
    error: AppError,
}

impl Api {
    pub fn new(base: &str, header: &'static str, prefix: &'static str, key: Secret) -> Self {
        Self {
            agent: http::agent(base, 0),
            base: base.trim_end_matches('/').to_owned(),
            header,
            prefix,
            key,
        }
    }

    fn call(
        &self,
        path: &str,
        body: Option<&Value>,
        extra: &[(&str, &str)],
    ) -> std::result::Result<(u16, Value, Duration), Lost> {
        let url = format!("{}{path}", self.base);
        let auth = format!("{}{}", self.prefix, self.key.0);
        let answer = match body {
            Some(body) => {
                let mut r = self.agent.post(&url).header(self.header, &auth);
                for (name, value) in extra {
                    r = r.header(*name, *value);
                }
                r.content_type("application/json").send(body.to_string())
            }
            None => self.agent.get(&url).header(self.header, &auth).call(),
        };
        let lost = |sent, e: &ureq::Error| Lost {
            sent,
            error: AppError::new(ErrorCode::NetworkFailed)
                .with_detail(self.key.hide(&e.to_string())),
        };
        let answer = answer.map_err(|e| lost(!never_sent(&e), &e))?;
        let status = answer.status().as_u16();
        let after = answer.headers().get("retry-after");
        let after = after.and_then(|v| v.to_str().ok()?.trim().parse().ok());
        let text = answer
            .into_body()
            .into_with_config()
            .limit(MAX_ANSWER)
            .read_to_string()
            .map_err(|e| lost(true, &e))?;
        let text = self.key.hide(&text);
        let body = serde_json::from_str(&text).unwrap_or(Value::Null);
        Ok((status, body, Duration::from_secs(after.unwrap_or(1))))
    }

    /// 요금이 없는 요청. 너무 잦다고 하면(429) 서비스가 말한 만큼 쉬고 두 번 더 해 본다.
    pub fn free(&self, path: &str, body: Option<&Value>) -> Result<Value> {
        let mut left = 2;
        loop {
            match self.call(path, body, &[]) {
                Ok((200..=299, v, _)) => return Ok(v),
                Ok((429, _, after)) if left > 0 && after <= MAX_REST => {
                    left -= 1;
                    std::thread::sleep(after);
                }
                Ok((status, v, _)) => return Err(refused(status, &v)),
                Err(lost) => return Err(lost.error),
            }
        }
    }

    /// 요금이 드는 요청. 결과를 세 가지로 나눈다.
    pub fn paid(
        &self,
        path: &str,
        body: &Value,
        extra: &[(&str, &str)],
    ) -> std::result::Result<Value, SubmitError> {
        match self.call(path, Some(body), extra) {
            Ok((200..=299, v, _)) => Ok(v),
            Ok((status @ 429, v, _)) => Err(SubmitError::NotSent(refused(status, &v))),
            // 시간 초과(408)와 충돌(409)은 앞의 요청이 접수되었을 수 있다.
            Ok((status @ (400..=407 | 410..=499), v, _)) => {
                Err(SubmitError::Rejected(refused(status, &v)))
            }
            Ok((status, v, _)) => Err(SubmitError::Unknown(refused(status, &v))),
            Err(Lost { sent: false, error }) => Err(SubmitError::NotSent(error)),
            Err(Lost { error, .. }) => Err(SubmitError::Unknown(error)),
        }
    }
}

/// 연결하기 전에 실패했다.
fn never_sent(e: &ureq::Error) -> bool {
    use ureq::{Error, Timeout};
    match e {
        Error::HostNotFound
        | Error::ConnectionFailed
        | Error::Timeout(Timeout::Resolve | Timeout::Connect) => true,
        Error::Io(e) => e.kind() == std::io::ErrorKind::ConnectionRefused,
        _ => false,
    }
}

fn refused(status: u16, body: &Value) -> AppError {
    let said = [&body["error"]["message"], &body["error"], &body["detail"]];
    let said = said.iter().find_map(|v| v.as_str()).unwrap_or_default();
    let said: String = said.chars().take(300).collect();
    let code = match status {
        401 | 403 => ErrorCode::KeyRefused,
        402 => ErrorCode::BalanceLow,
        _ => ErrorCode::ServiceRefused,
    };
    AppError::new(code).with_detail(format!("{status} {said}").trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::Server;
    use serde_json::json;
    use std::sync::atomic::{AtomicU32, Ordering};

    const KEY: &str = "test-key-0123456789";

    fn api(url: &str) -> Api {
        Api::new(url, "Authorization", "Bearer ", Secret::new(KEY).unwrap())
    }

    #[test]
    fn answers_are_sorted_by_whether_money_may_have_been_spent() {
        let of = |status: u16| {
            let s = Server::start(move |_| Some((status, b"{}".to_vec())));
            api(&s.url).paid("/make", &json!({}), &[])
        };
        assert!(of(202).is_ok());
        for status in [400, 401, 402, 422] {
            assert!(
                matches!(of(status), Err(SubmitError::Rejected(_))),
                "{status}"
            );
        }
        for status in [302, 408, 409, 500, 502, 504] {
            assert!(
                matches!(of(status), Err(SubmitError::Unknown(_))),
                "{status}"
            );
        }
        assert!(matches!(of(429), Err(SubmitError::NotSent(_))));

        let silent = Server::start(|_| None);
        let r = api(&silent.url).paid("/make", &json!({}), &[]);
        assert!(matches!(r, Err(SubmitError::Unknown(_))));
        assert_eq!(silent.count("POST /make"), 1, "스스로 다시 보내지 않는다");
        // 아무도 듣지 않는 포트.
        let r = api("http://127.0.0.1:1").paid("/make", &json!({}), &[]);
        assert!(matches!(r, Err(SubmitError::NotSent(_))), "{r:?}");
    }

    #[test]
    fn tc_m18_06_key_is_sent_only_as_a_header_and_hidden_everywhere_else() {
        let echo = Server::start(|r| {
            let said = json!({ "error": { "message": format!("bad key: {}", r.head) } });
            Some((401, said.to_string().into_bytes()))
        });
        let api = api(&echo.url);
        let e = api.free("/balance", None).unwrap_err();
        assert_eq!(e.code, ErrorCode::KeyRefused);
        assert!(!format!("{e:?}").contains(KEY), "{e:?}");
        assert!(!format!("{:?}", api.key).contains(KEY));
        let seen = &echo.seen()[0];
        assert!(seen.head.contains(&format!("Bearer {KEY}")));
        assert!(!seen.line.contains(KEY) && !seen.body.contains(KEY));
        for bad in ["", "짧음", "has space inside", "줄\n바꿈12345"] {
            assert!(Secret::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn key_is_kept_in_windows_credentials() {
        // 사용자의 키를 건드리지 않도록 다른 이름을 쓴다.
        let entry = keyring::Entry::new("Asset Studio 시험", "unit-test").unwrap();
        entry.set_password(KEY).unwrap();
        assert_eq!(entry.get_password().unwrap(), KEY);
        entry.delete_credential().unwrap();
        let gone = store_failed(entry.get_password().unwrap_err());
        assert_eq!(gone.code, ErrorCode::KeyMissing);
    }

    #[test]
    fn free_questions_wait_when_the_service_is_busy_but_paid_ones_do_not() {
        let turn = AtomicU32::new(0);
        let s = Server::start(move |_| match turn.fetch_add(1, Ordering::SeqCst) {
            1 => Some((200, b"{}".to_vec())),
            _ => Some((429, b"{}".to_vec())),
        });
        assert!(api(&s.url).free("/task", None).is_ok());
        assert_eq!(s.count("GET /task"), 2);
        assert!(api(&s.url).paid("/make", &json!({}), &[]).is_err());
        assert_eq!(s.count("POST /make"), 1);
    }

    #[test]
    fn dollars_become_whole_micros() {
        assert_eq!(micros(0.05), Some(50_000));
        assert_eq!(micros(0.00793), Some(7_930));
        assert_eq!(micros(0.000_000_4), Some(1));
        assert_eq!(micros(0.0), Some(0));
        assert_eq!(micros(-1.0), None);
        assert_eq!(micros(f64::NAN), None);
    }
}
