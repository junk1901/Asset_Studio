//! 3D 모델을 검사하고, 표준 좌표의 GLB로 맞추고, 방향마다 그린다.

use std::{
    collections::HashMap,
    fs,
    path::{Component, Path},
    sync::{Mutex, PoisonError},
};

use studio_adapters::{
    blender::{self, Blender, Drawn, Made, View},
    tool,
};
use studio_core::{
    AppError, Cancel, Category, Clip, ErrorCode, Finding, MediaKind, ModelInfo, ModelNormalize,
    ModelRender, Recipe, RenderLook, Result, Revision, Severity, SheetTag, ToolKind, new_id,
    recipe::Op,
};
use studio_processing::{
    Limits,
    atlas::{self, Frame},
    decode, links, mesh, run_recipe,
};
use studio_storage::{Library, Source, asset, preset, project, revision};

use crate::{
    Item,
    bundle::linked,
    generate::title,
    pipeline::{self, check_failed},
    scheduler::Amounts,
    sheet::{self, stem, store},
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

/// 방향과 프레임마다 그리는 데 더 드는 메모리. 크게 그린 한 장과, 줄인 그림과 시트를 함께 펴 놓는다.
pub fn picture_need(recipe: &Recipe) -> u64 {
    let Some(Op::ModelRender(r)) = recipe.nodes.first().map(|n| &n.op) else {
        return 0;
    };
    let dots = u64::from(r.width) * u64::from(r.height);
    let big = dots * u64::from(r.supersample).pow(2);
    // 참고 그림은 줄이지 않고, 정확한 값을 담은 시트를 하나 더 만든다.
    let kept = match r.look {
        RenderLook::Color => dots * 8,
        _ => big * 16,
    };
    // Blender는 색을 소수로 다뤄 한 픽셀에 16바이트를 쓴다.
    big * 32 + kept * (r.directions.len() * r.times_s().len()) as u64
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

/// 모델을 맞추고 이어서 그린다(파이프라인 F). 맞춘 GLB도 리비전으로 남는다. 같은 모델에서 다른 동작을
/// 그릴 때나 그리다 실패해 다시 할 때는 먼저 맞춰 둔 것을 쓴다.
pub fn fit_and_render(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    fit: &ModelNormalize,
    recipe: &Recipe,
    blender: &Blender,
    item: &Item,
) -> Result<String> {
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let same = |r: &Revision| {
        let op = r.recipe.as_ref().and_then(|r| Some(&r.nodes.first()?.op));
        // 어느 버전의 Blender로 바꿨는지는 따지지 않는다.
        let made = matches!(op, Some(Op::ModelNormalize(o))
            if ModelNormalize { blender: None, ..o.clone() } == *fit);
        made && r.parent_id.as_ref() == Some(&from.id)
    };
    let made = lib.read(|c| revision::list(c, &from.asset_id))?;
    let model = match made.into_iter().find(same) {
        Some(r) => r.id,
        None => {
            let first = Item {
                more: true,
                ..item.clone()
            };
            let blender = (from.format != "glb").then_some(blender);
            normalize(lib, revision_id, fit, blender, &first)?
        }
    };
    let mut recipe = recipe.clone();
    if let Some(Op::ModelRender(ModelRender {
        clip: Some(clip), ..
    })) = recipe.nodes.first_mut().map(|n| &mut n.op)
    {
        let info = lib.read(|c| revision::get(c, &model))?.model;
        let clips = info.map(|m| m.clips).unwrap_or_default();
        let (index, found) = same_clip(&clips, clip.index, &clip.name).ok_or_else(|| {
            AppError::new(ErrorCode::NoAnimation).with_detail(format!(
                "GLB로 맞춘 모델에서 동작 '{}'을 찾지 못했습니다. 맞춘 모델을 열어 동작을 골라 주세요",
                clip.name
            ))
        })?;
        clip.index = index;
        clip.seconds = f64::from(found.duration_ms) / 1000.0;
    }
    render(lib, project_id, &model, &recipe, blender, item)
}

/// 형식을 바꾸면 동작의 차례가 달라지기도 해서 이름으로 찾는다. 하나뿐이면 이름이 달라도 그것이다.
fn same_clip<'a>(clips: &'a [Clip], index: u32, name: &str) -> Option<(u32, &'a Clip)> {
    let all = || (0..).zip(clips);
    all()
        .find(|(i, c)| *i == index && c.name == name)
        .or_else(|| all().find(|(_, c)| c.name == name))
        .or_else(|| all().next().filter(|_| clips.len() == 1))
}

fn through(
    lib: &Library,
    from: &Revision,
    bytes: &[u8],
    blender: &Blender,
    item: &Item,
) -> Result<Made> {
    let model = (from.file_name.clone(), bytes.to_vec());
    let max = Limits::default().max_file_bytes;
    with_files(lib, from, model, item, |dir, input, cancel| {
        blender::to_glb(blender, dir, input, max, cancel)
    })
}

/// 모델을 규격의 방향마다 그려, 한 줄에 한 방향씩 놓은 시트를 새 에셋으로 만든다. 동작이면 줄마다 프레임을
/// 차례로 놓는다. `recipe`의 첫 처리가 그리기이고, 나머지는 그린 그림을 도트로 줄이는 처리다.
pub fn render(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    recipe: &Recipe,
    blender: &Blender,
    item: &Item,
) -> Result<String> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    let mut recipe = recipe.clone();
    let mut rest = recipe.clone();
    rest.nodes.remove(0);
    if let Some(next) = rest.nodes.first_mut() {
        next.inputs = recipe.nodes[0].inputs.clone();
    }
    let Op::ModelRender(mut spec) = recipe.nodes[0].op.clone() else {
        return Err(bad("그리는 처리로 시작하지 않습니다"));
    };
    spec.blender = Some(tool::probe(ToolKind::Blender, &blender.exe)?);

    let from = lib.read(|c| revision::get(c, revision_id))?;
    let clip = spec.clip.as_ref().map(|c| c.index);
    let glb = mesh::only_clip(&lib.read_blob(&from.hash)?, clip)?;
    // VRM도 내용은 GLB다. Blender는 이름을 보고 형식을 정한다.
    let model = (format!("{}.glb", stem(&from.file_name)), glb);
    let limits = Limits::default();
    let count = (spec.directions.len() * spec.times_s().len()) as u32;
    let tell = |made| {
        if let Some(report) = &item.report {
            report(made, count);
        }
    };
    let Drawn {
        views,
        moved_m,
        depth_m,
    } = with_files(lib, &from, model, item, |dir, input, cancel| {
        let max = limits.max_file_bytes;
        blender::render(blender, dir, input, &spec, max, cancel, &tell)
    })?;

    if let Some(clip) = spec.clip.as_mut().filter(|c| c.looped) {
        clip.moved_m = Some(moved_m);
    }
    spec.depth_m = depth_m.filter(|_| spec.look == RenderLook::Depth);
    recipe.nodes[0].op = Op::ModelRender(spec.clone());
    let preset_id = recipe.preset_revision_id.as_deref();
    let preset_id = preset_id.ok_or_else(|| bad("규격이 없습니다"))?;
    let preset = lib.read(|c| preset::get(c, preset_id))?.spec;
    let mut palettes = HashMap::new();
    for id in recipe.palettes() {
        palettes.insert(id.to_owned(), pipeline::load_palette(lib, id)?);
    }
    let want = (
        spec.width * spec.supersample,
        spec.height * spec.supersample,
    );
    // `Armature|walk`처럼 뼈대의 이름이 앞에 붙은 동작이 많다.
    let action = spec.clip.as_ref().map(|c| {
        let name = c.name.rsplit('|').next().unwrap_or_default();
        title(name, "동작")
    });
    let times = spec.times_s();
    let duration_ms = match times.get(1) {
        Some(step) => (step * 1000.0).round() as u32,
        None => 1000 / preset.animation.fps,
    };
    let reference = spec.look != RenderLook::Color;
    let (still, what) = match spec.look {
        RenderLook::Color => ("still", None),
        RenderLook::Clay => ("clay", Some("점토")),
        RenderLook::Depth => ("depth", Some("깊이")),
        RenderLook::Normal => ("normal", Some("표면 방향")),
    };
    let still = action.as_deref().unwrap_or(still);
    let tags: Vec<_> = (0..)
        .step_by(times.len())
        .zip(&spec.directions)
        .map(|(from, direction)| SheetTag {
            name: format!("{still}_{}", direction.as_str()),
            from,
            to: from + times.len() as u32 - 1,
        })
        .collect();
    let mut frames = vec![];
    for (i, view) in views.iter().enumerate() {
        item.cancel.check()?;
        let image = decode(&view.png, &limits)?.image;
        if image.dimensions() != want {
            return Err(AppError::new(ErrorCode::ToolFailed)
                .with_detail("Blender가 만든 그림의 크기가 다릅니다"));
        }
        let tag = &tags[i / times.len()].name;
        frames.push(Frame {
            image: match reference {
                true => image,
                false => run_recipe(&rest, &image, &palettes, &item.cancel)?,
            },
            name: match times.len() {
                1 => tag.clone(),
                n => format!("{tag}_{:02}", i % n),
            },
            duration_ms,
        });
    }
    let mut findings = vec![];
    if !reference {
        let images: Vec<_> = frames.iter().map(|f| &f.image).collect();
        findings = pipeline::check_frames(lib, &images, preset_id)?;
    }
    findings.extend(clipped(&spec, &views, preset.pixel_size));
    let layout = sheet::regular(frames.len() as u32, &tags);
    let (image, meta) = atlas::pack(&frames, &tags, &layout)?;
    // 깊이와 표면 방향은 8비트로 줄이면 층이 진다.
    let exact = matches!(spec.look, RenderLook::Depth | RenderLook::Normal).then(|| {
        let pictures: Vec<_> = views.iter().map(|v| v.png.as_slice()).collect();
        atlas::exact(&pictures, &meta)
    });
    let exact = exact.transpose()?;
    let what = action.as_deref().or(what);
    let what = what.map(|a| format!("{a} ")).unwrap_or_default();
    let made = sheet::Made {
        image: &image,
        exact,
        sheet: Some(&meta),
        mask: None,
        file_name: &format!("{} {what}{}방향.png", stem(&from.file_name), tags.len()),
    };
    let from = (&[revision_id][..], &recipe);
    let category = reference.then_some(Category::Reference);
    sheet::save_as_asset(lib, project_id, category, from, &made, &findings, item)
}

