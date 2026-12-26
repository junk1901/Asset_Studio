//! 승인된 결과를 폴더로 내보낸다.
//!
//! 새 파일은 대상 폴더 안의 임시 폴더에 모두 쓴 뒤 옮긴다. 덮어쓸 파일은 임시 폴더로 옮겨 두었다가
//! 카탈로그에 기록한 다음에 지운다. 어디서 멈추든 옮길 목록(`moves.json`)을 보고 되돌릴 수 있다.

use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use studio_core::{
    Anchor, AppError, ErrorCode, ExportItemRequest, ExportPlan, ExportPlanItem, ExportRequest,
    ExportUsage, JobOutput, Notice, RenderLook, Result, Revision, RevisionState, RightsState,
    new_id,
    path::{WORK_PREFIX, check_relative, safe_file_name},
    recipe::Op,
};
use studio_processing::{atlas::AseSheet, encode_png};
use studio_storage::{
    Library, Source, asset, export, preset, project, revision, rusqlite::Connection,
};

use crate::{Item, license::rights_in, pipeline::load_image, sheet};

pub const MANIFEST: &str = "asset-studio-manifest.json";
pub const NOTICES: &str = "third-party-notices.txt";
const MOVES: &str = "moves.json";

fn path_error(detail: impl ToString) -> AppError {
    AppError::new(ErrorCode::ExportPathInvalid).with_detail(detail)
}

/// 무엇을 어디에 쓸지 정한다. 아무것도 바꾸지 않는다.
pub fn plan(lib: &Library, request: &ExportRequest) -> Result<ExportPlan> {
    let root = target_root(lib, &request.target_dir)?;
    let items = lib.read(|c| resolve_items(c, request))?;
    if items.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail("쓰기로 한 결과가 없습니다"));
    }
    let has_notices = items.iter().any(|i| !i.rights.notices.is_empty());
    let paths = items
        .iter()
        .flat_map(|i| [Some(i.path.as_str()), i.sheet_path.as_deref()])
        .flatten()
        .chain([MANIFEST])
        .chain(has_notices.then_some(NOTICES));
    let (mut conflicts, mut existing) = (vec![], vec![]);
    for path in paths {
        if let Some(stamp) = inspect(&root, path)? {
            conflicts.push(path.to_owned());
            existing.push(stamp);
        }
    }
    let blocked = request.usage == ExportUsage::Commercial
        && items.iter().any(|i| i.rights.state != RightsState::Cleared);
    let seen = serde_json::to_vec(&(
        root.to_string_lossy(),
        request.usage,
        &items,
        &conflicts,
        existing,
    ))?;
    let plan_hash = blake3::hash(&seen).to_hex().to_string();
    Ok(ExportPlan {
        plan_hash,
        items,
        conflicts,
        blocked,
    })
}

/// 심볼릭 링크를 모두 푼 대상 폴더.
fn target_root(lib: &Library, dir: &str) -> Result<PathBuf> {
    let path = Path::new(dir);
    if !path.is_absolute() || !path.is_dir() {
        return Err(path_error(format!("폴더가 없습니다: {dir}")));
    }
    let root = fs::canonicalize(path)?;
    if root.starts_with(fs::canonicalize(lib.root())?) {
        return Err(path_error("라이브러리 폴더 안으로는 내보낼 수 없습니다"));
    }
    Ok(root)
}

fn resolve_items(db: &Connection, request: &ExportRequest) -> Result<Vec<ExportPlanItem>> {
    project::get(db, &request.project_id)?;
    let requested = if request.items.is_empty() {
        revision::approved(db, &request.project_id)?
            .into_iter()
            .map(|revision_id| ExportItemRequest {
                revision_id,
                path: None,
            })
            .collect()
    } else {
        request.items.clone()
    };
    // 직접 정한 경로를 먼저 차지하게 하고, 자동 이름은 겹치지 않게 번호를 붙인다.
    let mut taken = HashSet::new();
    for path in requested.iter().filter_map(|i| i.path.as_deref()) {
        check_relative(path)?;
        if !taken.insert(path.to_lowercase()) {
            return Err(path_error(format!("{path}: 같은 경로가 두 번 있습니다")));
        }
    }
    requested
        .into_iter()
        .map(|item| {
            let r = revision::get(db, &item.revision_id)?;
            if !asset::in_project(db, &r.asset_id, &request.project_id)? {
                return Err(AppError::new(ErrorCode::NotFound).with_detail(&r.id));
            }
            if r.state != RevisionState::Approved {
                return Err(AppError::new(ErrorCode::NotApproved).with_detail(&r.file_name));
            }
            let (name, category) = asset::label(db, &r.asset_id)?;
            let ext = extension(&r)?;
            let path = match item.path {
                Some(path) if !path.to_lowercase().ends_with(ext) => {
                    return Err(path_error(format!("{path}: 확장자는 {ext}여야 합니다")));
                }
                Some(path) => path,
                None => {
                    let base = format!("{}/{}", category.as_str(), safe_file_name(&name));
                    let numbered = (2..).map(|n| format!("{base}_{n}{ext}"));
                    let mut names = std::iter::once(format!("{base}{ext}")).chain(numbered);
                    names
                        .find(|p| taken.insert(p.to_lowercase()))
                        .unwrap_or_default()
                }
            };
            let sheet_path = revision::sheet(db, &r.id)?
                .map(|_| format!("{}.json", &path[..path.len() - ext.len()]));
            if sheet_path
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case(MANIFEST))
            {
                return Err(path_error(format!("{path}: 앱이 쓰는 이름입니다")));
            }
            let rights = rights_in(db, &r.id)?;
            Ok(ExportPlanItem {
                revision_id: r.id,
                asset_id: r.asset_id,
                asset_name: name,
                path,
                sheet_path,
                rights,
            })
        })
        .collect()
}

