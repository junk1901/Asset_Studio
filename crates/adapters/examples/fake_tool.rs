//! 시험할 때 외부 프로그램 대신 쓰는 실행 파일. Aseprite, FFmpeg, Blender처럼 답하고, 일부러 멈추거나 자식을 만든다.

use std::{
    env, fs,
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    process::{Command, exit},
    thread::sleep,
    time::Duration,
};

use flate2::{Compression, Crc, read::ZlibDecoder, write::ZlibEncoder};
use serde_json::Value;

const LONG: Duration = Duration::from_secs(60);

/// 가장자리가 투명하고 가운데가 번호마다 다른 색인 PNG.
fn picture(w: u32, h: u32, i: u8, deep: bool) -> Vec<u8> {
    let mut rows = vec![];
    for y in 0..h {
        rows.push(0);
        for x in 0..w {
            let edge = x < w / 4 || x >= w - w / 4 || y < h / 8 || y >= h - h / 8;
            let color = if edge {
                [0; 4]
            } else {
                [250 - i * 12, 60, i * 12, 255]
            };
            // 16비트면 아래 자리에 7을 넣어, 8비트로 줄었는지 알 수 있게 한다.
            for v in color {
                rows.push(v);
                rows.extend(deep.then_some(if v == 255 { v } else { 7 }));
            }
        }
    }
    let mut zip = ZlibEncoder::new(vec![], Compression::fast());
    zip.write_all(&rows).expect("압축");
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [
        &w.to_be_bytes()[..],
        &h.to_be_bytes(),
        &[if deep { 16 } else { 8 }, 6, 0, 0, 0],
    ]
    .concat();
    for (kind, data) in [
        ("IHDR", head),
        ("IDAT", zip.finish().expect("압축")),
        ("IEND", vec![]),
    ] {
        let part = [kind.as_bytes(), &data].concat();
        let mut crc = Crc::new();
        crc.update(&part);
        png.extend((data.len() as u32).to_be_bytes());
        png.extend(part);
        png.extend(crc.sum().to_be_bytes());
    }
    png
}

