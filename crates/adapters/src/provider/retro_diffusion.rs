//! Retro Diffusion API v2. 2026-12-25의 공식 문서를 따랐다.
//! <https://github.com/Retro-Diffusion/api-examples>

use serde_json::{Value, json};
use studio_core::{AppError, ErrorCode, GeneratePrice, GenerateRequest, Result};

use super::{
    Api, Made, Permit, Progress, Provider, Secret, SubmitError, check, micros, picture, task_id,
    unreadable,
};

pub const BASE: &str = "https://api.retrodiffusion.ai/v2";

pub struct RetroDiffusion(Api);

pub fn connect(base: &str, key: Secret) -> RetroDiffusion {
    RetroDiffusion(Api::new(base, "X-RD-Token", "", key))
}

fn body(request: &GenerateRequest) -> Value {
    let mut body = json!({
        "prompt": request.prompt,
        "prompt_style": request.style,
        "width": request.width,
        "height": request.height,
        "num_images": 1,
        "remove_bg": request.transparent,
    });
    if let Some(seed) = request.seed {
        body["seed"] = seed.into();
    }
    body
}

impl Provider for RetroDiffusion {
    fn price(&self, request: &GenerateRequest) -> Result<GeneratePrice> {
        check(request, (12, 512))?;
        let mut body = body(request);
        body["check_cost"] = true.into();
        let v = self.0.free("/inferences", Some(&body))?;
        let cost = v["balance_cost"].as_f64().and_then(micros);
        Ok(GeneratePrice {
            micros: cost.ok_or_else(|| unreadable("비용"))?,
            balance: v["remaining_balance"].as_f64().and_then(micros),
            free_left: None,
            guessed: false,
        })
    }

    fn submit(
        &self,
        permit: Permit,
        request: &GenerateRequest,
    ) -> std::result::Result<String, SubmitError> {
        let once = [("Idempotency-Key", permit.key.as_str())];
        let v = self.0.paid("/inferences", &body(request), &once)?;
        task_id(&v["task_id"])
    }

    fn poll(&self, id: &str) -> Result<Progress> {
        let v = self.0.free(&format!("/inferences/tasks/{id}"), None)?;
        let result = &v["result"];
        match v["status"].as_str() {
            Some("pending" | "running") => Ok(Progress::Waiting),
            Some("succeeded") => Ok(Progress::Done(Made {
                image: picture(&result["base64_images"][0])?,
                micros: result["balance_cost"].as_f64().and_then(micros),
                model: result["model"].as_str().unwrap_or("unknown").to_owned(),
            })),
            Some("failed") => {
                let said = v["error"]["message"].as_str().unwrap_or_default();
                Ok(Progress::Failed(
                    AppError::new(ErrorCode::ServiceRefused).with_detail(said),
                ))
            }
            _ => Err(unreadable("진행 상태")),
        }
    }

    fn repeatable(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::Server;
    use studio_core::Service;

    fn request() -> GenerateRequest {
        GenerateRequest {
            service: Service::RetroDiffusion,
            style: "rd_lite__default".into(),
            prompt: "corgi".into(),
            width: 64,
            height: 48,
            transparent: true,
            seed: Some(7),
        }
    }

    fn at(answer: &'static str) -> (Server, RetroDiffusion) {
        let s = Server::start(move |_| Some((200, answer.into())));
        let rd = connect(&s.url, Secret::new("rdpk-test-0123").unwrap());
        (s, rd)
    }

    #[test]
    fn price_is_asked_without_making_anything() {
        // 공식 문서의 예시 응답.
        let (s, rd) = at(
            r#"{"created_at":1,"balance_cost":0.36,"model":"check_cost","base64_images":[],"remaining_balance":100.75}"#,
        );
        let price = rd.price(&request()).unwrap();
        assert_eq!((price.micros, price.balance), (360_000, Some(100_750_000)));
        let seen = &s.seen()[0];
        assert_eq!(seen.line, "POST /inferences");
        assert!(
            seen.head
                .to_lowercase()
                .contains("x-rd-token: rdpk-test-0123")
        );
        let sent: Value = serde_json::from_str(&seen.body).unwrap();
        assert_eq!(
            sent,
            json!({"prompt": "corgi", "prompt_style": "rd_lite__default", "width": 64,
                "height": 48, "num_images": 1, "remove_bg": true, "seed": 7, "check_cost": true})
        );
    }

    #[test]
    fn bad_requests_do_not_leave_this_pc() {
        let (s, rd) = at("{}");
        for bad in [
            GenerateRequest {
                width: 11,
                ..request()
            },
            GenerateRequest {
                height: 513,
                ..request()
            },
            GenerateRequest {
                prompt: " ".into(),
                ..request()
            },
        ] {
            assert_eq!(rd.price(&bad).unwrap_err().code, ErrorCode::InvalidInput);
        }
        assert!(s.seen().is_empty());
    }

    #[test]
    fn paid_request_carries_its_own_name_and_no_dry_run_flag() {
        let (s, rd) =
            at(r#"{"status":"accepted","task_id":"8d24e990-a","request_id":"8d24e990-a"}"#);
        let permit = Permit { key: "k-1".into() };
        assert_eq!(rd.submit(permit, &request()).unwrap(), "8d24e990-a");
        let seen = &s.seen()[0];
        assert!(seen.head.to_lowercase().contains("idempotency-key: k-1"));
        assert!(!seen.body.contains("check_cost"));
        // 접수 번호로 다른 주소를 부르게 할 수 없다.
        let (_s, rd) = at(r#"{"task_id":"../credits"}"#);
        let r = rd.submit(Permit { key: "k-2".into() }, &request());
        assert!(matches!(r, Err(SubmitError::Unknown(_))));
    }

    #[test]
    fn every_kind_of_progress_is_understood() {
        let poll = |answer| at(answer).1.poll("t1");
        assert!(matches!(
            poll(r#"{"status":"pending"}"#),
            Ok(Progress::Waiting)
        ));
        let done = poll(
            r#"{"status":"succeeded","result":{"balance_cost":0.058,"base64_images":["iVBORw0KGgo="],"model":"rd_plus","remaining_balance":100.75}}"#,
        );
        let Ok(Progress::Done(made)) = done else {
            panic!("{done:?}")
        };
        assert_eq!(made.image, b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            (made.micros, made.model.as_str()),
            (Some(58_000), "rd_plus")
        );
        let failed = poll(r#"{"status":"failed","error":{"code":"x","message":"blocked"}}"#);
        assert!(
            matches!(failed, Ok(Progress::Failed(e)) if e.detail.as_deref() == Some("blocked"))
        );
        assert!(poll(r#"{"status":"succeeded","result":{"base64_images":[]}}"#).is_err());
        assert!(poll("<html>").is_err());
    }
}