/// 그림은 PNG로, 소리는 OGG로만 내보낸다.
fn extension(r: &Revision) -> Result<&'static str> {
    match (r.width, &r.audio) {
        (Some(_), _) => Ok(".png"),
        (None, Some(_)) if r.format == "ogg" => Ok(".ogg"),
        _ => Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
            "{}: 그림이나, OGG로 바꾼 소리만 내보낼 수 있습니다",
            r.file_name
        ))),
    }
}

/// 폴더 안의 항목을 찾는다. 경로 중간에 링크나 정션이 있으면 거부한다.
fn look_up(root: &Path, relative: &str) -> Result<Option<fs::Metadata>> {
    let mut path = root.to_path_buf();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if meta.file_type().is_symlink() {
            return Err(path_error(format!("{relative}: '{part}'은(는) 링크입니다")));
        }
        if parts.peek().is_none() {
            return Ok(Some(meta));
        }
        if !meta.is_dir() {
            return Err(path_error(format!(
                "{relative}: '{part}'은(는) 폴더가 아닙니다"
            )));
        }
    }
    Ok(None)
}

/// 이미 있는 파일의 크기와 수정 시각.
fn inspect(root: &Path, relative: &str) -> Result<Option<(u64, u128)>> {
    let Some(meta) = look_up(root, relative)? else {
        return Ok(None);
    };
    if meta.is_dir() {
        return Err(path_error(format!(
            "{relative}: 같은 이름의 폴더가 있습니다"
        )));
    }
    let time = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(Some((meta.len(), time.as_nanos())))
}

/// 확인받은 계획을 실행하고 내보내기 ID를 돌려준다.
pub fn run(
    lib: &Library,
    request: &ExportRequest,
    plan_hash: &str,
    overwrite: bool,
    item: &Item,
) -> Result<String> {
    run_with(lib, request, plan_hash, overwrite, item, &|_| {
        item.cancel.check()
    })
}

/// `after`는 파일을 하나 옮길 때마다 부른다. 오류를 돌려주면 모두 되돌린다.
fn run_with(
    lib: &Library,
    request: &ExportRequest,
    plan_hash: &str,
    overwrite: bool,
    item: &Item,
    after: &dyn Fn(usize) -> Result<()>,
) -> Result<String> {
    let root = target_root(lib, &request.target_dir)?;
    recover(lib, &root)?;
    let plan = plan(lib, request)?;
    if plan.blocked {
        return Err(ErrorCode::RightsBlocked.into());
    }
    if plan.plan_hash != plan_hash {
        return Err(ErrorCode::PlanChanged.into());
    }
    if !plan.conflicts.is_empty() && !overwrite {
        return Err(AppError::new(ErrorCode::ExportConflict).with_detail(plan.conflicts.join(", ")));
    }

    let id = new_id();
    let mut work = Work::create(lib, &root, &id)?;
    let finished = (|| {
        let mut entries = vec![];
        for i in &plan.items {
            item.cancel.check()?;
            entries.push(write_item(lib, request, i, &mut work)?);
        }
        let notices = collect_notices(&plan);
        if !notices.is_empty() {
            work.add(NOTICES, notices_text(&notices).as_bytes())?;
        }
        let project = lib.read(|c| project::get(c, &request.project_id))?;
        let manifest = serde_json::to_vec_pretty(&json!({
            "schema": "asset-studio/manifest@1",
            "export_id": id,
            "created_at": lib.read(export::timestamp)?,
            "project": { "id": project.id, "name": project.name },
            "usage": request.usage,
            "items": entries,
            "notices": if notices.is_empty() { vec![] } else { vec![NOTICES] },
            "tools": [{ "kind": "asset-studio", "version": env!("CARGO_PKG_VERSION") }],
        }))?;
        work.add(MANIFEST, &manifest)?;
        work.move_in(after)?;
        lib.stage(item.job_id.as_deref(), &[Source::Bytes(&manifest)], &item.cancel)?.commit(
            &["json"],
            |tx, files| {
                item.succeed(tx, &JobOutput::Export { export_id: id.clone() })?;
                let run = export::NewExport {
                    id: &id,
                    project_id: &request.project_id,
                    profile: json!({ "schema_version": 1, "target": "generic", "usage": request.usage }),
                    target_dir: &request.target_dir,
                    manifest_hash: &files[0].hash,
                };
                let exported: Vec<_> = plan
                    .items
                    .iter()
                    .flat_map(|i| {
                        let mine = |f: &&Move| f.path == i.path || Some(&f.path) == i.sheet_path.as_ref();
                        work.moves.files.iter().filter(mine).map(|f| export::ExportedFile {
                            revision_id: &i.revision_id,
                            path: &f.path,
                            hash: &f.hash,
                        })
                    })
                    .collect();
                export::record(tx, &run, &exported)
            },
        )
    })();
    match finished {
        Ok(()) => work.discard(),
        Err(e) => {
            // 되돌리지 못하면 임시 폴더를 남긴다. 다음에 이 폴더로 내보낼 때 다시 시도한다.
            if let Err(undo) = work.roll_back() {
                tracing::error!(error = %undo, dir = %work.dir.display(), "내보내기를 되돌리지 못했습니다");
            }
            return Err(e);
        }
    }
    Ok(id)
}

