//! 3D 모델을 검사하고 표준 좌표의 GLB로 맞춘다.

use std::{
    fs,
    path::{Component, Path},
    sync::{Mutex, PoisonError},
};

use studio_adapters::{
    blender::{self, Blender, Made},
    tool,
};
use studio_core::{
    AppError, ErrorCode, Finding, MediaKind, ModelInfo, ModelNormalize, Recipe, Result, Revision,
    Severity, ToolKind, new_id, recipe::Op,
};
use studio_processing::{Limits, links, mesh};
use studio_storage::{Library, Source, asset, preset, project, revision};

use crate::{
    Item,
    bundle::linked,
    pipeline::check_failed,
    scheduler::Amounts,
    sheet::{stem, store},
};

/// 동작의 길이가 이보다 다르면 알린다.
const SLACK_MS: u32 = 20;

/// Blender가 쓰는 메모리. 삼각형 98만 개인 19MB FBX에서 약 600MB를 썼다. 한 번에 하나만 실행한다.
pub fn need(lib: &Library, revision_id: &str) -> Amounts {
    let size = lib
        .read(|c| revision::get(c, revision_id))
        .map_or(0, |r| r.size);
    Amounts {
        gpu: 1,
        ..Amounts::memory((512 << 20) + size * 32)
    }
}

/// 모델을 표준 좌표로 맞춘 GLB를 새 리비전으로 만든다. GLB가 아니면 먼저 Blender로 바꾼다.
pub fn normalize(
    lib: &Library,
    revision_id: &str,
    options: &ModelNormalize,
    blender: Option<&Blender>,
    item: &Item,
) -> Result<String> {
    let mut options = options.clone();
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let bytes = lib.read_blob(&from.hash)?;
    let (glb, file_name) = match blender {
        // GLB는 다시 저장하지 않고 자리만 옮긴다. VRM처럼 Blender가 모르는 정보도 남는다.
        None => {
            let glb = mesh::normalize(&bytes, &options)?.ok_or_else(|| {
                AppError::new(ErrorCode::InvalidInput).with_detail("이미 표준 좌표에 맞습니다")
            })?;
            (glb, from.file_name.clone())
        }
        Some(blender) => {
            options.blender = Some(tool::probe(ToolKind::Blender, &blender.exe)?);
            let made = through(lib, &from, &bytes, blender, item)?.glb;
            let glb = mesh::normalize(&made, &options)?.unwrap_or(made);
            (glb, format!("{}.glb", stem(&from.file_name)))
        }
    };
    item.cancel.check()?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    let media = asset::MediaMeta {
        kind: MediaKind::Model,
        width: None,
        height: None,
        meta: serde_json::json!({ "schema_version": 1, "model": model }),
    };
    let recipe = Recipe::single("normalize", Op::ModelNormalize(options), None);
    // 모델은 화면을 열 때와 승인할 때 검사한다.
    let sources = [Source::Bytes(&glb)];
    store(
        lib,
        (&sources, &["glb"]),
        &media,
        &[],
        item,
        |tx, files, node_run_id| {
            let new = revision::NewDerived {
                asset_id: &from.asset_id,
                parent_id: Some(&from.id),
                inputs: &[&from.id],
                recipe: &recipe,
                node_run_id,
                file_name: &file_name,
                hash: &files[0].hash,
                sheet: None,
                mask: None,
            };
            revision::insert_derived(tx, &new)
        },
    )
}

/// 함께 보관한 파일까지 작업 폴더에 펼쳐 Blender로 바꾼다.
fn through(
    lib: &Library,
    from: &Revision,
    bytes: &[u8],
    blender: &Blender,
    item: &Item,
) -> Result<Made> {
    let mut files = vec![(from.file_name.clone(), bytes.to_vec())];
    for (name, hash) in lib.read(|c| revision::sidecars(c, &from.id))? {
        files.push((name, lib.read_blob(&hash)?));
    }
    for (name, bytes) in &files {
        let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
        if let Some(away) = links::on_network(&ext.to_lowercase(), bytes) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
                "다른 컴퓨터의 파일을 가리켜 열지 않았습니다: {away}"
            )));
        }
    }
    let dir = lib.root().join("work").join(new_id());
    let made = lay_out(&dir.join("in"), &files).and_then(|()| {
        let input = format!("in/{}", from.file_name);
        let max = Limits::default().max_file_bytes;
        blender::to_glb(blender, &dir, &input, max, &item.cancel)
    });
    let _ = fs::remove_dir_all(&dir);
    made
}

