//! 화면이 부르는 명령. 입력을 받아 서비스에 넘기는 일만 한다.
//!
//! `async`로 표시한 명령은 화면을 멈추지 않도록 다른 스레드에서 실행된다.

use studio_adapters::provider::Secret;
use studio_core::*;
use studio_processing::encode_png;
use studio_storage::{asset, license as licenses, preset, project, reference, revision, tag};
use studio_workflow::{
    export, jobs::JobSpec, license, matte::ModelFiles, model, pipeline, review, serve, sheet,
    turntable,
};
use tauri::{
    AppHandle, Manager, State,
    ipc::{Channel, InvokeBody, Request},
    path::BaseDirectory,
};

use crate::{dialog, state::App};

type S<'a> = State<'a, App>;

const PAGE: u32 = 200;

// ---- 라이브러리

fn library_info(app: &AppHandle, s: &App) -> LibraryInfo {
    let default_root = app
        .path()
        .home_dir()
        .unwrap_or_default()
        .join("AssetStudio");
    LibraryInfo {
        root: s.library().ok().map(|l| l.root().display().to_string()),
        default_root: default_root.display().to_string(),
        problem: s.problem(),
    }
}

#[tauri::command(async)]
pub fn library_status(app: AppHandle, s: S) -> LibraryInfo {
    library_info(&app, &s)
}

#[tauri::command(async)]
pub fn library_pick(app: AppHandle, s: S) -> Result<Option<Picked>> {
    pick_folder(&app, &s, "라이브러리 폴더 선택")
}

#[tauri::command(async)]
pub fn library_open(app: AppHandle, s: S, token: String) -> Result<LibraryInfo> {
    s.open_library(&s.path(&token)?)?;
    Ok(library_info(&app, &s))
}

/// 토큰이 없으면 기본 위치에 만든다.
#[tauri::command(async)]
pub fn library_create(app: AppHandle, s: S, token: Option<String>) -> Result<LibraryInfo> {
    let path = match token {
        Some(token) => s.path(&token)?,
        None => app.path().home_dir()?.join("AssetStudio"),
    };
    s.create_library(&path)?;
    Ok(library_info(&app, &s))
}

/// 화면 검사(`scripts/smoke_ui.mjs`)는 파일 창을 누를 수 없다. 개발 빌드에서만 환경 변수가 가리키는
/// 파일에 적힌 경로를 사용자가 고른 것으로 본다. 배포 빌드에는 들어가지 않는다.
#[cfg(debug_assertions)]
fn picked_by_test() -> Option<Vec<std::path::PathBuf>> {
    let list = std::fs::read_to_string(std::env::var_os("STUDIO_TEST_PICK")?).ok()?;
    Some(list.lines().map(Into::into).collect())
}

#[cfg(not(debug_assertions))]
fn picked_by_test() -> Option<Vec<std::path::PathBuf>> {
    None
}

fn choose_folder(app: &AppHandle, title: &str) -> Result<Option<std::path::PathBuf>> {
    if let Some(paths) = picked_by_test() {
        return Ok(paths.into_iter().next());
    }
    let folder = dialog(app).set_title(title).blocking_pick_folder();
    Ok(folder.map(|f| f.into_path()).transpose()?)
}

fn pick_folder(app: &AppHandle, s: &App, title: &str) -> Result<Option<Picked>> {
    Ok(choose_folder(app, title)?.map(|folder| s.remember(vec![folder])))
}

// ---- 설정

#[tauri::command(async)]
pub fn settings_get(s: S) -> SettingsView {
    s.settings().view(&s.models())
}

#[tauri::command(async)]
pub fn settings_limits(s: S, limits: ResourceLimits) -> Result<()> {
    s.change_settings(|all| {
        all.limits = limits;
        Ok(())
    })
}

/// 외부 프로그램의 실행 파일을 고른다. 실행 파일 경로는 화면에서 받지 않는다.
#[tauri::command(async)]
pub fn tool_pick(app: AppHandle, s: S, kind: ToolKind) -> Result<()> {
    match choose_files(&app)?.and_then(|p| p.into_iter().next()) {
        Some(exe) => s.change_settings(|all| all.choose_tool(kind, exe)),
        None => Ok(()),
    }
}

/// 고른 것을 잊고 흔히 깔리는 곳에서 다시 찾는다.
#[tauri::command(async)]
pub fn tool_reset(s: S, kind: ToolKind) -> Result<()> {
    s.change_settings(|all| {
        all.tools.remove(&kind);
        Ok(())
    })
}