/// 그림은 PNG로, 소리는 저장된 그대로 써 두고 manifest 항목을 만든다.
fn write_item(
    lib: &Library,
    request: &ExportRequest,
    i: &ExportPlanItem,
    work: &mut Work,
) -> Result<Value> {
    let r = lib.read(|c| revision::get(c, &i.revision_id))?;
    if let Some(audio) = &r.audio {
        let bytes = lib.read_blob(&r.hash)?;
        return entry(lib, i, work, &bytes, ("audio", json!(audio)), None);
    }
    let image = load_image(lib, &i.revision_id)?;
    // 참고 그림은 16비트 값을 지키도록 저장한 그대로 내보낸다. 모델에서 잰 것과 그림에서 짐작한 것을 구분한다.
    let nodes = r.recipe.as_ref().map_or(&[][..], |r| &r.nodes);
    let measured = match nodes.first().map(|n| &n.op) {
        Some(Op::ModelRender(view)) if view.look != RenderLook::Color => {
            Some((view.look, json!({ "provenance": "rendered", "view": view })))
        }
        Some(Op::DepthEstimate(model)) => {
            let look = match nodes.len() {
                1 => RenderLook::Depth,
                _ => RenderLook::Normal,
            };
            Some((
                look,
                json!({ "provenance": "estimated", "look": look, "depth_scale": "relative", "model": model }),
            ))
        }
        _ => None,
    };
    let png = match &measured {
        Some(_) => lib.read_blob(&r.hash)?,
        None => encode_png(&image)?,
    };
    let sheet = sheet::meta(lib, &i.revision_id)?;
    if let (Some(meta), Some(path)) = (&sheet, &i.sheet_path) {
        let name = i.path.rsplit('/').next().unwrap_or_default();
        let ase = AseSheet::new(meta, name, image.dimensions());
        work.add(path, &serde_json::to_vec_pretty(&ase)?)?;
    }
    // 기준점은 프레임 안의 자리다. 프레임의 크기가 서로 다르면 정할 수 없다.
    let size = match &sheet {
        Some(meta) => {
            let mut sizes = meta.frames.iter().map(|f| (f.width, f.height));
            let first = sizes.next().unwrap_or_default();
            if sizes.all(|s| s == first) {
                first
            } else {
                (0, 0)
            }
        }
        None => image.dimensions(),
    };
    let anchor = lib.read(|c| anchor(c, &r, &request.project_id, size))?;
    // 깊이와 표면 방향은 색이 아니라 값이다.
    let color_space = match measured.as_ref().map(|m| m.0) {
        Some(RenderLook::Depth | RenderLook::Normal) => "linear",
        _ => "srgb",
    };
    let about = json!({ "width": image.width(), "height": image.height(), "color_space": color_space, "alpha": "straight" });
    let mut entry = entry(lib, i, work, &png, ("image", about), anchor)?;
    if let Some((_, geometry)) = measured {
        entry["geometry"] = geometry;
    }
    if let Some(meta) = &sheet {
        entry["sheet"] = json!({
            "data": i.sheet_path,
            "frames": meta.frames.iter().map(|f| json!({
                "name": f.name, "rect": f.rect, "source": f.source,
                "size": [f.width, f.height], "duration_ms": f.duration_ms,
            })).collect::<Vec<_>>(),
            "tags": meta.tags,
        });
    }
    Ok(entry)
}

