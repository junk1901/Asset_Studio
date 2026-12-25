//! 시험할 때 외부 프로그램 대신 쓰는 실행 파일. Aseprite처럼 답하고, 일부러 멈추거나 자식을 만든다.

use std::{
    env, fs,
    os::windows::fs::OpenOptionsExt,
    process::{Command, exit},
    thread::sleep,
    time::Duration,
};

const LONG: Duration = Duration::from_secs(60);

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let after = |name: &str| args.iter().skip_while(|a| *a != name).nth(1);
    match args.first().map(String::as_str) {
        Some("--version") => println!("Aseprite 1.3.0-시험"),
        // 받은 그림과 상관없이 정해진 시트를 만든다.
        Some("-b") => {
            let sheet = include_bytes!("../../../tests/fixtures/bundle/hero.png");
            let data = include_bytes!("../../../tests/fixtures/bundle/hero.json");
            fs::write(after("--sheet").expect("--sheet"), sheet).expect("시트");
            fs::write(after("--data").expect("--data"), data).expect("정보");
        }
        // 자식과 손자를 만들고 기다린다. 손자는 파일을 혼자 잡고 있어 살아 있는지 알 수 있다.
        Some("family") => {
            let deeper = if args.len() > 1 { "hold" } else { "family" };
            let me = env::current_exe().expect("경로");
            let mut child = Command::new(me).args([deeper, "1"]).spawn().expect("자식");
            child.wait().expect("기다리기");
        }
        Some("hold") => {
            let mut open = fs::OpenOptions::new();
            let _file = open
                .create(true)
                .truncate(true)
                .write(true)
                .share_mode(0)
                .open("held")
                .expect("파일");
            sleep(LONG);
        }
        Some("loud") => {
            println!("{}", "가".repeat(3_000_000));
            eprintln!("{}", "나".repeat(3_000_000));
        }
        Some("fail") => {
            eprintln!("까닭: {}", args[1..].join("|"));
            exit(3);
        }
        _ => exit(1),
    }
}