/// 사용자가 목록을 보고 승인한 파일을 받는다.
#[tauri::command(async)]
pub fn model_download(s: S, approved: Vec<String>, depth: bool) -> Result<String> {
    let jobs = s.jobs()?;
    s.change_settings(|all| all.approve(approved))?;
    jobs.submit(&JobSpec::Download {
        folder: s.models(),
        approved: s.settings().approved,
        depth,
    })
}

#[tauri::command(async)]
pub fn service_list(s: S) -> Vec<ServiceInfo> {
    let one = |service: &Service| ServiceInfo {
        service: *service,
        has_key: s.services.keys.get(*service).is_ok(),
    };
    Service::ALL.iter().map(one).collect()
}

/// 키는 Windows 자격 증명에만 둔다. 화면으로 다시 보내지 않는다.
#[tauri::command(async)]
pub fn service_key_save(s: S, service: Service, key: String) -> Result<()> {
    s.services.keys.set(service, Secret::new(&key)?)
}

#[tauri::command(async)]
pub fn service_key_remove(s: S, service: Service) -> Result<()> {
    s.services.keys.remove(service)
}

/// 무료로 비용을 묻는다. 아무것도 만들지 않는다.
#[tauri::command(async)]
pub fn generate_price(s: S, request: GenerateRequest) -> Result<GeneratePrice> {
    s.services.connect(request.service)?.price(&request)
}

/// 사용자가 이 금액을 보고 승인했을 때만 부른다.
#[tauri::command(async)]
pub fn generate_start(
    s: S,
    project_id: String,
    category: Category,
    request: GenerateRequest,
    approved_micros: u64,
) -> Result<String> {
    s.services.connect(request.service)?;
    s.jobs()?.submit(&JobSpec::Generate {
        project_id,
        category,
        request,
        approved_micros,
    })
}

// ---- 프로젝트

#[tauri::command(async)]
pub fn project_list(s: S) -> Result<Vec<Project>> {
    s.library()?.read(project::list)
}

#[tauri::command(async)]
pub fn project_create(s: S, name: String, description: String) -> Result<Project> {
    s.library()?
        .write(|tx| project::create(tx, &name, &description))
}

#[tauri::command(async)]
pub fn project_update(s: S, id: String, change: ProjectChange) -> Result<Project> {
    s.library()?.write(|tx| {
        match &change {
            ProjectChange::Name(name) => project::rename(tx, &id, name)?,
            ProjectChange::Archived(archived) => project::set_archived(tx, &id, *archived)?,
            ProjectChange::Preset(preset) => project::set_preset(tx, &id, preset.as_deref())?,
        }
        project::get(tx, &id)
    })
}

// ---- 가져오기와 에셋

fn choose_files(app: &AppHandle) -> Result<Option<Vec<std::path::PathBuf>>> {
    if let Some(paths) = picked_by_test() {
        return Ok(Some(paths));
    }
    let Some(files) = dialog(app).set_title("파일 선택").blocking_pick_files() else {
        return Ok(None);
    };
    let paths = files.into_iter().map(|f| Ok(f.into_path()?));
    Ok(Some(paths.collect::<Result<_>>()?))
}

#[tauri::command(async)]
pub fn pick_files(app: AppHandle, s: S) -> Result<Option<Picked>> {
    Ok(choose_files(&app)?.map(|paths| s.remember(paths)))
}

/// 가져올 파일이나 폴더를 고른다. 폴더와 ZIP은 안을 훑어 가져올 것을 하나씩 보여 준다.
#[tauri::command(async)]
pub fn pick_import(app: AppHandle, s: S, folder: bool) -> Result<Option<Picked>> {
    let paths = if folder {
        choose_folder(&app, "가져올 폴더 선택")?.map(|p| vec![p])
    } else {
        choose_files(&app)?
    };
    Ok(paths.map(|paths| s.remember_units(paths)))
}

#[tauri::command(async)]
pub fn import_start(s: S, token: String, options: ImportOptions) -> Result<String> {
    s.library()?
        .read(|c| project::get(c, &options.project_id))?;
    let ffmpeg = s.settings().tool(ToolKind::Ffmpeg);
    s.jobs()?.submit(&JobSpec::Import {
        units: s.units(&token)?,
        options,
        ffmpeg: ffmpeg.problem.map_or(ffmpeg.path, |_| None).map(Into::into),
    })
}

#[tauri::command(async)]
pub fn asset_list(s: S, filter: AssetFilter, after: Option<String>) -> Result<AssetPage> {
    s.library()?
        .read(|c| asset::list(c, &filter, after.as_deref(), PAGE))
}