/// 그림 밖으로 나간 모양. 자동으로 줄이면 캐릭터끼리 크기가 달라지므로, 얼마나 모자라는지만 알린다.
fn clipped(spec: &ModelRender, views: &[View], dot: u32) -> Option<Finding> {
    let (w, h) = (f64::from(spec.width), f64::from(spec.height));
    let over = |b: &[f64; 4]| [-b[0], -b[1], b[2] - w, b[3] - h];
    let most = views
        .iter()
        .map(|v| over(&v.bounds))
        .fold([0.0; 4], |a, b| {
            std::array::from_fn(|i| f64::max(a[i], b[i]))
        });
    // 도트 반 개보다 작으면 잘려도 보이지 않는다.
    let short = most.map(|v| if v > 0.5 { v.ceil() as u32 * dot } else { 0 });
    let said: Vec<_> = ["왼쪽", "위", "오른쪽", "아래"]
        .iter()
        .zip(short)
        .filter(|(_, n)| *n > 0)
        .map(|(side, n)| format!("{side} {n}픽셀"))
        .collect();
    // 발 자리는 그대로 두고 줄이므로, 발 자리에서 그림 끝까지에 들어갈 만큼이면 된다.
    let [x, y] = spec.anchor;
    let fits = [x, y, w - x, h - y]
        .iter()
        .zip(most)
        .map(|(room, over)| room / (room + over))
        .fold(1.0, f64::min);
    let fits = (spec.pixels_per_meter * f64::from(dot) * fits).floor();
    (!said.is_empty()).then(|| Finding {
        rule_id: "render.clipped".into(),
        rule_version: 1,
        severity: Severity::Error,
        message: format!(
            "모델이 그림 밖으로 나갑니다: {}. 규격의 자세한 설정에서 1m의 픽셀 수를 {fits} 이하로 줄여 다시 그려 주세요",
            said.join(", ")
        ),
        evidence: serde_json::json!({ "short": short }),
    })
}

