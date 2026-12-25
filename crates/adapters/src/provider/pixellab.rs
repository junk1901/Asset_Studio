//! PixelLab API v2의 Pixflux. 2026-12-25의 공식 문서를 따랐다.
//! <https://www.pixellab.ai/llms.txt>

use std::time::Duration;

use serde_json::{Value, json};
use studio_core::{AppError, ErrorCode, GeneratePrice, GenerateRequest, Result};

use super::{
    Api, Made, Permit, Progress, Provider, Secret, SubmitError, check, micros, picture, task_id,
    unreadable,
};

pub const BASE: &str = "https://api.pixellab.ai/v2";
const ANY_VIEW: &str = "any";
const VIEWS: [&str; 4] = [ANY_VIEW, "side", "low top-down", "high top-down"];

/// 견적을 물어볼 방법이 없다. 가격표(128: 0.0085, 320: 0.0101, 400: 0.0132달러)에 투명 배경의 추가
/// 요금이 다 나와 있지 않아 넉넉하게 올려 잡았다. (넓이, 100만분의 1달러)
const PRICES: [(u32, u64); 3] = [
    (128 * 128, 10_000),
    (320 * 320, 15_000),
    (400 * 400, 20_000),
];

pub struct PixelLab(Api);

pub fn connect(base: &str, key: Secret) -> PixelLab {
    PixelLab(Api::new(base, "Authorization", "Bearer ", key))
}

fn body(request: &GenerateRequest) -> Value {
    let mut body = json!({
        "description": request.prompt,
        "image_size": { "width": request.width, "height": request.height },
        "no_background": request.transparent,
    });
    if request.style != ANY_VIEW {
        body["view"] = request.style.as_str().into();
    }
    if let Some(seed) = request.seed {
        body["seed"] = seed.into();
    }
    body
}

impl Provider for PixelLab {
    fn price(&self, request: &GenerateRequest) -> Result<GeneratePrice> {
        check(request, (16, 400))?;
        let bad = |why| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
        let area = request.width * request.height;
        if area < 32 * 32 {
            return bad("넓이가 32 × 32보다 작으면 만들 수 없습니다");
        }
        if !VIEWS.contains(&request.style.as_str()) {
            return bad("고를 수 없는 시점입니다");
        }
        let v = self.0.free("/balance", None)?;
        let price = PRICES.iter().find(|(most, _)| area <= *most);
        Ok(GeneratePrice {
            micros: price.ok_or(ErrorCode::InvalidInput)?.1,
            balance: v["credits"]["usd"].as_f64().and_then(micros),
            free_left: v["subscription"]["generations"].as_f64().map(|n| n as u32),
            guessed: true,
        })
    }

    fn submit(
        &self,
        _: Permit,
        request: &GenerateRequest,
    ) -> std::result::Result<String, SubmitError> {
        let v = self
            .0
            .paid("/create-image-pixflux-background", &body(request), &[])?;
        task_id(&v["background_job_id"])
    }

    fn poll(&self, id: &str) -> Result<Progress> {
        let v = self.0.free(&format!("/background-jobs/{id}"), None)?;
        let last = &v["last_response"];
        match v["status"].as_str() {
            Some("processing") => Ok(Progress::Waiting),
            Some("completed") => {
                let usage = [&v["usage"], &last["usage"]];
                let spent = usage.iter().find_map(|u| match u["type"].as_str()? {
                    "usd" => u["usd"].as_f64().and_then(micros),
                    // 무료나 구독 횟수로 냈으면 돈은 나가지 않았다.
                    "generations" => Some(0),
                    _ => None,
                });
                Ok(Progress::Done(Made {
                    image: picture(&last["image"]["base64"])?,
                    micros: spent,
                    model: "pixflux".into(),
                }))
            }
            Some("failed") => {
                let said = [&last["error"], &last["detail"]];
                let said = said.iter().find_map(|v| v.as_str()).unwrap_or_default();
                Ok(Progress::Failed(
                    AppError::new(ErrorCode::ServiceRefused).with_detail(said),
                ))
            }
            _ => Err(unreadable("진행 상태")),
        }
    }

