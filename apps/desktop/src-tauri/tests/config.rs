//! TC-M24-04: 화면에 열어 준 권한이 늘어나지 않았는지 확인한다.

use serde_json::Value;

fn read(path: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn tc_m24_04_only_event_listening_is_allowed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(files, ["main.json"]);
    let capability = read("capabilities/main.json");
    assert_eq!(capability["windows"], serde_json::json!(["main"]));
    assert_eq!(capability.get("remote"), None);
    assert_eq!(
        capability["permissions"],
        serde_json::json!(["core:event:allow-listen", "core:event:allow-unlisten"])
    );
}

#[test]
fn tc_m24_04_page_can_only_load_its_own_content() {
    let conf = read("tauri.conf.json");
    let csp = conf["app"]["security"]["csp"].as_str().unwrap();
    let rules: Vec<_> = csp.split("; ").collect();
    assert!(rules.contains(&"default-src 'self'"));
    // `blob:`은 모델 안에 든 그림을 화면 코드가 꺼낼 때 쓴다. 바깥 주소가 아니다.
    assert!(rules.contains(
        &"img-src 'self' http://thumb.localhost http://preview.localhost http://model.localhost blob:"
    ));
    assert!(rules.contains(&"media-src http://sound.localhost"));
    assert!(rules.contains(&"connect-src ipc: http://ipc.localhost http://model.localhost blob:"));
    for word in ["unsafe", "*", "https:", "data:"] {
        assert!(!csp.contains(word), "{word}");
    }
    assert_ne!(conf["app"]["withGlobalTauri"], true);
}

/// Blender 스크립트는 앱에 섞지 않고 따로 둔 파일로 설치한다. 라이선스가 GPL이라고 적혀 있어야 한다.
#[test]
fn the_blender_script_is_installed_as_its_own_gpl_file() {
    let files = read("tauri.conf.json")["bundle"]["resources"].clone();
    let files = files.as_object().unwrap();
    assert_eq!(files.len(), 1);
    let (from, to) = files.iter().next().unwrap();
    assert_eq!(to, "blender/run.py");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(from);
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.starts_with("# SPDX-License-Identifier: GPL-3.0-or-later\n"));
}

/// 등록한 명령과 화면의 호출 함수(`call<T>("이름")`)가 서로 빠짐없이 맞는지 본다.
#[test]
fn every_command_has_one_typed_caller() {
    let names = |text: &str, start: &str, end: &str| {
        let body = text
            .split_once(start)
            .unwrap()
            .1
            .split_once(end)
            .unwrap()
            .0
            .to_owned();
        let mut names: Vec<_> = body
            .split(|c: char| !(c.is_ascii_lowercase() || c == '_' || c == ':'))
            .filter_map(|w| w.strip_prefix("commands::").map(str::to_owned))
            .collect();
        names.sort();
        names
    };
    let registered = names(include_str!("../src/main.rs"), "generate_handler![", "]");
    let ui = include_str!("../../src/ipc.ts");
    let mut called: Vec<_> = ui
        .split(">(\"")
        .skip(1)
        .map(|s| s.split_once('"').unwrap().0.to_owned())
        .filter(|name| !name.contains('-')) // 이벤트 이름
        .collect();
    called.sort();
    assert!(!registered.is_empty());
    assert_eq!(registered, called);
}