/// 함께 보관한 파일까지 작업 폴더에 펼쳐 놓고 `work`에 폴더와 모델의 이름을 준다. 끝나면 지운다.
fn with_files<T>(
    lib: &Library,
    from: &Revision,
    model: (String, Vec<u8>),
    item: &Item,
    work: impl FnOnce(&Path, &str, &Cancel) -> Result<T>,
) -> Result<T> {
    let mut files = vec![model];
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
    let made = lay_out(&dir.join("in"), &files)
        .and_then(|()| work(&dir, &format!("in/{}", files[0].0), &item.cancel));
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
    use crate::{
        bundle, export,
        import::import_file,
        jobs::{JobSpec, Jobs},
        license, review,
        testing::Env,
    };
    use std::{path::PathBuf, sync::mpsc, time::Duration};
    use studio_core::{
        Canvas, Category, ClipChoice, Decision, DecisionRequest, Direction, ExportItemRequest,
        ExportRequest, ExportUsage, ImportOptions, JobItem, JobOutput, JobState, NodeState,
        Projection, RenderChoice, RevisionState, SourceInfo, SourceOrigin, StylePreset, ToolInfo,
        recipe::UpAxis,
    };

    use studio_storage::rusqlite::Connection;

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

    /// 지금 프로젝트의 규격으로 그린 시트.
    fn draw(env: &Env, id: &str, blender: &Blender) -> Revision {
        draw_clip(env, id, None, blender)
    }

    fn draw_clip(env: &Env, id: &str, clip: Option<ClipChoice>, blender: &Blender) -> Revision {
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let spec = JobSpec::render(
            &env.lib,
            &env.project,
            id,
            RenderChoice {
                clip,
                ..Default::default()
            },
            tool,
            &blender.script,
        )
        .unwrap();
        let JobSpec::Render { recipe, .. } = spec else {
            panic!("다른 작업이다");
        };
        let made = render(&env.lib, &env.project, id, &recipe, blender, &env.item()).unwrap();
        get(env, &made)
    }

    fn found(env: &Env, r: &Revision) -> Vec<Finding> {
        env.lib.read(|c| revision::findings(c, &r.id)).unwrap()
    }

    fn change_preset(env: &Env, change: impl FnOnce(&mut StylePreset)) {
        let mut spec = env.use_preset().spec;
        change(&mut spec);
        env.lib
            .write(|tx| {
                let p = preset::save(tx, "바꾼 규격", &spec)?;
                project::set_preset(tx, &env.project, Some(&p.id))
            })
            .unwrap();
    }

    #[test]
    fn tc_m10_02_a_model_becomes_a_sheet_with_one_row_per_direction() {
        let env = Env::new();
        env.use_preset();
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        let made = draw(&env, &model, &blender(&env));
        assert_ne!(made.asset_id, asset, "모델과 따로 승인하고 내보낸다");
        assert_eq!(made.file_name, "로봇 8방향.png");
        let opened = env.lib.read(|c| asset::detail(c, &made.asset_id)).unwrap();
        assert_eq!(opened.row.name, "로봇 8방향");
        assert_eq!((made.width, made.height), (Some(128), Some(128 * 8)));
        let (frames, meta) = sheet::load(&env.lib, &made.id).unwrap();
        let names: Vec<_> = meta.unwrap().tags.into_iter().map(|t| t.name).collect();
        assert_eq!(
            (names[0].as_str(), names[2].as_str()),
            ("still_S", "still_E")
        );
        assert!(frames.iter().all(|f| f.duration_ms == 83));
        assert_eq!(found(&env, &made), []);
        assert!(work_is_empty(&env));

        // 무엇으로 어떻게 그렸는지 남는다. (TC-M10-03)
        let recipe = made.recipe.unwrap();
        let Op::ModelRender(r) = &recipe.nodes[0].op else {
            panic!("다른 처리다");
        };
        assert_eq!(r.blender.as_deref(), Some("5.2.6 LTS"));
        assert_eq!((r.elevation_deg, r.anchor), (35.264, [64.0, 116.0]));
        assert_eq!(
            (r.engine.as_str(), r.light.as_str()),
            ("eevee", "top_left_soft")
        );
    }

    #[test]
    fn a_motion_becomes_a_sheet_with_directions_down_and_frames_across() {
        let env = Env::new();
        env.use_preset();
        let mine = Env::source(SourceOrigin::SelfMade);
        // 다른 프로그램이 붙인 앞부분은 떼고, 파일 이름에 못 쓰는 글자는 뺀다.
        let model = renamed(&robot("robot.glb"), "Armature|wa/lk");
        let (_, model) = env.import("로봇.glb", &model, mine);
        let walk = |looped| Some(ClipChoice { clip: 1, looped });
        let made = draw_clip(&env, &model, walk(true), &blender(&env));
        assert_eq!(made.file_name, "로봇 wa lk 8방향.png");
        // 1.2초를 규격의 초당 12장으로 나누면 14장이다.
        assert_eq!((made.width, made.height), (Some(128 * 14), Some(128 * 8)));
        let (frames, meta) = sheet::load(&env.lib, &made.id).unwrap();
        let tags = meta.unwrap().tags;
        assert_eq!(
            (&*tags[2].name, tags[2].from, tags[2].to),
            ("wa lk_E", 28, 41)
        );
        assert_eq!(frames[29].name, "wa lk_E_01");
        assert!(frames.iter().all(|f| f.duration_ms == 86));

        // 옮겨 가는 만큼을 되돌린 거리가 남는다.
        let clip = |r: Revision| match r.recipe.unwrap().nodes.remove(0).op {
            Op::ModelRender(r) => r.clip.unwrap(),
            _ => panic!("다른 처리다"),
        };
        let kept = clip(made);
        assert_eq!((kept.index, &*kept.name), (1, "Armature|wa/lk"));
        assert_eq!((kept.frames, kept.moved_m), (14, Some([0.0, 1.3])));

        // 한 번만 하는 동작은 끝 자세까지 그리고, 옮겨 가도 그대로 둔다.
        let made = draw_clip(&env, &model, walk(false), &blender(&env));
        assert_eq!(made.width, Some(128 * 15));
        assert_eq!(clip(made).moved_m, None);
        assert!(work_is_empty(&env));
    }

    #[test]
    fn tc_m09_04_a_model_without_the_motion_stops_before_drawing() {
        let env = Env::new();
        env.use_preset();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, none) = env.import("표식.glb", &robot("marker.glb"), mine());
        let (_, two) = env.import("robot.glb", &robot("robot.glb"), mine());
        let tool = || ToolInfo {
            kind: ToolKind::Blender,
            path: Some("blender.exe".into()),
            version: None,
            problem: None,
        };
        let why = |id: &str, clip| {
            let how = RenderChoice {
                clip: Some(ClipChoice { clip, looped: true }),
                ..Default::default()
            };
            let script = Path::new("run.py");
            JobSpec::render(&env.lib, &env.project, id, how, tool(), script).unwrap_err()
        };
        assert_eq!(why(&none, 0).code, ErrorCode::NoAnimation);
        assert_eq!(why(&two, 2).code, ErrorCode::NoAnimation);
        // 다 그리고 나서 시트에 못 넣는 일이 없게 먼저 막는다.
        change_preset(&env, |p| {
            p.animation.fps = 120;
            p.canvas.width = 512;
        });
        assert_eq!(why(&two, 1).code, ErrorCode::LimitExceeded);
    }

    /// 빨리 끝나도록 작은 그림을 두 방향만 그리는 규격. 팔레트를 돌려준다.
    fn small(env: &Env) -> Option<String> {
        change_preset(env, |p| {
            p.canvas = Canvas {
                width: 32,
                height: 32,
            };
            (p.anchor.x, p.anchor.y) = (16, 29);
            p.directions.truncate(2);
        });
        env.lib
            .read(|c| {
                let id = project::get(c, &env.project)?.preset_revision_id;
                Ok(preset::get(c, &id.unwrap())?.spec.palette_revision_id)
            })
            .unwrap()
    }

    /// 화면에서 한 번 누른 것처럼, 모델을 맞추고 그리는 작업을 끝까지 돌린다.
    fn at_once(env: &Env, id: &str, fit: &ModelNormalize, clip: u32) -> JobItem {
        at_once_with(env, id, fit, clip, &blender(env))
    }

    fn at_once_with(
        env: &Env,
        id: &str,
        fit: &ModelNormalize,
        clip: u32,
        blender: &Blender,
    ) -> JobItem {
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let clip = Some(ClipChoice { clip, looped: true });
        let how = RenderChoice {
            clip,
            fit: Some(fit.clone()),
            ..Default::default()
        };
        let script = &blender.script;
        let spec = JobSpec::render(&env.lib, &env.project, id, how, tool, script);
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        let job = jobs.submit(&spec.unwrap()).unwrap();
        // 여러 Blender가 한꺼번에 켜지면 첫 소식까지 30초를 넘기도 한다.
        while rx.recv_timeout(Duration::from_secs(120)).unwrap().state == JobState::Running {}
        jobs.items(&job).unwrap().remove(0)
    }

    fn sheet_of(env: &Env, item: &JobItem) -> Revision {
        let Some(JobOutput::Revision { revision_id, .. }) = &item.output else {
            panic!("시트가 없다: {:?}", item.error);
        };
        get(env, revision_id)
    }

    /// 시트를 그리는 데 쓴 모델.
    fn model_of(env: &Env, sheet: &Revision) -> String {
        let sql = "SELECT input_revision_id FROM revision_input WHERE revision_id = ?1 LIMIT 1";
        let one = |c: &Connection| Ok(c.query_row(sql, [&sheet.id], |r| r.get(0))?);
        env.lib.read(one).unwrap()
    }

    /// 승인하고 내보낸다. 목록에 적힌 것과 폴더를 돌려준다.
    fn export_one(env: &Env, made: &Revision) -> (serde_json::Value, PathBuf) {
        let decision = DecisionRequest {
            revision_id: made.id.clone(),
            project_id: env.project.clone(),
            decision: Decision::Approved,
            note: String::new(),
            waived_rules: vec![],
        };
        review::decide(&env.lib, &decision).unwrap();
        let out = env.dir.path().join(new_id());
        fs::create_dir(&out).unwrap();
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            usage: ExportUsage::Commercial,
            items: vec![ExportItemRequest {
                revision_id: made.id.clone(),
                path: None,
            }],
        };
        let hash = export::plan(&env.lib, &request).unwrap().plan_hash;
        export::run(&env.lib, &request, &hash, false, &env.item()).unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/verify_export.py"
        );
        let python = std::process::Command::new("python")
            .args(["-I", script])
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            python.status.success(),
            "{}",
            String::from_utf8_lossy(&python.stdout)
        );
        let manifest = fs::read(out.join("asset-studio-manifest.json")).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        (manifest["items"][0].take(), out)
    }

    #[test]
    fn tc_m10_05_one_job_goes_from_a_model_to_files_for_the_game() {
        // Blender로 바꾸는 FBX, 자리만 옮기는 GLB.
        for name in ["robot.fbx", "robot.glb"] {
            let env = Env::new();
            let palette = small(&env).unwrap();
            let palette = get(&env, &palette).asset_id;
            let mine = || SourceInfo {
                creator: Some("나".into()),
                ..Env::source(SourceOrigin::SelfMade)
            };
            license::set_source(&env.lib, &palette, &mine()).unwrap();
            let (asset, from) = env.import(name, &robot(name), mine());
            let half = ModelNormalize { scale: 0.5, ..KEEP };
            let made = sheet_of(&env, &at_once(&env, &from, &half, 1));
            assert_eq!(made.file_name, "robot walk 2방향.png", "{name}");
            assert_eq!((made.width, made.height), (Some(32 * 14), Some(32 * 2)));

            // 단계마다 리비전이 남고, 시트는 맞춘 GLB에서 나왔다.
            let steps = env.lib.read(|c| revision::list(c, &asset)).unwrap();
            assert_eq!(steps.len(), 2, "{name}: 원본과 맞춘 GLB");
            let fitted = &steps[0];
            assert_eq!((&*fitted.file_name, &*fitted.format), ("robot.glb", "glb"));
            assert_eq!(fitted.parent_id.as_deref(), Some(&*from));
            let tall = fitted.model.as_ref().unwrap().size.unwrap()[1];
            assert!((tall - 0.85).abs() < 1e-6, "{tall}");
            assert_eq!(model_of(&env, &made), fitted.id);

            // 확인하고 승인하면 시트와 JSON과 목록이 나온다.
            let (item, out) = export_one(&env, &made);
            let read = |f: &str| fs::read(out.join(f)).unwrap();
            assert_eq!(read(item["path"].as_str().unwrap())[1..4], *b"PNG");
            let data = read(item["sheet"]["data"].as_str().unwrap());
            let data: serde_json::Value = serde_json::from_slice(&data).unwrap();
            assert_eq!(data["frames"].as_array().unwrap().len(), 14 * 2);
            assert_eq!(data["meta"]["frameTags"][0]["name"], "walk_S");
        }
    }

    #[test]
    fn the_next_motion_reuses_the_fitted_model() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, from) = env.import("robot.fbx", &robot("robot.fbx"), mine);
        let steps = || env.lib.read(|c| revision::list(c, &asset)).unwrap();
        let first = sheet_of(&env, &at_once(&env, &from, &KEEP, 0));
        let next = sheet_of(&env, &at_once(&env, &from, &KEEP, 1));
        assert_eq!(model_of(&env, &first), model_of(&env, &next));
        assert_eq!(steps().len(), 2);

        // 크기를 바꾸거나 맞춘 것을 지웠으면 새로 만든다.
        let old = model_of(&env, &next);
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let other = sheet_of(&env, &at_once(&env, &from, &half, 1));
        assert_ne!(model_of(&env, &other), model_of(&env, &next));
        env.lib
            .write(|tx| revision::set_deleted(tx, &old, true))
            .unwrap();
        let again = sheet_of(&env, &at_once(&env, &from, &KEEP, 1));
        assert_ne!(model_of(&env, &again), model_of(&env, &next));
        assert_eq!(steps().len(), 3);
    }

    /// 모델을 참고 그림으로 그린 결과. `from`은 원본 리비전이다.
    fn look_at(env: &Env, id: &str, look: RenderLook, blender: &Blender) -> (Revision, Vec<u8>) {
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let how = RenderChoice {
            look,
            ..Default::default()
        };
        let spec = JobSpec::render(&env.lib, &env.project, id, how, tool, &blender.script);
        let JobSpec::Render { recipe, .. } = spec.unwrap() else {
            panic!("다른 작업이다");
        };
        let made = render(&env.lib, &env.project, id, &recipe, blender, &env.item()).unwrap();
        let made = get(env, &made);
        let bytes = env.lib.read_blob(&made.hash).unwrap();
        (made, bytes)
    }

    #[test]
    fn reference_pictures_are_large_exact_and_kept_apart_from_game_pictures() {
        let env = Env::new();
        small(&env);
        let mine = SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        };
        let (_, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        for (look, name, tag, bits) in [
            (RenderLook::Clay, "로봇 점토 2방향.png", "clay_S", 8),
            (RenderLook::Depth, "로봇 깊이 2방향.png", "depth_S", 16),
            (
                RenderLook::Normal,
                "로봇 표면 방향 2방향.png",
                "normal_S",
                16,
            ),
        ] {
            let (made, png) = look_at(&env, &model, look, &blender(&env));
            assert_eq!(made.file_name, name);
            // 규격의 32×32와 같은 자리를 긴 변이 1024픽셀이 되게 그린다.
            assert_eq!((made.width, made.height), (Some(1024), Some(2048)));
            assert_eq!(png[24], bits, "{name}: 한 색의 비트 수");
            assert_eq!(found(&env, &made), [], "도트의 규격으로 검사하지 않는다");
            let opened = env.lib.read(|c| asset::detail(c, &made.asset_id)).unwrap();
            assert_eq!(opened.row.category, Category::Reference);
            let meta = sheet::meta(&env.lib, &made.id).unwrap().unwrap();
            assert_eq!(meta.tags[0].name, tag);
            // 내보내도 값이 그대로이고, 실제 모델에서 잰 것임과 거리를 알 수 있다.
            let (item, out) = export_one(&env, &made);
            let file = item["path"].as_str().unwrap();
            assert_eq!(fs::read(out.join(file)).unwrap(), png, "{name}");
            let geometry = &item["geometry"];
            assert_eq!(geometry["provenance"], "rendered");
            assert_eq!(geometry["view"]["look"], look.as_str());
            let Op::ModelRender(r) = &made.recipe.unwrap().nodes[0].op else {
                panic!("다른 처리다");
            };
            assert_eq!((r.look, r.supersample), (look, 32));
            let depth = (look == RenderLook::Depth).then_some([-0.5, 0.5]);
            assert_eq!(r.depth_m, depth);
            assert_eq!(geometry["view"]["depth_m"], serde_json::json!(depth));
        }
    }

    #[test]
    fn reference_pictures_are_drawn_only_standing_still() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some("blender.exe".into()),
            version: None,
            problem: None,
        };
        let how = RenderChoice {
            clip: Some(ClipChoice {
                clip: 1,
                looped: true,
            }),
            look: RenderLook::Clay,
            fit: None,
        };
        let script = Path::new("run.py");
        let e = JobSpec::render(&env.lib, &env.project, &model, how, tool, script).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    /// 중심과 반지름을 아는 구를 그려, 계산한 깊이와 표면 방향과 견준다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_06_real_blender_measures_a_ball_as_calculated() {
        const CENTER: [f64; 3] = [0.2, 0.5, 0.1];
        const RADIUS: f64 = 0.4;
        let env = Env::new();
        change_preset(&env, |p| {
            p.canvas = Canvas {
                width: 64,
                height: 64,
            };
            (p.anchor.x, p.anchor.y) = (32, 56);
            p.camera.pixels_per_meter = 48.0;
            p.camera.elevation_deg = 30.0;
            p.directions = vec![Direction::S, Direction::E, Direction::NW];
        });
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, ball) = env.import("구.glb", &robot("ball.glb"), mine);
        let (depth, depth_png) = look_at(&env, &ball, RenderLook::Depth, &real());
        let (_, normal_png) = look_at(&env, &ball, RenderLook::Normal, &real());
        let Op::ModelRender(r) = &depth.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        let [away, near] = r.depth_m.unwrap();
        let [depth, normal] = [depth_png, normal_png].map(|b| atlas::values(&b).unwrap());
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let scale = 48.0 * 16.0;
        let (mut worst_mm, mut worst_deg) = (0.0f64, 0.0f64);
        for (row, d) in r.directions.iter().enumerate() {
            let (a, e) = (d.azimuth_deg().to_radians(), 30f64.to_radians());
            let front = [a.sin() * e.cos(), e.sin(), a.cos() * e.cos()];
            let right = [a.cos(), 0.0, -a.sin()];
            let up = [-a.sin() * e.sin(), e.cos(), -a.cos() * e.sin()];
            for y in 0..1024u32 {
                for x in 0..1024u32 {
                    let across = (f64::from(x) + 0.5) / scale - 32.0 / 48.0 - dot(CENTER, right);
                    let above = 56.0 / 48.0 - (f64::from(y) + 0.5) / scale - dot(CENTER, up);
                    let (x_, y_) = (across / RADIUS, above / RADIUS);
                    let flat = x_ * x_ + y_ * y_;
                    let at = (x, y + 1024 * row as u32);
                    if flat > 1.02 {
                        assert_eq!(depth.get_pixel(at.0, at.1).0[3], 0, "바깥은 투명하다");
                    }
                    // 가장자리는 면이 옆을 보아 한 픽셀 안에서도 크게 달라진다.
                    if flat > 0.9 {
                        continue;
                    }
                    let z = (1.0 - flat).sqrt();
                    let value = |v: u16| f64::from(v) / 65535.0;
                    let d = depth.get_pixel(at.0, at.1).0;
                    let seen = away + value(d[0]) * (near - away);
                    let real = dot(CENTER, front) + RADIUS * z;
                    worst_mm = worst_mm.max((seen - real).abs() * 1000.0);
                    let n = normal.get_pixel(at.0, at.1).0;
                    let n = [n[0], n[1], n[2]].map(|v| value(v) * 2.0 - 1.0);
                    let cos = dot(n, [x_, y_, z]) / dot(n, n).sqrt();
                    worst_deg = worst_deg.max(cos.min(1.0).acos().to_degrees());
                }
            }
        }
        // 구를 평평한 면으로 나눠 만들어 생기는 차이를 포함한다.
        assert!(
            worst_mm < 2.0 && worst_deg < 0.5,
            "{worst_mm}mm {worst_deg}도"
        );
    }

    #[test]
    fn a_failed_drawing_keeps_the_fitted_model() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let glb = renamed(&robot("robot.glb"), "missing");
        let (asset, from) = env.import("robot.glb", &glb, mine);
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let item = at_once(&env, &from, &half, 1);
        assert_eq!((item.state, item.output), (NodeState::Failed, None));
        let steps = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        assert_eq!(steps.len(), 2);
    }

    #[test]
    fn the_same_motion_is_found_after_the_order_changed() {
        let clips = |names: &[&str]| -> Vec<Clip> {
            let clip = |n: &&str| Clip {
                name: (*n).into(),
                duration_ms: 500,
            };
            names.iter().map(clip).collect()
        };
        let find = |all: &[&str], name| same_clip(&clips(all), 1, name).map(|(i, _)| i);
        assert_eq!(find(&["idle", "walk"], "walk"), Some(1));
        assert_eq!(find(&["walk", "idle"], "walk"), Some(0));
        assert_eq!(
            find(&["walk", "walk"], "walk"),
            Some(1),
            "이름이 같으면 차례로"
        );
        assert_eq!(find(&["Take 001"], "walk"), Some(0), "하나뿐이면 그것이다");
        assert_eq!(find(&["idle", "run"], "walk"), None);
    }

    #[test]
    fn the_screen_hears_how_many_pictures_are_drawn() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, id) = env.import("a.glb", &renamed(&robot("robot.glb"), "slow"), mine);
        let blender = blender(&env);
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let clip = ClipChoice {
            clip: 1,
            looped: false,
        };
        let spec = JobSpec::render(
            &env.lib,
            &env.project,
            &id,
            RenderChoice {
                clip: Some(clip),
                ..Default::default()
            },
            tool,
            &blender.script,
        );
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        jobs.submit(&spec.unwrap()).unwrap();
        let mut heard = vec![];
        loop {
            let e = rx.recv_timeout(Duration::from_secs(30)).unwrap();
            heard.push((e.done, e.total));
            if e.state != JobState::Running {
                break;
            }
        }
        let all = 2 * 15;
        assert_eq!(heard[..2], [(0, 1), (1, all)], "{heard:?}");
        assert_eq!(heard[heard.len() - 3..], [(all, all), (1, 1), (1, 1)]);
    }

    /// 두 번째 동작의 이름을 바꾼 GLB.
    fn renamed(glb: &[u8], name: &str) -> Vec<u8> {
        let len = u32::from_le_bytes(*glb[12..].first_chunk().unwrap()) as usize;
        let mut json: serde_json::Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        json["animations"][1]["name"] = name.into();
        let mut text = json.to_string();
        text.push_str(&" ".repeat(text.len().next_multiple_of(4) - text.len()));
        let rest = &glb[20 + len..];
        let size = |n: usize| (n as u32).to_le_bytes();
        let whole = size(20 + text.len() + rest.len());
        let parts = [
            &glb[..8],
            &whole,
            &size(text.len()),
            b"JSON",
            text.as_bytes(),
            rest,
        ];
        parts.concat()
    }

    #[test]
    fn a_model_that_does_not_fit_says_how_much_is_missing() {
        let env = Env::new();
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        change_preset(&env, |p| {
            p.pixel_size = 2;
            p.camera.pixels_per_meter = 300.0;
            p.directions = vec![Direction::S];
        });
        let made = draw(&env, &model, &blender(&env));
        assert_eq!((made.width, made.height), (Some(128), Some(128)));
        let found = found(&env, &made);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            (&*found[0].rule_id, found[0].severity),
            ("render.clipped", Severity::Error)
        );
        // 도트 4.5개가 넘쳤고, 도트 하나는 2픽셀이다.
        assert!(
            found[0].message.contains("위 10픽셀.")
                // 발에서 위로 도트 58개가 있는데 62.5개가 필요하다. 300 × 58 / 62.5
                && found[0].message.contains("1m의 픽셀 수를 278 이하로"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn only_a_standard_glb_with_a_preset_is_drawn() {
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, glb) = env.import("robot.glb", &robot("robot.glb"), mine());
        let (_, fbx) = env.import("robot.fbx", &robot("robot.fbx"), mine());
        let tool = |problem| ToolInfo {
            kind: ToolKind::Blender,
            path: Some("blender.exe".into()),
            version: None,
            problem,
        };
        let why = |id: &str, problem| {
            let script = Path::new("run.py");
            JobSpec::render(
                &env.lib,
                &env.project,
                id,
                RenderChoice::default(),
                tool(problem),
                script,
            )
            .unwrap_err()
        };
        assert!(why(&glb, None).detail.unwrap().contains("규격을 먼저"));
        env.use_preset();
        assert!(why(&fbx, None).detail.unwrap().contains("GLB에서만"));
        let gone = why(&glb, Some(ErrorCode::ToolMissing.into()));
        assert_eq!(gone.code, ErrorCode::ToolMissing);
        change_preset(&env, |p| p.canvas.width = 2049);
        assert!(why(&glb, None).detail.unwrap().contains("2048"));
        change_preset(&env, |p| p.camera.projection = Projection::Perspective);
        assert!(why(&glb, None).detail.unwrap().contains("원근"));
    }

    /// 면마다 색이 다른 상자를 실제 Blender로 그린다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_02_real_blender_draws_the_right_side_in_every_direction() {
        let env = Env::new();
        change_preset(&env, |p| {
            p.palette_revision_id = None;
            p.camera.elevation_deg = 0.0;
            p.directions = Direction::ALL.to_vec();
        });
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("표식.glb", &robot("marker.glb"), mine());
        let made = draw(&env, &model, &real());
        assert_eq!(found(&env, &made), [], "반투명과 잘림이 없다");
        let (frames, _) = sheet::load(&env.lib, &made.id).unwrap();
        assert_eq!(frames.len(), 16);
        // 그림에서 왼쪽 끝과 오른쪽 끝에 보이는 면의 색.
        let sides = |i: usize| {
            let im = &frames[i].image;
            assert_eq!(im.get_pixel(64, 60).0[3], 255);
            let seen: Vec<_> = (0..128).filter(|x| im.get_pixel(*x, 60).0[3] > 0).collect();
            [seen[1], seen[seen.len() - 2]].map(|x| {
                let on = im.get_pixel(x, 60).0.map(|v| v > 120);
                match [on[0], on[1], on[2]] {
                    [true, false, false] => "앞",
                    [false, true, false] => "뒤",
                    [false, false, true] => "왼쪽",
                    [true, true, false] => "오른쪽",
                    _ => panic!("{i}번 방향에 모르는 색"),
                }
            })
        };
        let quarter = [
            ("앞", "앞"),
            ("오른쪽", "오른쪽"),
            ("뒤", "뒤"),
            ("왼쪽", "왼쪽"),
        ];
        for (i, (a, b)) in quarter.iter().enumerate() {
            assert_eq!(sides(i * 4), [*a, *b], "{i}");
            // 사이의 방향에서는 다음 면이 왼쪽에 보인다.
            for between in 1..4 {
                let next = quarter[(i + 1) % 4].0;
                assert_eq!(sides(i * 4 + between), [next, *a], "{i} {between}");
            }
        }
        // 바닥은 모든 방향에서 기준점의 높이에 있고, 가운데는 기준점의 가로 위치에 있다.
        for f in &frames {
            let filled = |x: u32, y: u32| f.image.get_pixel(x, y).0[3] > 0;
            assert!(filled(64, 115) && !filled(64, 116), "{}", f.name);
            let row: Vec<_> = (0..128).filter(|x| filled(*x, 60)).collect();
            assert!(
                (row[0] + row[row.len() - 1] + 1).abs_diff(128) <= 1,
                "{}",
                f.name
            );
        }

        // 기록한 그대로 다시 그리면 크기와 자리가 같다. (TC-M10-03)
        let recipe = made.recipe.clone().unwrap();
        let again = render(
            &env.lib,
            &env.project,
            &model,
            &recipe,
            &real(),
            &env.item(),
        )
        .unwrap();
        let again = get(&env, &again);
        assert_eq!(again.recipe, made.recipe);
        let old = sheet::meta(&env.lib, &made.id).unwrap();
        assert_eq!(sheet::meta(&env.lib, &again.id).unwrap(), old);

        // 동작이 든 모델도 기본 자세로 그린다.
        let mut bent = robot("robot.glb");
        let len = u32::from_le_bytes(*bent[12..].first_chunk().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&bent[20..20 + len]).unwrap();
        for clip in json["animations"].as_array().unwrap() {
            let keys = &json["accessors"][clip["samplers"][0]["output"].as_u64().unwrap() as usize];
            let view = &json["bufferViews"][keys["bufferView"].as_u64().unwrap() as usize];
            let at = 28 + len + view["byteOffset"].as_u64().unwrap() as usize;
            for (i, v) in [0.0f32, 0.0, 0.6, 0.8].iter().enumerate() {
                bent[at + i * 4..][..4].copy_from_slice(&v.to_le_bytes());
            }
        }
        let (_, straight) = env.import("곧은.glb", &robot("robot.glb"), mine());
        let (_, bent) = env.import("굽은.glb", &bent, mine());
        let [a, b] = [straight, bent].map(|id| draw(&env, &id, &real()).hash);
        assert_eq!(a, b);
    }

    /// 앞으로 걸어가는 모델을 실제 Blender로 그린다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_04_real_blender_keeps_the_foot_on_the_anchor_in_every_frame() {
        let env = Env::new();
        change_preset(&env, |p| {
            p.palette_revision_id = None;
            p.camera.elevation_deg = 30.0;
            p.directions = Direction::ALL[..].iter().step_by(4).copied().collect();
        });
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("걷개.glb", &robot("walker.glb"), mine);
        let draw = |looped| {
            let made = draw_clip(&env, &model, Some(ClipChoice { clip: 0, looped }), &real());
            let (frames, _) = sheet::load(&env.lib, &made.id).unwrap();
            (made, frames)
        };
        // 발이 차지하는 픽셀. 팔은 이 줄까지 내려오지 않는다.
        let foot = |f: &Frame| -> Vec<_> {
            let filled = |(x, y): &(u32, u32)| f.image.get_pixel(*x, *y).0[3] > 0;
            let all = (104..128).flat_map(|y| (0..128).map(move |x| (x, y)));
            all.filter(filled).collect()
        };
        let (made, frames) = draw(true);
        assert_eq!((frames.len(), found(&env, &made)), (4 * 12, vec![]));
        for row in frames.chunks(12) {
            let first = foot(&row[0]);
            assert!(first.iter().any(|(x, _)| *x == 64), "{}", row[0].name);
            for f in row {
                assert_eq!(foot(f), first, "{}", f.name);
            }
            // 팔은 가장 멀리 간 6번째 프레임에서 다르다.
            assert_ne!(row[6].image, row[0].image);
        }
        let Op::ModelRender(r) = &made.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        let [left, front] = r.clip.as_ref().unwrap().moved_m.unwrap();
        assert!(
            left.abs() < 1e-4 && (front - 1.3).abs() < 1e-4,
            "{left} {front}"
        );

        // 이어지지 않는 동작은 옮겨 가는 그대로 그린다. 옆에서 보면 끝에서 1.3m 앞에 있다.
        let (_, frames) = draw(false);
        assert_eq!(frames.len(), 4 * 13);
        let left = |f: &Frame| foot(f).iter().map(|(x, _)| *x).min();
        let (first, last) = (left(&frames[13]), left(&frames[14]));
        assert!(last > first, "E에서 오른쪽으로 간다: {first:?} {last:?}");
    }

    /// FBX를 실제 Blender로 맞추고 이어서 그린다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_05_real_blender_goes_from_fbx_to_a_sheet() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, from) = env.import("robot.fbx", &robot("robot.fbx"), mine);
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let clips = get(&env, &from).model.unwrap().clips;
        let walk = clips.iter().position(|c| c.name.ends_with("walk")).unwrap();
        let item = at_once_with(&env, &from, &half, walk as u32, &real());
        let made = sheet_of(&env, &item);
        assert_eq!(made.file_name, "robot walk 2방향.png");
        assert_eq!((made.width, made.height), (Some(32 * 14), Some(32 * 2)));
        let steps = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        let tall = steps[0].model.as_ref().unwrap().size.unwrap()[1];
        assert!((tall - 0.85).abs() < 1e-4, "{tall}");
        let (frames, _) = sheet::load(&env.lib, &made.id).unwrap();
        assert!(frames.iter().all(|f| f.image.pixels().any(|p| p.0[3] > 0)));
    }

    fn real() -> Blender {
        let exe = std::env::var_os("STUDIO_BLENDER").expect("STUDIO_BLENDER가 필요합니다");
        Blender {
            exe: exe.into(),
            script: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/blender/run.py"),
        }
    }

    /// 같은 로봇의 네 형식을 실제 Blender로 바꾼다. 실행: `STUDIO_BLENDER`에 blender.exe의 경로를 적고
    /// `cargo test -p studio-workflow real_blender -- --ignored`.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m07_01_real_blender_reads_and_writes_the_same_robot() {
        let blender = real();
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