fn lay_out(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<()> {
    for (name, bytes) in files {
        let inside = |c| matches!(c, Component::Normal(_));
        if !Path::new(name).components().all(inside) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(name));
        }
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap_or(dir))?;
        fs::write(path, bytes)?;
    }
    Ok(())
}

/// 형식을 바꾸면서 달라진 것. 정점은 형식마다 세는 법이 달라 견주지 않는다.
fn changed(from: &ModelInfo, to: &ModelInfo) -> Option<Finding> {
    let mut said = vec![];
    let mut note = |what: &str, a: u32, b: u32| {
        if a != b {
            said.push(format!("{what} {a} → {b}"));
        }
    };
    note("삼각형", from.triangles, to.triangles);
    note(
        "재질",
        from.materials.len() as u32,
        to.materials.len() as u32,
    );
    note("뼈", from.bones, to.bones);
    note("동작", from.clips.len() as u32, to.clips.len() as u32);
    // 쓰지 않는 그림은 빠지기도 하므로 모두 사라졌을 때만 알린다.
    if to.textures == 0 {
        note("그림", from.textures, 0);
    }
    let long = |m: &ModelInfo| m.clips.iter().map(|c| c.duration_ms).max().unwrap_or(0);
    if long(from).abs_diff(long(to)) > SLACK_MS {
        note("가장 긴 동작(밀리초)", long(from), long(to));
    }
    (!said.is_empty()).then(|| Finding {
        rule_id: "model.changed".into(),
        rule_version: 1,
        severity: Severity::Warn,
        message: format!("원본과 수가 다릅니다: {}", said.join(", ")),
        evidence: serde_json::json!({ "changed": said }),
    })
}