#[tauri::command(async)]
pub fn asset_get(s: S, id: String) -> Result<AssetDetail> {
    s.library()?.read(|c| asset::detail(c, &id))
}

#[tauri::command(async)]
pub fn asset_rename(s: S, id: String, name: String) -> Result<()> {
    s.library()?.write(|tx| asset::rename(tx, &id, &name))
}

/// 라이브러리에서 빼거나 되살린다.
#[tauri::command(async)]
pub fn asset_delete(s: S, ids: Vec<String>, deleted: bool) -> Result<()> {
    s.library()?
        .write(|tx| asset::set_deleted(tx, &ids, deleted))
}

/// 에셋의 결과 하나를 빼거나 되살린다.
#[tauri::command(async)]
pub fn revision_delete(s: S, id: String, deleted: bool) -> Result<()> {
    s.library()?
        .write(|tx| revision::set_deleted(tx, &id, deleted))
}

#[tauri::command(async)]
pub fn reference_list(s: S, project_id: String) -> Result<Vec<ReferenceSet>> {
    s.library()?.read(|c| reference::list(c, &project_id))
}

/// 묶음을 새로 만들거나 통째로 고친다.
#[tauri::command(async)]
pub fn reference_save(
    s: S,
    id: Option<String>,
    project_id: String,
    name: String,
    places: Vec<ReferencePlace>,
) -> Result<ReferenceSet> {
    s.library()?
        .write(|tx| reference::save(tx, id.as_deref(), &project_id, &name, &places))
}

/// 묶음을 빼거나 되살린다. 그림은 그대로 남는다.
#[tauri::command(async)]
pub fn reference_delete(s: S, id: String, deleted: bool) -> Result<()> {
    s.library()?
        .write(|tx| reference::set_deleted(tx, &id, deleted))
}