    /// 문서가 5~10초마다 물어보라고 한다.
    fn pause(&self) -> Duration {
        Duration::from_secs(5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::Server;
    use studio_core::Service;

    fn request() -> GenerateRequest {
        GenerateRequest {
            service: Service::PixelLab,
            style: "side".into(),
            prompt: "knight".into(),
            width: 64,
            height: 64,
            transparent: true,
            seed: None,
        }
    }

    fn at(answer: &'static str) -> (Server, PixelLab) {
        let s = Server::start(move |_| Some((200, answer.into())));
        let lab = connect(&s.url, Secret::new("test-key-0123").unwrap());
        (s, lab)
    }

    #[test]
    fn price_is_a_guess_that_covers_the_published_table() {
        let (s, lab) =
            at(r#"{"credits":{"type":"usd","usd":10.5},"subscription":{"generations":3}}"#);
        let price = |side| {
            let r = GenerateRequest {
                width: side,
                height: side,
                ..request()
            };
            lab.price(&r).unwrap()
        };
        for (side, published) in [(64, 8_400), (128, 8_480), (320, 10_100), (400, 13_200)] {
            assert!(price(side).micros > published, "{side}");
        }
        assert!(price(64).guessed);
        assert_eq!(price(64).balance, Some(10_500_000));
        assert_eq!(price(64).free_left, Some(3));
        assert!(s.seen().iter().all(|r| r.line == "GET /balance"));
        assert!(s.seen()[0].head.contains("Bearer test-key-0123"));
    }

    #[test]
    fn bad_requests_do_not_leave_this_pc() {
        let (s, lab) = at("{}");
        for bad in [
            GenerateRequest {
                width: 401,
                ..request()
            },
            GenerateRequest {
                width: 16,
                height: 16,
                ..request()
            },
            GenerateRequest {
                style: "rd_lite__default".into(),
                ..request()
            },
        ] {
            assert_eq!(lab.price(&bad).unwrap_err().code, ErrorCode::InvalidInput);
        }
        assert!(s.seen().is_empty());
    }

    #[test]
    fn request_and_answers_follow_the_documents() {
        let (s, lab) = at(
            r#"{"background_job_id":"123e4567-e89b","status":"processing","usage":{"type":"usd","usd":0.0}}"#,
        );
        let permit = || Permit { key: "k".into() };
        assert_eq!(lab.submit(permit(), &request()).unwrap(), "123e4567-e89b");
        let any = GenerateRequest {
            style: ANY_VIEW.into(),
            seed: Some(3),
            ..request()
        };
        lab.submit(permit(), &any).unwrap();
        let sent = |i: usize| serde_json::from_str::<Value>(&s.seen()[i].body).unwrap();
        assert_eq!(s.seen()[0].line, "POST /create-image-pixflux-background");
        let size = json!({"width": 64, "height": 64});
        assert_eq!(
            sent(0),
            json!({"description": "knight", "image_size": size, "no_background": true, "view": "side"})
        );
        assert_eq!(
            sent(1),
            json!({"description": "knight", "image_size": size, "no_background": true, "seed": 3})
        );

        let poll = |answer| at(answer).1.poll("t1");
        assert!(matches!(
            poll(r#"{"id":"t1","status":"processing","last_response":{"queue_position":2}}"#),
            Ok(Progress::Waiting)
        ));
        let spent = |answer| match poll(answer) {
            Ok(Progress::Done(made)) => made.micros,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            spent(
                r#"{"status":"completed","usage":{"type":"usd","usd":0.0084},"last_response":{"image":{"type":"base64","base64":"data:image/png;base64,iVBORw0KGgo="}}}"#
            ),
            Some(8_400)
        );
        assert_eq!(
            spent(
                r#"{"status":"completed","usage":{"type":"generations","generations":1},"last_response":{"image":{"base64":"iVBORw0KGgo="}}}"#
            ),
            Some(0)
        );
        let failed = poll(r#"{"status":"failed","last_response":{"detail":"no"}}"#);
        assert!(matches!(failed, Ok(Progress::Failed(_))));
        // 중복 방지를 약속하지 않으므로, 접수되었는지 모르면 다시 보내지 않는다.
        assert!(!lab.repeatable());
    }
}