/// 파일 하나를 써 두고 그림과 소리에 공통인 내용을 적는다.
fn entry(
    lib: &Library,
    i: &ExportPlanItem,
    work: &mut Work,
    bytes: &[u8],
    (kind, about): (&str, Value),
    anchor: Option<Anchor>,
) -> Result<Value> {
    let hash = work.add(&i.path, bytes)?;
    let sha: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let waived = lib.read(|c| revision::waived_rules(c, &i.revision_id))?;
    Ok(json!({
        "path": i.path,
        "asset_id": i.asset_id,
        "revision_id": i.revision_id,
        "blake3": hash,
        "sha256": sha,
        "size": bytes.len(),
        kind: about,
        "anchor": anchor.map(|a| json!({ "x": a.x, "y": a.y })),
        "waived_rules": waived,
        "rights": {
            "state": i.rights.state,
            "license_ids": i.rights.license_ids,
            "problems": i.rights.problems,
        },
    }))
}

/// 결과를 만든 프리셋의 기준점. 크기가 프리셋과 다른 이미지에는 기준점이 없다.
fn anchor(
    db: &Connection,
    r: &Revision,
    project_id: &str,
    size: (u32, u32),
) -> Result<Option<Anchor>> {
    let preset = match &r.recipe {
        Some(recipe) => recipe.preset_revision_id.clone(),
        None => project::get(db, project_id)?.preset_revision_id,
    };
    let Some(id) = preset else { return Ok(None) };
    let spec = preset::get(db, &id)?.spec;
    Ok(((spec.canvas.width, spec.canvas.height) == size).then_some(spec.anchor))
}

fn collect_notices(plan: &ExportPlan) -> Vec<&Notice> {
    let mut seen = HashSet::new();
    let all = plan.items.iter().flat_map(|i| &i.rights.notices);
    all.filter(|n| seen.insert(&n.license_id)).collect()
}

fn notices_text(notices: &[&Notice]) -> String {
    let mut text = String::from("이 폴더의 에셋에 쓰인 저작물 고지\r\n");
    for n in notices {
        text += &format!("\r\n[{}]\r\n{}\r\n", n.name, n.text);
        if let Some(url) = &n.source_url {
            text += &format!("{url}\r\n");
        }
        if n.share_alike {
            text += "이 저작물로 만든 결과는 같은 조건으로 배포해야 합니다.\r\n";
        }
    }
    text
}

#[derive(Serialize, Deserialize)]
struct Moves {
    library: PathBuf,
    files: Vec<Move>,
    /// 새로 만들 폴더. 바깥쪽이 먼저다.
    dirs: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Move {
    path: String,
    hash: String,
    existed: bool,
}

/// 대상 폴더 안의 임시 폴더. `new/번호`에 새 파일, `old/번호`에 덮어쓸 파일을 둔다.
struct Work {
    root: PathBuf,
    dir: PathBuf,
    moves: Moves,
}

impl Work {
    fn create(lib: &Library, root: &Path, id: &str) -> Result<Self> {
        let dir = root.join(format!("{WORK_PREFIX}{id}"));
        fs::create_dir(&dir)?;
        fs::create_dir(dir.join("new"))?;
        fs::create_dir(dir.join("old"))?;
        let moves = Moves {
            library: fs::canonicalize(lib.root())?,
            files: vec![],
            dirs: vec![],
        };
        let work = Self {
            root: root.to_owned(),
            dir,
            moves,
        };
        work.save()?;
        Ok(work)
    }

    /// 목록을 통째로 바꿔 쓴다. 중간에 꺼져도 반쯤 쓴 목록이 남지 않는다.
    fn save(&self) -> Result<()> {
        let temp = self.dir.join("moves.tmp");
        let mut file = fs::File::create(&temp)?;
        file.write_all(&serde_json::to_vec(&self.moves)?)?;
        file.sync_all()?;
        Ok(fs::rename(temp, self.dir.join(MOVES))?)
    }

    fn slot(&self, kind: &str, i: usize) -> PathBuf {
        self.dir.join(kind).join(i.to_string())
    }

    /// 새 파일을 임시 폴더에 쓰고, 다시 읽어 확인한 해시를 돌려준다.
    fn add(&mut self, path: &str, bytes: &[u8]) -> Result<String> {
        let staged = self.slot("new", self.moves.files.len());
        let mut file = fs::File::create_new(&staged)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        let hash = blake3::hash(bytes).to_hex().to_string();
        if hash_of(&staged)? != hash {
            return Err(AppError::new(ErrorCode::BlobCorrupt).with_detail(path));
        }
        let existed = inspect(&self.root, path)?.is_some();
        self.moves.files.push(Move {
            path: path.to_owned(),
            hash: hash.clone(),
            existed,
        });
        Ok(hash)
    }