/// 원본과 함께 보관한 파일로 모양을 검사하고, 프로젝트의 규격과 대조한다. 검사하지 못하면 통과로 보지
/// 않고 오류로 남긴다.
pub fn check(lib: &Library, revision_id: &str, project_id: &str) -> Result<Vec<Finding>> {
    // 큰 모델은 파일의 열 배쯤 되는 메모리를 쓴다. 화면을 빨리 넘겨도 한 번에 하나만 검사한다.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);

    let (model, from, category, with, limit) = lib.read(|c| {
        let model = revision::get(c, revision_id)?;
        let from = model.parent_id.as_ref().map(|id| revision::get(c, id));
        let from = from.transpose()?.and_then(|r| r.model);
        let limit = match project::get(c, project_id)?.preset_revision_id {
            Some(id) => preset::get(c, &id)?.spec.max_triangles,
            None => None,
        };
        let (_, category) = asset::label(c, &model.asset_id)?;
        let with = revision::sidecars(c, revision_id)?;
        Ok((model, from, category, with, limit))
    })?;
    let beside = |link: &str| {
        let names = with.iter().map(|(name, _)| name.as_str());
        let at = linked(&model.file_name, link, names)?;
        lib.read_blob(&with[at].1).ok()
    };
    let bytes = lib.read_blob(&model.hash)?;
    let mut found = mesh::validate(&model.format, &bytes, &beside, category, limit)
        .unwrap_or_else(|e| vec![check_failed(&e)]);
    let both = from.zip(model.model);
    found.extend(both.and_then(|(from, to)| changed(&from, &to)));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bundle, import::import_file, jobs::JobSpec, review, testing::Env};
    use std::path::PathBuf;
    use studio_core::{
        Category, Decision, DecisionRequest, ImportOptions, RevisionState, SourceOrigin, ToolInfo,
        recipe::UpAxis,
    };

    const KEEP: ModelNormalize = ModelNormalize {
        scale: 1.0,
        up: UpAxis::Y,
        turn: 0,
        center: true,
        blender: None,
    };

    fn robot(name: &str) -> Vec<u8> {
        fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn blender(env: &Env) -> Blender {
        let bin = env.dir.path().join("bin");
        studio_adapters::blender::fake(&crate::testing::fake_tool(), &bin)
    }

    /// 여러 파일로 된 모델을 ZIP으로 묶어 가져온다.
    fn bring(env: &Env, files: &[(&str, &[u8])]) -> Revision {
        let zip = env.file("묶음.zip", &bundle::tests::zip(files));
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Character,
            source: Env::source(SourceOrigin::SelfMade),
            keep_unreadable: false,
        };
        let unit = bundle::scan(vec![zip]).remove(0);
        let done = import_file(&env.lib, &unit, &options, None, &Item::default()).unwrap();
        let id = done.asset_id.unwrap();
        env.lib.read(|c| revision::list(c, &id)).unwrap().remove(0)
    }

    fn get(env: &Env, id: &str) -> Revision {
        env.lib.read(|c| revision::get(c, id)).unwrap()
    }

    fn work_is_empty(env: &Env) -> bool {
        let work = env.lib.root().join("work");
        fs::read_dir(work).map_or(true, |d| d.count() == 0)
    }

    #[test]
    fn tc_m07_03_a_glb_is_fitted_without_blender_and_the_original_stays() {
        let env = Env::new();
        let (_, first) = env.import(
            "robot.glb",
            &robot("robot.glb"),
            Env::source(SourceOrigin::SelfMade),
        );
        let to = ModelNormalize { scale: 0.5, ..KEEP };
        let id = normalize(&env.lib, &first, &to, None, &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(
            (made.format.as_str(), made.file_name.as_str(), made.state),
            ("glb", "robot.glb", RevisionState::InReview)
        );
        assert_eq!(made.parent_id.as_ref(), Some(&first));
        assert_eq!(made.recipe.unwrap().nodes[0].op, Op::ModelNormalize(to));
        let size = made.model.unwrap().size.unwrap();
        assert!((size[1] - 0.85).abs() < 1e-3, "{size:?}");
        assert_eq!(get(&env, &first).state, RevisionState::Draft);

        // 이미 맞는 것은 똑같은 결과를 하나 더 만들지 않는다.
        let e = normalize(&env.lib, &first, &KEEP, None, &env.item()).unwrap_err();
        assert!(e.detail.unwrap().contains("이미"));

        let r = DecisionRequest {
            revision_id: id.clone(),
            project_id: env.project.clone(),
            decision: Decision::Approved,
            note: String::new(),
            waived_rules: vec![],
        };
        assert_eq!(
            review::decide(&env.lib, &r).unwrap().state,
            RevisionState::Approved
        );
    }

    #[test]
    fn tc_m10_01_other_formats_become_glb_through_blender() {
        let env = Env::new();
        let from = bring(
            &env,
            &[
                ("가/robot.fbx", &robot("robot.fbx")),
                ("가/robot.png", &robot("robot.png")),
            ],
        );
        let blender = blender(&env);
        let id = normalize(&env.lib, &from.id, &KEEP, Some(&blender), &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(
            (made.format.as_str(), &*made.file_name),
            ("glb", "robot.glb")
        );
        let Op::ModelNormalize(op) = &made.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        assert_eq!(op.blender.as_deref(), Some("5.2.6 LTS"));
        assert_eq!(check(&env.lib, &id, &env.project).unwrap(), []);
        assert!(work_is_empty(&env));
    }

    #[test]
    fn what_blender_lost_is_reported() {
        let env = Env::new();
        // 시험용 프로그램은 언제나 뼈와 동작이 있는 로봇을 준다.
        let from = bring(&env, &[("robot.obj", &robot("robot.obj"))]);
        let id = normalize(&env.lib, &from.id, &KEEP, Some(&blender(&env)), &env.item()).unwrap();
        let found = check(&env.lib, &id, &env.project).unwrap();
        let found = found.iter().find(|f| f.rule_id == "model.changed").unwrap();
        assert_eq!(found.severity, Severity::Warn);
        assert!(found.message.contains("뼈 0 → 2"), "{}", found.message);
        assert!(!found.message.contains("삼각형"), "{}", found.message);
    }

    #[test]
    fn a_model_pointing_at_another_computer_is_not_opened() {
        let env = Env::new();
        let mtl = b"newmtl a\nmap_Kd \\\\srv\\a.png\n";
        let obj = b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        let from = bring(&env, &[("a.obj", obj), ("a.mtl", mtl)]);
        let e = normalize(&env.lib, &from.id, &KEEP, Some(&blender(&env)), &env.item());
        let e = e.unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert!(e.detail.unwrap().contains(r"\\srv\a.png"));
        assert!(work_is_empty(&env));
    }

    #[test]
    fn blender_is_needed_only_for_what_is_not_glb() {
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, glb) = env.import("robot.glb", &robot("robot.glb"), mine());
        let (_, fbx) = env.import("robot.fbx", &robot("robot.fbx"), mine());
        let (_, picture) = env.import("검.png", &Env::picture(1), mine());
        let script = PathBuf::from("run.py");
        let gone = || ToolInfo {
            kind: ToolKind::Blender,
            path: None,
            version: None,
            problem: Some(ErrorCode::ToolMissing.into()),
        };
        let spec = |id: &str| JobSpec::model(&env.lib, &env.project, id, KEEP, gone, &script);
        assert!(spec(&glb).is_ok());
        assert_eq!(spec(&fbx).unwrap_err().code, ErrorCode::ToolMissing);
        assert_eq!(spec(&picture).unwrap_err().code, ErrorCode::InvalidInput);
    }

    /// 같은 로봇의 네 형식을 실제 Blender로 바꾼다. 실행: `STUDIO_BLENDER`에 blender.exe의 경로를 적고
    /// `cargo test -p studio-workflow real_blender -- --ignored`.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m07_01_real_blender_reads_and_writes_the_same_robot() {
        let exe = std::env::var_os("STUDIO_BLENDER").expect("STUDIO_BLENDER가 필요합니다");
        let blender = Blender {
            exe: exe.into(),
            script: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/blender/run.py"),
        };
        let with = [
            ("robot.gltf", &["robot.bin", "robot.png"][..]),
            ("robot.fbx", &["robot.png"]),
            ("robot-text.fbx", &["그림/robot.png"]),
            ("robot.obj", &["robot.mtl", "robot.png"]),
        ];
        for (name, with) in with {
            let env = Env::new();
            let names = std::iter::once(&name).chain(with);
            let files: Vec<_> = names
                .map(|n| {
                    let mut bytes = robot(n.trim_start_matches("그림/"));
                    if name == "robot-text.fbx" && *n == name {
                        let text = String::from_utf8(bytes).unwrap();
                        let link = "RelativeFilename: \"";
                        bytes = text.replace(link, &format!("{link}그림\\")).into();
                    }
                    (format!("한글 폴더/{n}"), bytes)
                })
                .collect();
            let files: Vec<_> = files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
            let from = bring(&env, &files);
            let was = from.model.clone().unwrap();

            // Blender가 센 것과 앱이 센 것.
            let bytes = env.lib.read_blob(&from.hash).unwrap();
            let seen = through(&env.lib, &from, &bytes, &blender, &Item::default())
                .unwrap()
                .seen;
            assert_eq!(
                (
                    seen.meshes,
                    seen.vertices,
                    seen.faces,
                    seen.triangles,
                    seen.bones
                ),
                (
                    was.meshes,
                    was.vertices,
                    was.faces,
                    was.triangles,
                    was.bones
                ),
                "{name}"
            );
            let sorted = |mut names: Vec<String>| {
                names.sort();
                names
            };
            assert_eq!(seen.materials, sorted(was.materials.clone()), "{name}");
            let clips = was.clips.iter().map(|c| c.name.clone()).collect();
            assert_eq!(seen.clips, sorted(clips), "{name}");

            // 바꾼 뒤에도 크기, 동작의 길이, 그림이 그대로다.
            let id = normalize(&env.lib, &from.id, &KEEP, Some(&blender), &env.item()).unwrap();
            let now = get(&env, &id).model.unwrap();
            let size = now.size.unwrap().map(|v| (v * 1e4).round() / 1e4);
            assert_eq!((size, now.textures), ([1.0, 1.7, 1.0], 1), "{name}");
            assert_eq!(check(&env.lib, &id, &env.project).unwrap(), [], "{name}");
        }
    }
}
