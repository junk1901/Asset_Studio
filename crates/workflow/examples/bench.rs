//! 한 크기의 이미지 100장을 가져오기부터 내보내기까지 처리해 시간과 최대 메모리를 잰다 (TC-M24-09).
//! 사용법: `cargo run --release -p studio-workflow --example bench -- 512`

use std::{fmt::Display, fs, process::Command, sync::Arc, sync::mpsc, time::Instant};

use rayon::prelude::*;
use studio_core::{
    AppError, AssetFilter, Category, Decision, DecisionRequest, ErrorCode, ExportRequest,
    ExportUsage, ImportOptions, JobState, Recipe, Result, SourceInfo, SourceOrigin, StylePreset,
};
use studio_processing::{Rgba, RgbaImage, encode_png};
use studio_storage::{asset, preset, project};
use studio_workflow::{
    Library, export,
    jobs::{JobSpec, Jobs},
    review, serve,
};

const COUNT: u32 = 100;

fn failed(e: impl Display) -> AppError {
    AppError::new(ErrorCode::Internal).with_detail(e)
}

/// 투명한 배경에 음영과 잡티가 있는 타원. 단색 그림은 PNG가 너무 작아 실제보다 빠르게 나온다.
fn picture(size: u32, seed: u32) -> RgbaImage {
    let half = size as f32 / 2.0;
    RgbaImage::from_fn(size, size, |x, y| {
        let (dx, dy) = ((x as f32 - half) / half, (y as f32 - half) / half);
        if dx * dx * 2.0 + dy * dy > 0.9 {
            return Rgba([0; 4]);
        }
        let noise = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ seed) % 12;
        let shade = |base: f32| ((base + dx * 60.0 - dy * 40.0) as u32 + noise) as u8;
        Rgba([
            shade(150.0),
            shade(110.0 + seed as f32 / 2.0),
            shade(90.0),
            255,
        ])
    })
}

fn main() -> Result<()> {
    let size: u32 = std::env::args()
        .nth(1)
        .ok_or_else(|| failed("크기를 적어 주세요"))?
        .parse()
        .map_err(failed)?;
    let dir = tempfile::tempdir()?;
    // 그림을 만드느라 쓴 메모리가 최댓값이 되지 않도록 네 장씩만 만든다.
    let painters = rayon::ThreadPoolBuilder::new().num_threads(4).build()?;
    let paths = painters.install(|| {
        (0..COUNT)
            .into_par_iter()
            .map(|i| {
                let path = dir.path().join(format!("{i:03}.png"));
                fs::write(&path, encode_png(&picture(size, i))?)?;
                Ok(path)
            })
            .collect::<Result<Vec<_>>>()
    })?;

    let lib = Arc::new(Library::create(&dir.path().join("lib"))?);
    let (events, finished) = mpsc::channel();
    let jobs = Jobs::start(lib.clone(), move |e| {
        if matches!(e.state, JobState::Succeeded | JobState::Failed) {
            let _ = events.send(e.state);
        }
    })?;
    let run = |spec: &JobSpec| -> Result<()> {
        jobs.submit(spec)?;
        match finished.recv().map_err(failed)? {
            JobState::Succeeded => Ok(()),
            state => Err(failed(format!("작업이 {state:?}로 끝났습니다"))),
        }
    };
    let project = lib.write(|tx| {
        let p = project::create(tx, "성능", "")?;
        let preset = preset::save(tx, "128px", &StylePreset::default())?;
        project::set_preset(tx, &p.id, Some(&preset.id))?;
        Ok((p.id, Recipe::from_preset(&preset.id, &preset.spec)))
    })?;
    let (project_id, recipe) = project;
    let filter = AssetFilter {
        project_id: Some(project_id.clone()),
        ..Default::default()
    };
    let latest = || -> Result<Vec<String>> {
        let page = lib.read(|c| asset::list(c, &filter, None, COUNT))?;
        Ok(page.rows.into_iter().map(|r| r.revision_id).collect())
    };

    let mut steps = Vec::new();
    let mut time = |name: &str, step: &mut dyn FnMut() -> Result<()>| {
        let start = Instant::now();
        let result = step();
        steps.push(format!("{name} {:.2}초", start.elapsed().as_secs_f64()));
        result
    };
    time("가져오기", &mut || {
        run(&JobSpec::Import {
            units: paths.iter().cloned().map(Into::into).collect(),
            options: ImportOptions {
                project_id: project_id.clone(),
                category: Category::Character,
                source: SourceInfo {
                    origin: SourceOrigin::SelfMade,
                    url: None,
                    creator: Some("성능 측정".into()),
                    tool: None,
                    tool_version: None,
                },
                keep_unreadable: false,
            },
            ffmpeg: None,
        })
    })?;
    let originals = latest()?;
    time("썸네일", &mut || {
        for id in &originals {
            serve::image(&lib, &format!("/{id}/256"))?;
        }
        Ok(())
    })?;
    time("변환", &mut || {
        run(&JobSpec::pipeline(
            &lib,
            &project_id,
            &originals,
            recipe.clone(),
        )?)
    })?;
    let results = latest()?;
    time("승인", &mut || {
        for id in &results {
            review::decide(
                &lib,
                &DecisionRequest {
                    revision_id: id.clone(),
                    project_id: project_id.clone(),
                    decision: Decision::Approved,
                    note: String::new(),
                    waived_rules: vec![],
                },
            )?;
        }
        Ok(())
    })?;
    let out = dir.path().join("out");
    fs::create_dir(&out)?;
    time("내보내기", &mut || {
        let request = ExportRequest {
            project_id: project_id.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        let plan = export::plan(&lib, &request)?;
        run(&JobSpec::Export {
            request,
            plan_hash: plan.plan_hash,
            overwrite: false,
        })
    })?;

    // 최대 메모리는 Windows가 프로세스마다 기록한 값을 읽는다.
    let query = format!("(Get-Process -Id {}).PeakWorkingSet64", std::process::id());
    let peak = Command::new("powershell")
        .args(["-NoProfile", "-Command", &query])
        .output()?;
    let peak: u64 = String::from_utf8_lossy(&peak.stdout)
        .trim()
        .parse()
        .map_err(failed)?;
    println!(
        "{size}px {COUNT}장: {}, 최대 메모리 {}MB",
        steps.join(", "),
        peak / 1024 / 1024
    );
    Ok(())
}