    fn move_in(&mut self, after: &dyn Fn(usize) -> Result<()>) -> Result<()> {
        for f in &self.moves.files {
            for (end, _) in f.path.match_indices('/') {
                let dir = &f.path[..end];
                if !self.root.join(dir).exists() && !self.moves.dirs.iter().any(|d| d == dir) {
                    self.moves.dirs.push(dir.to_owned());
                }
            }
        }
        self.save()?;
        after(0)?;
        for dir in &self.moves.dirs {
            fs::create_dir_all(self.root.join(dir))?;
        }
        for (i, f) in self.moves.files.iter().enumerate() {
            let target = self.root.join(&f.path);
            if f.existed {
                fs::rename(&target, self.slot("old", i))?;
            } else if target.exists() {
                // 확인한 뒤에 생긴 파일은 건드리지 않는다.
                return Err(AppError::new(ErrorCode::PlanChanged).with_detail(&f.path));
            }
            fs::rename(self.slot("new", i), &target)?;
            after(i + 1)?;
        }
        Ok(())
    }

    fn roll_back(&self) -> Result<()> {
        for (i, f) in self.moves.files.iter().enumerate().rev() {
            let (target, old) = (self.root.join(&f.path), self.slot("old", i));
            let moved = !self.slot("new", i).exists();
            if moved && target.exists() {
                if hash_of(&target)? != f.hash {
                    return Err(path_error(format!(
                        "{}: 내보낸 뒤 내용이 바뀌었습니다",
                        f.path
                    )));
                }
                fs::remove_file(&target)?;
            }
            if old.exists() {
                fs::rename(&old, &target)?;
            }
        }
        for dir in self.moves.dirs.iter().rev() {
            // 사용자가 그사이 파일을 넣었으면 폴더를 남긴다.
            let _ = fs::remove_dir(self.root.join(dir));
        }
        self.discard();
        Ok(())
    }

    fn discard(&self) {
        if let Err(e) = fs::remove_dir_all(&self.dir) {
            tracing::warn!(error = %e, dir = %self.dir.display(), "임시 폴더를 지우지 못했습니다");
        }
    }
}

fn hash_of(path: &Path) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(fs::File::open(path)?)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// 지난번에 끝내지 못한 내보내기의 흔적을 정리한다. 카탈로그에 기록이 있으면 끝난 것이다.
fn recover(lib: &Library, root: &Path) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_prefix(WORK_PREFIX) else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        // 목록이 없거나 다른 라이브러리의 것이면 건드리지 않는다.
        let Ok(bytes) = fs::read(entry.path().join(MOVES)) else {
            continue;
        };
        let moves: Moves = serde_json::from_slice(&bytes)?;
        if moves.library != fs::canonicalize(lib.root())? {
            continue;
        }
        for path in moves.files.iter().map(|f| &f.path).chain(&moves.dirs) {
            check_relative(path)?;
            look_up(root, path)?;
        }
        let work = Work {
            root: root.to_owned(),
            dir: entry.path(),
            moves,
        };
        if lib.read(|c| export::exists(c, id))? {
            work.discard();
        } else {
            work.roll_back()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{license, review, testing::Env};
    use std::process::Command;
    use studio_core::{Decision, DecisionRequest, JobKind, Recipe, SourceInfo, SourceOrigin};
    use studio_storage::job;

    struct Case {
        env: Env,
        out: PathBuf,
        id: String,
        asset: String,
    }

    fn mine() -> SourceInfo {
        SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        }
    }

    fn approve(env: &Env, id: &str) {
        let r = DecisionRequest {
            revision_id: id.into(),
            project_id: env.project.clone(),
            decision: Decision::Approved,
            note: String::new(),
            waived_rules: vec![],
        };
        review::decide(&env.lib, &r).unwrap();
    }

    /// 권리가 확인된 변환 결과 하나를 승인하고, 내보낼 빈 폴더를 만든다.
    fn case(name: &str) -> Case {
        let env = Env::new();
        let preset = env.use_preset();
        let palette = preset.spec.palette_revision_id.clone().unwrap();
        let palette = env
            .lib
            .read(|c| revision::get(c, &palette))
            .unwrap()
            .asset_id;
        license::set_source(&env.lib, &palette, &mine()).unwrap();
        let (asset, original) = env.import(name, &Env::picture(1), mine());
        let id = env.convert(&original, &Recipe::from_preset(&preset.id, &preset.spec));
        approve(&env, &id);
        let out = env.dir.path().join("내보내기 폴더");
        fs::create_dir(&out).unwrap();
        Case {
            env,
            out,
            id,
            asset,
        }
    }