/// 시험 영상의 끝에 따로 넣어 둔 그림들. 진짜 영상은 풀 수 없으므로 이것을 대신 쓴다.
fn frames(video: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mark = b"studio-frames";
    let at = video.windows(mark.len()).position(|w| w == mark)? + mark.len();
    let mut all = vec![];
    ZlibDecoder::new(&video[at..]).read_to_end(&mut all).ok()?;
    Some(
        all.chunks(b"P6\n128 128\n255\n".len() + 128 * 128 * 3)
            .map(<[u8]>::to_vec)
            .collect(),
    )
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let after = |name: &str| args.iter().skip_while(|a| *a != name).nth(1);
    match args.first().map(String::as_str) {
        // Blender의 이름으로 놓으면 Blender인 척한다. 폴더 이름이 `5.3`이면 시험하지 않은 버전이다.
        Some("--version") => {
            let me = env::current_exe().expect("경로");
            let is = |word: &str| me.to_string_lossy().contains(word);
            match (is("blender.exe"), is(r"5.3\")) {
                (true, true) => println!("Blender 5.3.1\n\tbuild date: 2026-12-01"),
                (true, false) => println!("Blender 5.2.6 LTS\n\tbuild date: 2026-12-15"),
                _ => println!("Aseprite 1.3.0-시험"),
            }
        }
        // 받은 모델과 상관없이 정해진 GLB를 만든다. 모델에 든 낱말을 보고 실패하기도 한다.
        Some("-b") if args[1] == "--factory-startup" => {
            let job = fs::read(after("--").expect("--")).expect("job.json");
            let job: Value = serde_json::from_slice(&job).expect("job.json");
            let value = |key: &str| job[key].as_str().expect("값");
            let input = fs::read(value("input")).expect("입력");
            let has = |word: &str| input.windows(word.len()).any(|w| w == word.as_bytes());
            if has("broken") {
                fs::write("result.json", r#"{"error":"까닭"}"#).expect("결과");
                exit(1);
            }
            if has("silent") {
                return;
            }
            if value("kind") == "render_views" {
                let number = |key: &str| job[key].as_u64().expect("값") as u32;
                let [w, h, times] = ["width", "height", "supersample"].map(number);
                let many = |key: &str| job[key].as_array().expect("목록").len();
                let count = many("azimuths_deg") * many("times_s");
                fs::create_dir_all(value("output")).expect("폴더");
                let deep = matches!(value("look"), "depth" | "normal");
                for i in 0..count - usize::from(has("missing")) {
                    let png = picture(w * times, h * times, (i % 20) as u8, deep);
                    fs::write(format!("{}/{i:04}.png", value("output")), png).expect("그림");
                    if has("slow") && i == 0 {
                        sleep(Duration::from_millis(300));
                    }
                }
                // 1m를 크게 그리라고 하면 위쪽이 그림 밖으로 나간 척한다.
                let over = job["pixels_per_meter"].as_f64().expect("값") > 100.0;
                let top = if over { -4.5 } else { 1.0 };
                let bounds = vec![[1.0, top, f64::from(w) - 1.0, f64::from(h) - 1.0]; count];
                let moved = if job["loop_s"].is_null() { 0.0 } else { 1.3 };
                let depth = (value("look") != "color").then_some([-0.5, 0.5]);
                let done = serde_json::json!({ "bounds": bounds, "moved_m": [0.0, moved], "depth_m": depth });
                fs::write("result.json", done.to_string()).expect("결과");
            } else {
                let glb = include_bytes!("../../../tests/fixtures/model/robot.glb");
                fs::write(value("output"), glb).expect("GLB");
                let seen = r#"{"seen":{"meshes":2,"vertices":16,"faces":12,"triangles":24,"materials":["나무","몸"],"bones":2,"clips":["idle","walk"]}}"#;
                fs::write("result.json", seen).expect("결과");
            }
        }
        // 받은 그림과 상관없이 정해진 시트를 만든다.
        Some("-b") => {
            let sheet = include_bytes!("../../../tests/fixtures/bundle/hero.png");
            let data = include_bytes!("../../../tests/fixtures/bundle/hero.json");
            fs::write(after("--sheet").expect("--sheet"), sheet).expect("시트");
            fs::write(after("--data").expect("--data"), data).expect("정보");
        }
        Some("-version") => println!(
            "ffmpeg version 9.1-시험 Copyright (c)\nconfiguration: --enable-gpl --enable-version3"
        ),
        // 이름에 `lgpl`이 든 것은 Vorbis를 만들 수 없는 빌드인 척한다.
        Some("-hide_banner") => {
            let me = env::current_exe().expect("경로");
            if !me.to_string_lossy().contains("lgpl") {
                println!(" A....D libvorbis            libvorbis (codec vorbis)");
            }
        }
        // ffprobe와 ffmpeg. 받은 파일에 든 낱말을 보고 답을 바꾼다.
        Some("-v" | "-nostdin") => {
            let input = after("-i").expect("-i");
            let bytes = fs::read(input.trim_start_matches("file:")).expect("입력");
            let has = |word: &str| bytes.windows(word.len()).any(|w| w == word.as_bytes());
            if has("broken") {
                eprintln!("{input}: Invalid data found when processing input");
                exit(1);
            }
            if let Some(frames) = frames(&bytes) {
                if args[0] == "-v" {
                    println!(
                        r#"{{"streams":[{{"width":128,"height":128,"avg_frame_rate":"24/1"}}],"format":{{"duration":"{}"}}}}"#,
                        frames.len() as f64 / 24.0
                    );
                    return;
                }
                let filter = after("-vf").expect("-vf");
                let picked =
                    |i: usize| !filter.contains("select") || filter.contains(&format!("eq(n,{i})"));
                let kept = frames.iter().enumerate().filter(|(i, _)| picked(*i));
                let out: Vec<u8> = kept.flat_map(|(_, f)| f.clone()).collect();
                fs::write(args.last().expect("출력"), out).expect("결과");
                return;
            }
            if args[0] == "-v" {
                let (codec, tag) = match (bytes.starts_with(b"OggS"), has("drms")) {
                    (true, _) => ("vorbis", ""),
                    (_, true) => ("aac", "drms"),
                    _ => ("pcm_s16le", ""),
                };
                let duration = if has("SHORT") { "0.300000" } else { "0.500000" };
                println!(
                    r#"{{"streams":[{{"codec_name":"{codec}","codec_tag_string":"{tag}","sample_rate":"22050","channels":1}}],"format":{{"duration":"{duration}"}}}}"#
                );
                return;
            }
            if has("hang") {
                let me = env::current_exe().expect("경로");
                let mut child = Command::new(me).args(["hold", "1"]).spawn().expect("자식");
                child.wait().expect("기다리기");
            }
            let mut ogg = include_bytes!("../../../tests/fixtures/audio/tone.ogg").to_vec();
            if has("cut") {
                ogg.extend(b"SHORT");
            }
            fs::write(args.last().expect("출력"), ogg).expect("결과");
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
