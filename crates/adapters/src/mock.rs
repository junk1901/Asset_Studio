//! 시험에서 쓰는 서버. 이 PC에서만 열리고, 받은 요청을 모두 기억한다.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone)]
pub struct Request {
    /// 첫 줄의 앞부분. 예: `GET /balance`
    pub line: String,
    pub head: String,
    pub body: String,
}

pub struct Server {
    pub url: String,
    seen: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    /// `answer`가 `None`이면 요청을 받고 대답 없이 끊는다.
    pub fn start(answer: impl Fn(&Request) -> Option<(u16, Vec<u8>)> + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::<Mutex<Vec<Request>>>::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let Some(request) = read(&mut stream) else {
                    continue;
                };
                log.lock().unwrap().push(request.clone());
                if let Some((status, body)) = answer(&request) {
                    let n = body.len();
                    let head = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                }
            }
        });
        Self { url, seen }
    }

    pub fn seen(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }

    /// 첫 줄이 이렇게 시작하는 요청의 수.
    pub fn count(&self, line: &str) -> usize {
        self.seen()
            .iter()
            .filter(|r| r.line.starts_with(line))
            .count()
    }
}

fn read(stream: &mut TcpStream) -> Option<Request> {
    let (mut all, mut part) = (vec![], [0; 4096]);
    loop {
        let text = String::from_utf8_lossy(&all).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head.lines().find_map(|l| {
                let (name, value) = l.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())?
            });
            if body.len() >= length.unwrap_or(0) {
                let line = head.lines().next()?.rsplit_once(' ')?.0;
                return Some(Request {
                    line: line.to_owned(),
                    head: head.to_owned(),
                    body: body.to_owned(),
                });
            }
        }
        match stream.read(&mut part) {
            Ok(n) if n > 0 => all.extend_from_slice(&part[..n]),
            _ => return None,
        }
    }
}