    impl Case {
        fn request(&self) -> ExportRequest {
            ExportRequest {
                project_id: self.env.project.clone(),
                target_dir: self.out.to_string_lossy().into_owned(),
                usage: ExportUsage::Commercial,
                items: vec![],
            }
        }
        fn with_path(&self, path: &str) -> ExportRequest {
            let item = ExportItemRequest {
                revision_id: self.id.clone(),
                path: Some(path.into()),
            };
            ExportRequest {
                items: vec![item],
                ..self.request()
            }
        }
        fn item(&self) -> Item {
            let attempt = self
                .env
                .lib
                .write(|tx| {
                    let id = job::create(tx, JobKind::Export, Some(&self.env.project), "{}", 1)?;
                    job::begin(tx, &job::nodes(tx, &id)?[0].id)
                })
                .unwrap();
            Item {
                attempt: Some(attempt),
                ..Default::default()
            }
        }
        fn run(&self, r: &ExportRequest, overwrite: bool) -> Result<String> {
            let hash = plan(&self.env.lib, r)?.plan_hash;
            run(&self.env.lib, r, &hash, overwrite, &self.item())
        }
        /// 내보낸 폴더의 모든 파일. 경로순.
        fn files(&self) -> Vec<String> {
            let mut found = vec![];
            let mut left = vec![self.out.clone()];
            while let Some(dir) = left.pop() {
                for e in fs::read_dir(dir).unwrap() {
                    let p = e.unwrap().path();
                    if p.is_dir() {
                        left.push(p);
                    } else {
                        found.push(
                            p.strip_prefix(&self.out)
                                .unwrap()
                                .to_string_lossy()
                                .replace('\\', "/"),
                        );
                    }
                }
            }
            found.sort();
            found
        }
        fn manifest(&self) -> serde_json::Value {
            serde_json::from_slice(&fs::read(self.out.join(MANIFEST)).unwrap()).unwrap()
        }
    }

    #[test]
    fn tc_m23_01_only_approved_revisions_are_exported() {
        let c = case("투수.png");
        let (_, draft) = c.env.import("초안.png", &Env::picture(2), mine());
        let p = plan(&c.env.lib, &c.request()).unwrap();
        assert_eq!(
            p.items.iter().map(|i| &i.revision_id).collect::<Vec<_>>(),
            [&c.id]
        );
        assert_eq!(p.items[0].asset_name, "투수");

        let mut r = c.request();
        r.items = vec![ExportItemRequest {
            revision_id: draft,
            path: None,
        }];
        assert_eq!(
            plan(&c.env.lib, &r).unwrap_err().code,
            ErrorCode::NotApproved
        );
        assert_eq!(
            run(&c.env.lib, &r, "", true, &c.item()).unwrap_err().code,
            ErrorCode::NotApproved
        );

        // 계획을 세운 뒤 승인을 취소하면 내보내지 않는다.
        let r = c.with_path("a.png");
        let hash = plan(&c.env.lib, &r).unwrap().plan_hash;
        let revoke = DecisionRequest {
            revision_id: c.id.clone(),
            project_id: c.env.project.clone(),
            decision: Decision::Revoked,
            note: String::new(),
            waived_rules: vec![],
        };
        review::decide(&c.env.lib, &revoke).unwrap();
        assert_eq!(
            run(&c.env.lib, &r, &hash, true, &c.item())
                .unwrap_err()
                .code,
            ErrorCode::NotApproved
        );
        assert_eq!(
            plan(&c.env.lib, &c.request()).unwrap_err().code,
            ErrorCode::InvalidInput,
            "내보낼 것이 없다"
        );
        assert!(c.files().is_empty());
    }