/// 묶음의 그림을 같은 키와 발 위치로 맞춘다.
#[tauri::command(async)]
pub fn reference_align(s: S, id: String) -> Result<String> {
    let spec = JobSpec::align(&*s.library()?, &id)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn reference_check(s: S, id: String) -> Result<ReferenceCheck> {
    studio_workflow::reference::check(&*s.library()?, &id)
}

#[tauri::command(async)]
pub fn tag_list(s: S) -> Result<Vec<String>> {
    s.library()?.read(tag::list)
}

#[tauri::command(async)]
pub fn tag_change(
    s: S,
    asset_ids: Vec<String>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<()> {
    s.library()?
        .write(|tx| tag::change(tx, &asset_ids, &add, &remove))
}

// ---- 출처와 라이선스

#[tauri::command(async)]
pub fn source_set(s: S, asset_id: String, source: SourceInfo) -> Result<()> {
    license::set_source(&*s.library()?, &asset_id, &source)
}

#[tauri::command(async)]
pub fn license_list(s: S) -> Result<Vec<License>> {
    s.library()?.read(licenses::list)
}

#[tauri::command(async)]
pub fn license_add(
    s: S,
    terms: LicenseTerms,
    proof: Option<String>,
    asset_ids: Vec<String>,
) -> Result<License> {
    let proof = proof.map(|token| s.path(&token)).transpose()?;
    license::add(&*s.library()?, &terms, proof.as_deref(), &asset_ids)
}

#[tauri::command(async)]
pub fn license_attach(s: S, asset_id: String, license_id: String) -> Result<()> {
    license::attach(&*s.library()?, &asset_id, &license_id)
}

#[tauri::command(async)]
pub fn license_detach(s: S, asset_id: String, license_id: String) -> Result<()> {
    license::detach(&*s.library()?, &asset_id, &license_id)
}

#[tauri::command(async)]
pub fn rights_get(s: S, revision_id: String) -> Result<Rights> {
    license::rights(&*s.library()?, &revision_id)
}

// ---- 프리셋과 변환

#[tauri::command(async)]
pub fn preset_list(s: S) -> Result<Vec<PresetRevision>> {
    s.library()?.read(preset::list)
}

#[tauri::command(async)]
pub fn preset_save(s: S, name: String, spec: StylePreset) -> Result<PresetRevision> {
    s.library()?.write(|tx| preset::save(tx, &name, &spec))
}

/// 프리셋에 맞는 기본 레시피.
#[tauri::command(async)]
pub fn pipeline_recipe(s: S, preset_revision_id: String) -> Result<Recipe> {
    let preset = s.library()?.read(|c| preset::get(c, &preset_revision_id))?;
    Ok(Recipe::from_preset(&preset.id, &preset.spec))
}

#[tauri::command(async)]
pub fn pipeline_preview(s: S, revision_id: String, recipe: Recipe) -> Result<PreviewInfo> {
    let shown = pipeline::preview(&*s.library()?, &revision_id, &recipe, &Cancel::default())?;
    let (width, height) = shown.image.dimensions();
    let id = s.keep_preview(encode_png(&shown.image)?);
    Ok(PreviewInfo {
        id,
        width,
        height,
        findings: shown.findings,
    })
}

#[tauri::command(async)]
pub fn pipeline_run(
    s: S,
    project_id: String,
    revision_ids: Vec<String>,
    recipe: Recipe,
) -> Result<String> {
    let spec = JobSpec::pipeline(&*s.library()?, &project_id, &revision_ids, recipe)?;
    s.jobs()?.submit(&spec)
}

/// 시트의 프레임 정보. 시트가 아니면 없다.
#[tauri::command(async)]
pub fn sheet_info(s: S, revision_id: String) -> Result<Option<SheetMeta>> {
    sheet::meta(&*s.library()?, &revision_id)
}

#[tauri::command(async)]
pub fn sheet_pack(
    s: S,
    project_id: String,
    revision_ids: Vec<String>,
    name: String,
    options: SheetPack,
) -> Result<String> {
    let lib = s.library()?;
    let spec = JobSpec::sheet_pack(&lib, &project_id, &revision_ids, &name, options)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn sheet_split(
    s: S,
    project_id: String,
    revision_id: String,
    options: SheetSplit,
) -> Result<String> {
    let spec = JobSpec::sheet_split(&*s.library()?, &project_id, &revision_id, options)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn sheet_unfold(s: S, project_id: String, revision_id: String) -> Result<String> {
    let spec = JobSpec::sheet_unfold(&*s.library()?, &project_id, &revision_id)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn sheet_aseprite(s: S, project_id: String, revision_id: String) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Aseprite);
    let spec = JobSpec::sheet_aseprite(&*s.library()?, &project_id, &revision_id, &tool)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn sound_ogg(
    s: S,
    project_id: String,
    revision_ids: Vec<String>,
    quality: u8,
) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Ffmpeg);
    let spec = JobSpec::ogg(&*s.library()?, &project_id, &revision_ids, quality, &tool)?;
    s.jobs()?.submit(&spec)
}

/// 빙 돌려 찍은 영상의 그림마다 본 방향을 짐작한다. 저장하지 않는다.
#[tauri::command(async)]
pub fn turntable_read(s: S, revision_id: String) -> Result<Turntable> {
    let tool = s.settings().tool(ToolKind::Ffmpeg);
    if let Some(problem) = tool.problem {
        return Err(problem);
    }
    let exe = tool.path.unwrap_or_default();
    let library = s.library()?;
    let (read, sheet) = turntable::read(&library, &revision_id, exe.as_ref(), &Cancel::default())?;
    Ok(Turntable {
        sheet: s.keep_preview(encode_png(&sheet)?),
        ..read
    })
}

#[tauri::command(async)]
pub fn turntable_split(
    s: S,
    project_id: String,
    revision_id: String,
    picks: Vec<TurnPick>,
) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Ffmpeg);
    let spec = JobSpec::turntable(&*s.library()?, &project_id, &revision_id, picks, &tool)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn model_normalize(
    app: AppHandle,
    s: S,
    project_id: String,
    revision_id: String,
    options: ModelNormalize,
) -> Result<String> {
    let tool = || s.settings().tool(ToolKind::Blender);
    let library = s.library()?;
    let spec = JobSpec::model(
        &library,
        &project_id,
        &revision_id,
        options,
        tool,
        &script(&app)?,
    )?;
    s.jobs()?.submit(&spec)
}

/// 화면이 그린 모델의 작은 그림을 목록에서 쓰도록 맡긴다. 본문이 PNG이고, 리비전은 머리말에 적는다.
#[tauri::command(async)]
pub fn model_drawn(s: S, request: Request<'_>) -> Result<()> {
    let id = request
        .headers()
        .get("revision")
        .and_then(|v| v.to_str().ok());
    let (Some(id), InvokeBody::Raw(png)) = (id, request.body()) else {
        return Err(ErrorCode::NotFound.into());
    };
    serve::keep_drawn(&*s.library()?, id, png)
}

/// 모델을 지금 프로젝트 규격의 방향마다 그린다.
#[tauri::command(async)]
pub fn model_render(
    app: AppHandle,
    s: S,
    project_id: String,
    revision_id: String,
    how: RenderChoice,
) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Blender);
    let library = s.library()?;
    let script = script(&app)?;
    let spec = JobSpec::render(&library, &project_id, &revision_id, how, tool, &script)?;
    s.jobs()?.submit(&spec)
}

