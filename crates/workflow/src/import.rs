use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use studio_core::{
    AppError, Category, ErrorCode, ImportOptions, ImportOutcome, ImportReport, JobOutput,
    MediaKind, Result, SupportGrade,
};
use studio_processing::{
    Limits, Probe, dimensions, image_memory,
    probe::{HEADER_BYTES, needs_full_read, probe},
};
use studio_storage::{Library, Source, asset};

use crate::{Item, scheduler::Amounts};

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

/// 가져오는 데 필요한 자원. 이미지는 풀어서 검사하고 나머지는 조금씩 복사만 한다.
pub fn need(path: &Path) -> Amounts {
    let size = dimensions(path, &Limits::default());
    let file = fs::metadata(path).map_or(0, |m| m.len());
    Amounts::memory(size.map_or(0, |size| file + image_memory(size)))
}

/// 파일 하나를 가져온다. 파일이 잘못된 경우는 보고서의 `error`로, 라이브러리 문제와 취소는
/// `Err`로 돌려준다. 앞의 경우에는 나머지 파일을 계속 처리할 수 있다.
pub fn import_file(
    lib: &Library,
    path: &Path,
    options: &ImportOptions,
    item: &Item,
) -> Result<ImportReport> {
    let file_name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut report = ImportReport {
        file_name,
        outcome: ImportOutcome::Rejected,
        asset_id: None,
        format: "bin".into(),
        grade: SupportGrade::Store,
        width: None,
        height: None,
        warnings: vec![],
        error: None,
    };
    let limits = Limits::default();
    if let Err(e) = check_source(path, &limits) {
        report.error = Some(e);
        return Ok(report);
    }

    // 먼저 복사하고 사본을 검사한다. 검사하는 사이 원본이 바뀌어도 결과가 어긋나지 않는다.
    let staged = lib.stage(item.job_id.as_deref(), &[Source::File(path)], &item.cancel)?;
    let found = probe_file(&staged.path(0), &report.file_name, &limits)?;
    item.cancel.check()?;
    report.format = found.format;
    report.grade = found.grade;
    report.width = found.width;
    report.height = found.height;
    report.warnings = found.warnings;
    report.error = found.error;
    if let Some(e) = &report.error
        && (!options.keep_unreadable || e.code == ErrorCode::FileEmpty)
    {
        return Ok(report);
    }

    let media = asset::MediaMeta {
        kind: found.kind,
        width: found.width,
        height: found.height,
        meta: found.meta,
    };
    // 여러 파일에 같은 분류를 고르므로, 내용으로 확실히 아는 팔레트는 따로 분류한다.
    let category = if media.kind == MediaKind::Palette {
        Category::Palette
    } else {
        options.category
    };
    let format = report.format.clone();
    item.wait_turn()?;
    staged.commit(&[&format], |tx, files| {
        // 이미 있는 파일도, 예전에는 읽지 못했지만 지금은 읽을 수 있으면 정보를 새로 적는다.
        asset::insert_media(tx, &files[0].hash, &media)?;
        if let Some(id) = asset::find_original(tx, &options.project_id, &files[0].hash)? {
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
                file_name: &report.file_name,
                hash: &files[0].hash,
                source: &options.source,
                original_path: &path.to_string_lossy(),
                detail: serde_json::json!({ "issues": issues }),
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

fn check_source(path: &Path, limits: &Limits) -> Result<()> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail("파일이 아닙니다"));
    }
    if meta.len() > limits.max_file_bytes {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
            "{}바이트, 허용 {}바이트",
            meta.len(),
            limits.max_file_bytes
        )));
    }
    Ok(File::open(path).map(drop)?)
}

fn probe_file(path: &Path, name: &str, limits: &Limits) -> Result<Probe> {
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
            import_file(&self.lib, path, o, &Item::default()).unwrap()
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
            &env.file("a.png", &picture()),
            &bad,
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