    #[test]
    fn tc_m23_02_manifest_matches_files_by_independent_check() {
        let c = case("투수.png");
        let id = c.run(&c.request(), false).unwrap();
        assert_eq!(c.files(), [MANIFEST, "character/투수.png"]);
        let m = c.manifest();
        assert_eq!(m["export_id"], id.as_str());
        let item = &m["items"][0];
        let saved = c.env.lib.read(|c2| revision::get(c2, &c.id)).unwrap();
        assert_eq!(
            item["blake3"],
            saved.hash.as_str(),
            "변환 결과는 바이트까지 그대로 나간다"
        );
        assert_eq!(item["anchor"], serde_json::json!({ "x": 64, "y": 116 }));
        assert_eq!(item["rights"]["state"], "cleared");
        assert_eq!(
            (c.env.count("export_run"), c.env.count("export_item")),
            (1, 1)
        );

        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/verify_export.py"
        );
        let check = || {
            let out = Command::new("python")
                .args(["-I", script])
                .arg(&c.out)
                .output();
            let out = out.expect("이 검사에는 python이 필요합니다");
            (
                out.status.success(),
                String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned(),
            )
        };
        let (ok, message) = check();
        assert!(ok, "{message}");
        // 검사 스크립트가 실제로 차이를 찾는지도 확인한다.
        let path = c.out.join(MANIFEST);
        let good = fs::read_to_string(&path).unwrap();
        for (from, to) in [
            ("\"cleared\"", "\"ok\""),
            ("\"usage\"", "\"use\""),
            ("\"y\": 116", "\"y\": \"1\""),
        ] {
            assert!(good.contains(from), "{from}");
            fs::write(&path, good.replace(from, to)).unwrap();
            assert!(!check().0, "{to}");
        }
        fs::write(&path, &good).unwrap();
        assert!(check().0);
        let png = c.out.join("character/투수.png");
        let mut bytes = fs::read(&png).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&png, bytes).unwrap();
        assert!(!check().0);
    }

    #[test]
    fn tc_m23_03_bad_paths_and_junctions_are_refused() {
        let c = case("투수.png");
        for bad in ["../탈출.png", "CON.png", "C:/a.png", "a.exe"] {
            let e = plan(&c.env.lib, &c.with_path(bad)).unwrap_err();
            assert_eq!(e.code, ErrorCode::ExportPathInvalid, "{bad}");
        }
        let elsewhere = c.env.dir.path().join("밖");
        fs::create_dir(&elsewhere).unwrap();
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([c.out.join("link"), elsewhere.clone()])
            .output()
            .unwrap();
        assert!(made.status.success());
        let e = plan(&c.env.lib, &c.with_path("link/a.png")).unwrap_err();
        assert_eq!(e.code, ErrorCode::ExportPathInvalid);
        assert!(fs::read_dir(&elsewhere).unwrap().next().is_none());

        for target in ["없는 폴더", "lib", "lib/blobs"] {
            let target_dir = c.env.dir.path().join(target).to_string_lossy().into_owned();
            let e = plan(
                &c.env.lib,
                &ExportRequest {
                    target_dir,
                    ..c.request()
                },
            )
            .unwrap_err();
            assert_eq!(e.code, ErrorCode::ExportPathInvalid, "{target}");
        }
        let e = plan(
            &c.env.lib,
            &ExportRequest {
                target_dir: "상대".into(),
                ..c.request()
            },
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::ExportPathInvalid);
    }

    #[test]
    fn tc_m23_03_existing_files_need_confirmation() {
        let c = case("투수.png");
        fs::write(c.out.join("a.png"), "기존").unwrap();
        fs::write(c.out.join("남의 파일.txt"), "그대로").unwrap();
        let r = c.with_path("A.png");
        let p = plan(&c.env.lib, &r).unwrap();
        assert_eq!(
            p.conflicts,
            ["A.png"],
            "대소문자만 다른 이름도 같은 파일이다"
        );
        let e = run(&c.env.lib, &r, &p.plan_hash, false, &c.item()).unwrap_err();
        assert_eq!(e.code, ErrorCode::ExportConflict);
        assert_eq!(fs::read_to_string(c.out.join("a.png")).unwrap(), "기존");

        // 확인한 뒤에 파일이 바뀌었으면 다시 확인받는다.
        fs::write(c.out.join("a.png"), "그사이 바뀜").unwrap();
        let e = run(&c.env.lib, &r, &p.plan_hash, true, &c.item()).unwrap_err();
        assert_eq!(e.code, ErrorCode::PlanChanged);
        c.run(&r, true).unwrap();
        assert_eq!(c.files().len(), 3, "{:?}", c.files());
        assert_eq!(
            fs::read_to_string(c.out.join("남의 파일.txt")).unwrap(),
            "그대로"
        );

        // 두 번째 내보내기에서는 이전 manifest도 확인 대상이다.
        assert_eq!(plan(&c.env.lib, &r).unwrap().conflicts, ["A.png", MANIFEST]);
    }

    #[test]
    fn unclear_rights_block_commercial_use_only() {
        let c = case("투수.png");
        license::set_source(&c.env.lib, &c.asset, &Env::source(SourceOrigin::Unknown)).unwrap();
        let p = plan(&c.env.lib, &c.request()).unwrap();
        assert_eq!(p.items[0].rights.problems[0].missing, ["license"]);
        assert!(p.blocked);
        assert_eq!(
            c.run(&c.request(), true).unwrap_err().code,
            ErrorCode::RightsBlocked
        );
        assert!(c.files().is_empty());

        let r = ExportRequest {
            usage: ExportUsage::NonCommercial,
            ..c.request()
        };
        assert!(!plan(&c.env.lib, &r).unwrap().blocked);
        c.run(&r, false).unwrap();
        let m = c.manifest();
        assert_eq!(m["usage"], "non_commercial");
        assert_eq!(m["items"][0]["rights"]["state"], "unknown");
        assert_eq!(
            m["items"][0]["rights"]["problems"][0]["missing"][0],
            "license"
        );
    }

    #[test]
    fn notices_are_written_once_per_license() {
        let c = case("투수.png");
        let terms = studio_core::LicenseTerms {
            name: "CC BY-SA 4.0".into(),
            spdx: Some("CC-BY-SA-4.0".into()),
            source_url: Some("https://example.com/a".into()),
            creator: Some("Kim".into()),
            commercial_use: studio_core::Permission::Yes,
            modification: studio_core::Permission::Yes,
            attribution_text: Some("투수 by Kim".into()),
            share_alike: true,
            terms_captured_at: None,
        };
        license::add(&c.env.lib, &terms, None, std::slice::from_ref(&c.asset)).unwrap();
        c.run(&c.request(), false).unwrap();
        assert_eq!(c.files(), [MANIFEST, "character/투수.png", NOTICES]);
        let text = fs::read_to_string(c.out.join(NOTICES)).unwrap();
        assert_eq!(text.matches("투수 by Kim").count(), 1);
        assert!(text.contains("https://example.com/a") && text.contains("같은 조건"));
        assert_eq!(c.manifest()["notices"][0], NOTICES);
    }

    #[test]
    fn same_names_get_numbers_and_asked_duplicates_fail() {
        let c = case("투수.png");
        let preset = c
            .env
            .lib
            .read(|t| studio_storage::project::get(t, &c.env.project))
            .unwrap();
        let spec = c
            .env
            .lib
            .read(|t| studio_storage::preset::get(t, &preset.preset_revision_id.unwrap()))
            .unwrap();
        let (_, original) = c.env.import("투수.png", &Env::picture(7), mine());
        let second = c
            .env
            .convert(&original, &Recipe::from_preset(&spec.id, &spec.spec));
        approve(&c.env, &second);
        let p = plan(&c.env.lib, &c.request()).unwrap();
        let paths: Vec<_> = p.items.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["character/투수.png", "character/투수_2.png"]);

        let mut r = c.with_path("a.png");
        r.items.push(ExportItemRequest {
            revision_id: second,
            path: Some("A.PNG".into()),
        });
        assert_eq!(
            plan(&c.env.lib, &r).unwrap_err().code,
            ErrorCode::ExportPathInvalid
        );
    }

    #[test]
    fn leftovers_of_another_library_are_left_alone() {
        let c = case("투수.png");
        let left = c.out.join(format!("{WORK_PREFIX}other"));
        fs::create_dir(&left).unwrap();
        fs::write(
            left.join(MOVES),
            r#"{"library":"D:/다른 곳","files":[],"dirs":[]}"#,
        )
        .unwrap();
        c.run(&c.request(), false).unwrap();
        assert!(left.join(MOVES).exists());
    }

    /// 파일을 옮기는 도중 어디서 실패하든 폴더가 원래대로 돌아와야 한다.
    #[test]
    fn failure_while_moving_restores_the_folder() {
        for killed in [false, true] {
            for step in 0..4 {
                let c = case("투수.png");
                fs::write(c.out.join("a.png"), "기존").unwrap();
                let mut r = c.with_path("a.png");
                r.items[0].path = Some("새 폴더/b.png".into());
                let (_, other) = c.env.import("다른.png", &Env::picture(3), mine());
                let project = c
                    .env
                    .lib
                    .read(|t| studio_storage::project::get(t, &c.env.project))
                    .unwrap();
                let preset = c
                    .env
                    .lib
                    .read(|t| studio_storage::preset::get(t, &project.preset_revision_id.unwrap()));
                let preset = preset.unwrap();
                let other = c
                    .env
                    .convert(&other, &Recipe::from_preset(&preset.id, &preset.spec));
                approve(&c.env, &other);
                r.items.push(ExportItemRequest {
                    revision_id: other,
                    path: Some("a.png".into()),
                });

                let hash = plan(&c.env.lib, &r).unwrap().plan_hash;
                let run_until = || {
                    run_with(&c.env.lib, &r, &hash, true, &c.item(), &|done| match (
                        done == step,
                        killed,
                    ) {
                        (true, true) => panic!("프로세스가 여기서 끝난 것처럼 정리하지 않는다"),
                        (true, false) => Err(ErrorCode::Cancelled.into()),
                        _ => Ok(()),
                    })
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run_until));
                assert!(if killed {
                    result.is_err()
                } else {
                    result.unwrap().is_err()
                });
                if killed {
                    // 다시 실행하면 남은 흔적을 정리하고 처음부터 끝낸다.
                    run(&c.env.lib, &r, &hash, true, &c.item()).unwrap();
                    assert_eq!(c.files(), ["a.png", MANIFEST, "새 폴더/b.png"], "{step}");
                    assert_ne!(fs::read(c.out.join("a.png")).unwrap(), "기존".as_bytes());
                } else {
                    assert_eq!(c.files(), ["a.png"], "{step}");
                    assert_eq!(fs::read_to_string(c.out.join("a.png")).unwrap(), "기존");
                    assert!(!c.out.join("새 폴더").exists());
                }
                assert_eq!(c.env.count("export_run"), u32::from(killed));
            }
        }
    }
}
