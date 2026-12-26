use std::{
    fs::{self, File},
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

use studio_adapters::ffmpeg;
use studio_core::{
    AppError, Category, ErrorCode, ImportOptions, ImportOutcome, ImportReport, JobOutput,
    MediaKind, Result, SupportGrade,
};
use studio_processing::{
    Limits, Probe,
    atlas::read_sheet,
    dimensions, dimensions_in, image_memory, links, mesh,
    probe::{HEADER_BYTES, canonical, needs_full_read, probe},
};
use studio_storage::{Library, Source, asset};

use crate::{
    Item,
    bundle::{Part, Unit, linked},
    scheduler::Amounts,
    sound, turntable,
};

/// 경로가 길면 Windows 파일 창은 `그림20~1.png` 같은 짧은 이름을 준다. 원래 이름으로 바꾼다.
pub fn long_path(path: PathBuf) -> PathBuf {
    if !path.to_string_lossy().contains('~') {
        return path;
    }
    let Ok(full) = fs::canonicalize(&path) else {
        return path;
    };
    match full.to_string_lossy().strip_prefix(r"\\?\") {
        Some(plain) if !plain.starts_with("UNC") => plain.into(),
        _ => path,
    }
}

/// ZIP 안의 그림 크기를 알아낼 때 읽는 길이.
const HEAD: u64 = 1 << 20;

/// 3D 파일을 읽는 동안 쓰는 메모리가 파일 크기의 몇 배인가. 재 보니 OBJ가 5배로 가장 많았고, 안을
/// 압축한 FBX는 더 쓸 수 있어 넉넉히 잡았다.
const MODEL_COPIES: u64 = 8;

/// 가져오는 데 필요한 자원. 이미지와 3D 파일은 풀어서 검사하고 나머지는 조금씩 복사만 한다. 묶음은 파일을
/// 하나씩 검사하므로 가장 큰 것만 센다. 3D 파일은 함께 쓰는 파일도 통째로 읽는다.
pub fn need(unit: &Unit) -> Amounts {
    let one = |part: &Part| {
        let limits = Limits::default();
        let size = match part.entry {
            None => dimensions(&part.path, &limits),
            Some(_) => {
                let head = part.head(HEAD).unwrap_or_default();
                dimensions_in(Cursor::new(head), &limits)
            }
        };
        size.map_or(0, |size| part.size().unwrap_or(0) + image_memory(size))
    };
    let bytes = |part: &Part| part.size().map_or(0, |n| n.min(mesh::MAX_BYTES));
    let model = match mesh::readable(canonical(&unit.main.ext())) {
        true => bytes(&unit.main) * MODEL_COPIES + unit.with.iter().map(bytes).sum::<u64>(),
        false => 0,
    };
    Amounts::memory(unit.parts().map(one).fold(model, u64::max))
}

/// 파일 하나나 묶음 하나를 가져온다. 파일이 잘못된 경우는 보고서의 `error`로, 라이브러리 문제와
/// 취소는 `Err`로 돌려준다. 앞의 경우에는 나머지 파일을 계속 처리할 수 있다. `ffmpeg`가 없으면 소리는
/// 길이를 읽지 않고 보관만 한다.
pub fn import_file(
    lib: &Library,
    unit: &Unit,
    options: &ImportOptions,
    ffmpeg: Option<&Path>,
    item: &Item,
) -> Result<ImportReport> {
    let mut report = ImportReport {
        file_name: unit.main.file_name().to_owned(),
        outcome: ImportOutcome::Rejected,
        asset_id: None,
        format: "bin".into(),
        grade: SupportGrade::Store,
        width: None,
        height: None,
        warnings: vec![],
        error: unit.problem.clone(),
    };
    let limits = Limits::default();
    if report.error.is_none() {
        report.error = unit.parts().find_map(|p| p.check(&limits).err());
    }
    if report.error.is_some() {
        return Ok(report);
    }

    // 먼저 복사하고 사본을 검사한다. 검사하는 사이 원본이 바뀌어도 결과가 어긋나지 않는다.
    let sources: Vec<_> = unit.parts().map(|p| Source::Open(p)).collect();
    let mut staged = lib.stage(item.job_id.as_deref(), &sources, &item.cancel)?;
    let mut found = probe_file(&staged.path(0), &report.file_name, &limits)?;
    item.cancel.check()?;
    let sound = sound::readable(&found.format);
    let video = turntable::readable(&found.format);
    if sound || video {
        let (path, format, cancel) = (&staged.path(0), &found.format, &item.cancel);
        let read = match ffmpeg {
            Some(exe) if sound => {
                ffmpeg::probe(exe, path, format, cancel).map(|a| sound::media(&a))
            }
            Some(exe) => {
                ffmpeg::probe_video(exe, path, format, cancel).map(|v| turntable::media(&v))
            }
            None => Err(
                AppError::new(ErrorCode::ToolMissing).with_detail(match sound {
                    true => "FFmpeg가 있어야 소리의 길이를 읽고 OGG로 바꿀 수 있습니다",
                    false => "FFmpeg가 있어야 영상에서 그림을 꺼낼 수 있습니다",
                }),
            ),
        };
        item.cancel.check()?;
        match read {
            Ok(media) => {
                (found.grade, found.error) = (SupportGrade::Transform, None);
                found.meta = media.meta;
            }
            Err(e) => found.error = Some(e),
        }
    }
    if mesh::readable(&found.format) {
        let beside = |link: &str| {
            let names = unit.with.iter().map(|p| p.name.as_str());
            let at = linked(&unit.main.name, link, names)?;
            read_model(&staged.path(at + 1)).ok()
        };
        match mesh::probe(&found.format, &read_model(&staged.path(0))?, &beside) {
            Ok(model) => {
                (found.grade, found.error) = (SupportGrade::Preview, None);
                found.meta = serde_json::json!({ "schema_version": 1, "model": model });
            }
            Err(e) => found.error = Some(e),
        }
        item.cancel.check()?;
    }
    report.format = found.format;
    report.grade = found.grade;
    report.width = found.width;
    report.height = found.height;
    report.warnings = found.warnings;
    report.error = found.error;
    // 소리와 영상, 다른 파일을 가리키는 형식은 읽지 못해도 무엇인지 알므로 묻지 않고 보관한다.
    let keep =
        options.keep_unreadable || sound || video || links::bytes_to_read(&report.format).is_some();
    if let Some(e) = &report.error
        && (!keep || e.code == ErrorCode::FileEmpty)
    {
        return Ok(report);
    }

    let mut formats = vec![report.format.clone()];
    let mut absent = unit.missing.clone();
    for (i, part) in unit.with.iter().enumerate() {
        let found = probe_file(&staged.path(i + 1), part.file_name(), &limits)?;
        item.cancel.check()?;
        formats.push(found.format);
        if found
            .error
            .is_some_and(|e| e.code != ErrorCode::FormatUnsupported)
        {
            absent.push(part.name.clone());
        }
    }
    if !absent.is_empty() {
        report
            .warnings
            .push(AppError::new(ErrorCode::SidecarMissing).with_detail(absent.join(", ")));
    }
    let mut has_sheet = false;
    if let (Some(size), Some(i)) = (
        report.width.zip(report.height),
        unit.with.iter().position(|p| p.ext() == "json"),
    ) {
        match read_sheet(&fs::read(staged.path(i + 1))?, size) {
            Some(Ok(meta)) => {
                staged.add(&serde_json::to_vec(&meta)?)?;
                formats.push("json".into());
                has_sheet = true;
            }
            Some(Err(e)) => {
                report
                    .warnings
                    .push(
                        AppError::new(ErrorCode::PartlySupported).with_detail(format!(
                            "시트 정보 {}. {}",
                            unit.with[i].name,
                            e.detail.unwrap_or_default()
                        )),
                    )
            }
            None => {}
        }
    }

    let media = asset::MediaMeta {
        kind: found.kind,
        width: found.width,
        height: found.height,
        meta: found.meta,
    };
    // 여러 파일에 같은 분류를 고르므로, 내용으로 확실히 아는 팔레트와 소리는 따로 분류한다.
    let category = match media.kind {
        MediaKind::Palette => Category::Palette,
        MediaKind::Audio => Category::Audio,
        _ => options.category,
    };
    let formats: Vec<_> = formats.iter().map(String::as_str).collect();
    item.wait_turn()?;
    staged.commit(&formats, |tx, files| {
        let (main, rest) = files.split_first().ok_or(ErrorCode::Internal)?;
        let with: Vec<_> = unit
            .with
            .iter()
            .zip(rest)
            .map(|(part, file)| (part.name.as_str(), file.hash.as_str()))
            .collect();
        // 이미 있는 파일도, 예전에는 읽지 못했지만 지금은 읽을 수 있으면 정보를 새로 적는다.
        asset::insert_media(tx, &main.hash, &media)?;
        if let Some(id) = asset::find_original(tx, &options.project_id, &main.hash, &with)? {
            report.outcome = ImportOutcome::Duplicate;
            report.asset_id = Some(id);
            return item.succeed(tx, &JobOutput::Import(report.clone()));
        }
        let issues: Vec<_> = report.warnings.iter().chain(&report.error).collect();
        let id = asset::insert_original(
            tx,
            &asset::NewOriginal {
                project_id: &options.project_id,
                category,
                file_name: &unit.main.name,
                hash: &main.hash,
                with: &with,
                sheet: rest.last().filter(|_| has_sheet).map(|f| f.hash.as_str()),
                source: &options.source,
                original_path: &unit.main.origin(),
                detail: serde_json::json!({ "issues": issues, "missing": unit.missing }),
            },
        )?;
        report.outcome = if report.error.is_none() {
            ImportOutcome::Imported
        } else {
            ImportOutcome::StoredOnly
        };
        report.asset_id = Some(id);
        item.succeed(tx, &JobOutput::Import(report.clone()))
    })?;
    Ok(report)
}

/// 상한보다 한 바이트까지 더 읽어, 넘는 파일을 통째로 읽지 않고도 알아챈다.
fn read_model(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    File::open(path)?
        .take(mesh::MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn probe_file(path: &Path, name: &str, limits: &Limits) -> Result<Probe> {
    let mut file = File::open(path)?;
    let mut bytes = vec![];
    file.by_ref()
        .take(HEADER_BYTES as u64)
        .read_to_end(&mut bytes)?;
    if needs_full_read(&bytes, name) {
        file.read_to_end(&mut bytes)?;
    }
    Ok(probe(&bytes, name, limits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle;
    use studio_core::{SourceInfo, SourceOrigin};
    use studio_processing::{Rgba, RgbaImage, encode_png};
    use studio_storage::project;

    struct Env {
        dir: tempfile::TempDir,
        lib: Library,
    }

    impl Env {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let lib = Library::create(&dir.path().join("lib")).unwrap();
            Self { dir, lib }
        }
        fn options(&self) -> ImportOptions {
            let project = self
                .lib
                .write(|tx| project::create(tx, "시험", ""))
                .unwrap();
            ImportOptions {
                project_id: project.id,
                category: Category::Character,
                source: SourceInfo {
                    origin: SourceOrigin::SelfMade,
                    url: None,
                    creator: Some("나".into()),
                    tool: None,
                    tool_version: None,
                },
                keep_unreadable: false,
            }
        }
        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            path
        }
        fn count(&self, table: &str) -> i64 {
            let sql = format!("SELECT count(*) FROM {table}");
            self.lib
                .read(|c| Ok(c.query_row(&sql, [], |r| r.get(0))?))
                .unwrap()
        }
        fn import(&self, path: &Path, o: &ImportOptions) -> ImportReport {
            import_file(
                &self.lib,
                &path.to_owned().into(),
                o,
                None,
                &Item::default(),
            )
            .unwrap()
        }
    }

    fn picture() -> Vec<u8> {
        encode_png(&RgbaImage::from_fn(8, 6, |x, y| {
            Rgba([x as u8, y as u8, 3, 255])
        }))
        .unwrap()
    }

    #[test]
    fn tc_m24_05_short_names_become_real_names() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("a long picture name.png");
        fs::write(&real, b"x").unwrap();
        let short = dir.path().join("ALONGP~1.PNG");
        if !short.exists() {
            return; // 짧은 이름을 만들지 않는 드라이브
        }
        let found = long_path(short);
        assert_eq!(found.file_name(), real.file_name());
        assert!(!found.to_string_lossy().starts_with(r"\\?\"));

        let plain = dir.path().join("없는~파일.png");
        assert_eq!(long_path(plain.clone()), plain, "없는 파일은 그대로 둔다");
    }

    #[test]
    fn tc_m02_02_original_bytes_are_untouched() {
        let env = Env::new();
        let bytes = picture();
        let path = env.file("원화 1.png", &bytes);
        let before = blake3::hash(&bytes).to_hex().to_string();
        let r = env.import(&path, &env.options());
        assert_eq!(
            (r.outcome, r.width, r.height),
            (ImportOutcome::Imported, Some(8), Some(6))
        );
        assert_eq!(
            blake3::hash(&fs::read(&path).unwrap()).to_hex().as_str(),
            before
        );
        assert_eq!(env.lib.read_blob(&before).unwrap(), bytes);

        let (name, rel, origin, rights): (String, String, String, String) = env
            .lib
            .read(|c| {
                Ok(c.query_row(
                    "SELECT display_name, rel_path, r.origin, rights_state FROM asset a
                     JOIN revision r ON r.asset_id = a.id JOIN revision_file f ON f.revision_id = r.id",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?)
            })
            .unwrap();
        assert_eq!(
            (name.as_str(), rel.as_str(), origin.as_str()),
            ("원화 1", "원화 1.png", "original")
        );
        assert_eq!(rights, "cleared", "제작자를 적은 자체 제작물");
    }

    #[test]
    fn rights_stay_unknown_without_a_stated_origin() {
        let env = Env::new();
        let mut o = env.options();
        o.source.origin = SourceOrigin::Unknown;
        env.import(&env.file("a.png", &picture()), &o);
        let state: String = env
            .lib
            .read(|c| Ok(c.query_row("SELECT rights_state FROM asset", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(state, "unknown");
    }

    #[test]
    fn tc_m02_03_one_blob_two_projects() {
        let env = Env::new();
        let path = env.file("a.png", &picture());
        env.import(&path, &env.options());
        env.import(&path, &env.options());
        assert_eq!((env.count("blob"), env.count("project_asset")), (1, 2));
    }

    #[test]
    fn same_file_twice_in_one_project_is_reported_not_duplicated() {
        let env = Env::new();
        let path = env.file("a.png", &picture());
        let o = env.options();
        let first = env.import(&path, &o);
        let second = env.import(&path, &o);
        assert_eq!(second.outcome, ImportOutcome::Duplicate);
        assert_eq!(second.asset_id, first.asset_id);
        assert_eq!(env.count("asset"), 1);
    }

    #[test]
    fn a_file_kept_before_its_format_was_supported_becomes_usable() {
        let env = Env::new();
        let bytes = include_bytes!("../../../tests/fixtures/layered/ball.psd");
        let path = env.file("공.psd", bytes);
        let o = env.options();
        env.import(&path, &o);
        env.lib
            .write(|tx| {
                tx.execute(
                    "UPDATE media_meta SET width = NULL, meta_json = '{}', probe_version = 1",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(env.import(&path, &o).outcome, ImportOutcome::Duplicate);
        let read = |c: &studio_storage::rusqlite::Connection| {
            Ok(c.query_row(
                "SELECT width, meta_json ->> '$.layers' FROM media_meta",
                [],
                |r| Ok((r.get::<_, Option<u32>>(0)?, r.get::<_, Option<u32>>(1)?)),
            )?)
        };
        assert_eq!(env.lib.read(read).unwrap(), (Some(64), Some(2)));
    }

    /// ZIP 하나를 가져온다.
    fn import_zip(env: &Env, files: &[(&str, &[u8])], o: &ImportOptions) -> Vec<ImportReport> {
        let zip = env.file("팩.zip", &bundle::tests::zip(files));
        bundle::scan(vec![zip])
            .iter()
            .map(|u| import_file(&env.lib, u, o, None, &Item::default()).unwrap())
            .collect()
    }

    fn detail(env: &Env, r: &ImportReport) -> studio_core::AssetDetail {
        let id = r.asset_id.as_deref().unwrap();
        env.lib.read(|c| asset::detail(c, id)).unwrap()
    }

    #[test]
    fn tc_m02_06_a_bundle_becomes_one_asset() {
        let env = Env::new();
        let o = env.options();
        let done = import_zip(&env, bundle::tests::PACK, &o);
        let kinds: Vec<_> = done
            .iter()
            .map(|r| (r.file_name.as_str(), r.outcome))
            .collect();
        assert_eq!(
            kinds,
            [
                ("town.tmx", ImportOutcome::StoredOnly),
                ("ball.gltf", ImportOutcome::StoredOnly),
                ("run.png", ImportOutcome::Rejected),
                ("solo.png", ImportOutcome::Rejected),
            ],
            "그림이 아닌 .png는 거부한다"
        );
        let map = detail(&env, &done[0]);
        assert_eq!(
            (map.row.name.as_str(), map.missing_files.len()),
            ("town", 0)
        );
        assert_eq!(map.files, ["tiles/img/Town.PNG", "tiles/town.tsx"]);
        assert_eq!(map.revisions[0].file_name, "maps/town.tmx");
        assert!(
            map.original_path
                .unwrap()
                .ends_with("팩.zip/game/maps/town.tmx")
        );
        let ball = detail(&env, &done[1]);
        assert_eq!(ball.missing_files, ["../../x.png", "C:/x.png"]);
        assert_eq!(done[1].warnings[0].code, ErrorCode::SidecarMissing);

        // 같은 묶음은 한 번만, 함께 쓰는 파일이 다르면 따로 등록한다.
        assert_eq!(
            import_zip(&env, bundle::tests::PACK, &o)[0].outcome,
            ImportOutcome::Duplicate
        );
        let mut other = bundle::tests::PACK[..3].to_vec();
        other[2].1 = b"new";
        assert_eq!(
            import_zip(&env, &other, &o)[0].outcome,
            ImportOutcome::StoredOnly
        );
        assert_eq!(env.count("asset"), 3);
    }

    #[test]
    fn tc_m07_01_models_are_imported_with_their_facts() {
        let model = |name: &str| fs::read(format!("../../tests/fixtures/model/{name}")).unwrap();
        let (gltf, bin, png) = (model("robot.gltf"), model("robot.bin"), model("robot.png"));
        let (fbx, obj, mtl) = (model("robot.fbx"), model("robot.obj"), model("robot.mtl"));
        let env = Env::new();
        let o = env.options();
        let facts = |r: &ImportReport| {
            let d = detail(&env, r);
            (d.revisions[0].model.clone().unwrap(), d.files)
        };

        // 정점이 든 파일이 없으면 크기만 모른다. 나중에 함께 가져오면 채운다.
        let alone = import_zip(&env, &[("m/robot.gltf", &gltf)], &o).remove(0);
        assert_eq!(
            (alone.outcome, alone.grade),
            (ImportOutcome::Imported, SupportGrade::Preview)
        );
        assert_eq!(alone.warnings[0].code, ErrorCode::SidecarMissing);
        assert_eq!(facts(&alone).0.size, None);
        let pack: &[(&str, &[u8])] = &[
            ("m/robot.gltf", &gltf),
            ("m/robot.bin", &bin),
            ("m/robot.png", &png),
        ];
        let whole = import_zip(&env, pack, &o).remove(0);
        assert_eq!(whole.warnings, []);
        let (info, files) = facts(&whole);
        assert_eq!(files, ["robot.bin", "robot.png"]);
        assert_eq!((info.triangles, info.clips.len()), (24, 2));
        assert!(info.size.is_some() && facts(&alone).0.size.is_some());

        // OBJ의 재질 파일과 FBX의 그림도 한 에셋이 된다.
        let pack: &[(&str, &[u8])] = &[
            ("robot.obj", &obj),
            ("robot.mtl", &mtl),
            ("robot.png", &png),
        ];
        let (info, files) = facts(&import_zip(&env, pack, &o)[0]);
        assert_eq!((info.textures, files.len()), (1, 2));
        let pack: &[(&str, &[u8])] = &[("robot.fbx", &fbx), ("robot.png", &png)];
        let (info, files) = facts(&import_zip(&env, pack, &o)[0]);
        assert_eq!((info.bones, files.len()), (2, 1));
    }

    #[test]
    fn models_ask_for_memory_for_the_files_beside_them_too() {
        let env = Env::new();
        let part = |name: &str, size: usize| Part {
            path: env.file(name, &vec![0; size]),
            name: name.into(),
            entry: None,
        };
        let unit = |with| Unit {
            label: String::new(),
            main: part("a.gltf", 1000),
            with,
            missing: vec![],
            problem: None,
        };
        let alone = need(&unit(vec![])).memory;
        let beside = need(&unit(vec![part("a.bin", 5000)])).memory;
        assert!(alone >= 6000, "OBJ는 파일의 다섯 배를 넘게 쓴다: {alone}");
        assert!(beside >= alone + 5000, "{beside}");
        let vrm = Unit {
            main: part("a.vrm", 1000),
            ..unit(vec![])
        };
        assert_eq!(need(&vrm).memory, alone);
    }

    #[test]
    fn a_broken_model_is_kept_with_the_reason() {
        let env = Env::new();
        let path = env.file("반쪽.glb", b"glTF\x02\0\0\0\xff\0\0\0");
        let r = env.import(&path, &env.options());
        assert_eq!(
            (r.outcome, r.error.unwrap().code),
            (ImportOutcome::StoredOnly, ErrorCode::FileTruncated)
        );
    }

    #[test]
    fn a_sheet_and_its_json_arrive_with_frames() {
        let env = Env::new();
        let o = env.options();
        let cell = |x: u32| {
            format!(
                r#"{{"frame":{{"x":{x},"y":0,"w":4,"h":6}},"spriteSourceSize":{{"x":0,"y":0,"w":4,"h":6}},
                "sourceSize":{{"w":4,"h":6}},"duration":80}}"#
            )
        };
        let json = |x| {
            format!(
                r#"{{"frames":{{"a":{},"b":{}}},"meta":{{"size":{{"w":8,"h":6}},
                "frameTags":[{{"name":"run","from":0,"to":1}}]}}}}"#,
                cell(0),
                cell(x)
            )
        };
        let (good, bad) = (json(4), json(5));
        let png = picture();
        let r = import_zip(&env, &[("s.png", &png), ("s.json", good.as_bytes())], &o).remove(0);
        assert_eq!((r.outcome, r.warnings.len()), (ImportOutcome::Imported, 0));
        let d = detail(&env, &r);
        let meta = crate::sheet::meta(&env.lib, &d.revisions[0].id)
            .unwrap()
            .unwrap();
        assert_eq!((meta.frames.len(), meta.tags[0].name.as_str()), (2, "run"));
        assert_eq!(d.files, ["s.json"]);

        // 자리 정보가 틀리면 그림만 쓰고 알린다.
        let r = import_zip(&env, &[("s.png", &png), ("s.json", bad.as_bytes())], &o).remove(0);
        assert_eq!(r.warnings[0].code, ErrorCode::PartlySupported);
        assert_eq!(env.count("asset"), 2);
    }

    #[test]
    fn tc_m02_07_a_bad_zip_leaves_nothing_behind() {
        let env = Env::new();
        let o = env.options();
        let r = import_zip(&env, &[("../a.png", &picture())], &o).remove(0);
        assert_eq!(r.error.unwrap().code, ErrorCode::ArchiveUnsafe);
        assert_eq!(
            (
                env.count("asset"),
                env.count("blob"),
                env.count("import_journal")
            ),
            (0, 0, 0)
        );
    }

    #[test]
    fn unreadable_file_is_rejected_or_kept_by_choice() {
        let env = Env::new();
        let path = env.file("그림.psd", b"8BPS\0\x01");
        let mut o = env.options();
        let r = env.import(&path, &o);
        assert_eq!(r.outcome, ImportOutcome::Rejected);
        assert_eq!(r.error.unwrap().code, ErrorCode::FileTruncated);
        assert_eq!((env.count("asset"), env.count("blob")), (0, 0));

        o.keep_unreadable = true;
        let r = env.import(&path, &o);
        assert_eq!(
            (r.outcome, r.grade),
            (ImportOutcome::StoredOnly, SupportGrade::Store)
        );
        assert_eq!((env.count("asset"), env.count("blob")), (1, 1));

        // 빈 파일은 보관할 내용이 없다.
        let r = env.import(&env.file("빈.png", b""), &o);
        assert_eq!(r.outcome, ImportOutcome::Rejected);
    }

    #[test]
    fn missing_file_folder_and_project() {
        let env = Env::new();
        let o = env.options();
        assert_eq!(
            env.import(&env.dir.path().join("없음.png"), &o)
                .error
                .unwrap()
                .code,
            ErrorCode::Io
        );
        assert_eq!(
            env.import(env.dir.path(), &o).outcome,
            ImportOutcome::Rejected
        );
        let bad = ImportOptions {
            project_id: "없음".into(),
            ..o
        };
        let e = import_file(
            &env.lib,
            &env.file("a.png", &picture()).into(),
            &bad,
            None,
            &Item::default(),
        );
        assert!(e.is_err());
        assert_eq!(env.count("asset"), 0);
    }

    #[test]
    fn palette_files_are_filed_as_palettes() {
        let env = Env::new();
        let o = env.options(); // 캐릭터로 가져온다.
        let r = env.import(&env.file("색.hex", b"ff0000\n"), &o);
        let row = env
            .lib
            .read(|c| asset::detail(c, r.asset_id.as_deref().unwrap()))
            .unwrap()
            .row;
        assert_eq!(row.category, Category::Palette);
    }

    #[test]
    fn imported_palette_can_be_used_by_a_preset() {
        let env = Env::new();
        let r = env.import(&env.file("야구.hex", b"000000\nffffff\n"), &env.options());
        assert_eq!(r.outcome, ImportOutcome::Imported);
        env.lib
            .write(|tx| {
                let id: String = tx.query_row("SELECT id FROM revision", [], |r| r.get(0))?;
                let spec = studio_core::StylePreset {
                    palette_revision_id: Some(id),
                    ..Default::default()
                };
                studio_storage::preset::save(tx, "야구", &spec)
            })
            .unwrap();
    }

    #[test]
    fn imports_from_long_korean_path() {
        let env = Env::new();
        let mut deep = env.dir.path().join("한글 폴더");
        while deep.as_os_str().len() < 300 {
            deep.push("아주 긴 폴더 이름 abcdefghij");
        }
        fs::create_dir_all(&deep).unwrap();
        let path = deep.join("원화.png");
        fs::write(&path, picture()).unwrap();
        assert_eq!(
            env.import(&path, &env.options()).outcome,
            ImportOutcome::Imported
        );
    }
}