/// Blender가 실행하는 스크립트.
fn script(app: &AppHandle) -> Result<std::path::PathBuf> {
    Ok(app
        .path()
        .resolve("blender/run.py", BaseDirectory::Resource)?)
}

#[tauri::command(async)]
pub fn svg_raster(s: S, project_id: String, revision_id: String, side: u32) -> Result<String> {
    let spec = JobSpec::svg_raster(&*s.library()?, &project_id, &revision_id, side)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn background_remove(s: S, project_id: String, revision_ids: Vec<String>) -> Result<String> {
    let files = ModelFiles::find(&s.models(), studio_adapters::model::background())?;
    let spec = JobSpec::remove_background(&*s.library()?, &project_id, &revision_ids, files)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn depth_estimate(
    s: S,
    project_id: String,
    revision_id: String,
    look: RenderLook,
) -> Result<String> {
    let files = ModelFiles::find(&s.models(), studio_adapters::model::depth())?;
    let spec = JobSpec::estimate(&*s.library()?, &project_id, &revision_id, look, files)?;
    s.jobs()?.submit(&spec)
}

// ---- 리비전 검토

#[tauri::command(async)]
pub fn revision_findings(s: S, revision_id: String) -> Result<Vec<Finding>> {
    s.library()?.read(|c| revision::findings(c, &revision_id))
}

#[tauri::command(async)]
pub fn model_check(s: S, revision_id: String, project_id: String) -> Result<Vec<Finding>> {
    model::check(&*s.library()?, &revision_id, &project_id)
}

#[tauri::command(async)]
pub fn revision_compare(s: S, a: String, b: String) -> Result<Comparison> {
    let (stats, mask) = pipeline::compare(&*s.library()?, &a, &b)?;
    let diff_id = s.keep_preview(encode_png(&mask)?);
    Ok(Comparison { stats, diff_id })
}

#[tauri::command(async)]
pub fn revision_decide(s: S, request: DecisionRequest) -> Result<Revision> {
    review::decide(&*s.library()?, &request)
}

// ---- 작업

#[tauri::command(async)]
pub fn job_list(s: S) -> Result<Vec<Job>> {
    s.jobs()?.list(PAGE)
}

#[tauri::command(async)]
pub fn job_items(s: S, id: String) -> Result<Vec<JobItem>> {
    s.jobs()?.items(&id)
}

#[tauri::command(async)]
pub fn job_cancel(s: S, id: String) -> Result<()> {
    s.jobs()?.cancel(&id)
}

#[tauri::command(async)]
pub fn job_retry(s: S, id: String) -> Result<()> {
    s.jobs()?.retry(&id)
}

/// 진행 이벤트를 받을 채널을 등록한다. 화면은 하나이므로 마지막 채널만 쓴다.
#[tauri::command]
pub fn job_subscribe(s: S, channel: Channel<JobEvent>) {
    s.listen(channel);
}

// ---- 내보내기

#[tauri::command(async)]
pub fn export_pick(app: AppHandle, s: S) -> Result<Option<Picked>> {
    pick_folder(&app, &s, "내보낼 폴더 선택")
}

fn export_request(
    s: &App,
    project_id: String,
    folder: &str,
    usage: ExportUsage,
    items: Vec<ExportItemRequest>,
) -> Result<ExportRequest> {
    let target_dir = s.path(folder)?.into_os_string().into_string();
    let target_dir = target_dir.map_err(|_| AppError::new(ErrorCode::ExportPathInvalid))?;
    Ok(ExportRequest {
        project_id,
        target_dir,
        usage,
        items,
    })
}

#[tauri::command(async)]
pub fn export_plan(
    s: S,
    project_id: String,
    folder: String,
    usage: ExportUsage,
    items: Vec<ExportItemRequest>,
) -> Result<ExportPlan> {
    export::plan(
        &*s.library()?,
        &export_request(&s, project_id, &folder, usage, items)?,
    )
}

#[tauri::command(async)]
pub fn export_run(
    s: S,
    project_id: String,
    folder: String,
    usage: ExportUsage,
    items: Vec<ExportItemRequest>,
    plan_hash: String,
    overwrite: bool,
) -> Result<String> {
    let request = export_request(&s, project_id, &folder, usage, items)?;
    s.jobs()?.submit(&JobSpec::Export {
        request,
        plan_hash,
        overwrite,
    })
}
