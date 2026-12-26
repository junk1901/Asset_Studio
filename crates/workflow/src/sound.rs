//! 소리를 등록하고 OGG로 바꾼다.

use std::{fs, path::Path};

use studio_adapters::{ffmpeg, tool};
use studio_core::{
    AppError, AudioInfo, ErrorCode, Finding, MediaKind, OggEncode, Recipe, Result, Revision,
    Severity, ToolKind, new_id, recipe::Op,
};
use studio_processing::Limits;
use studio_storage::{Library, Source, asset, revision};

use crate::{
    Item,
    scheduler::Amounts,
    sheet::{stem, store},
};

pub const MAX_QUALITY: u8 = 10;
/// 길이가 이보다 다르면 알린다.
const SLACK_MS: u32 = 100;

/// FFmpeg로 읽고 바꿀 수 있는 형식.
pub fn readable(format: &str) -> bool {
    ["wav", "mp3", "m4a"].contains(&format)
}

/// 파일 저장소에 함께 적을 정보.
pub fn media(audio: &AudioInfo) -> asset::MediaMeta {
    asset::MediaMeta {
        kind: MediaKind::Audio,
        width: None,
        height: None,
        meta: serde_json::json!({ "schema_version": 1, "audio": audio }),
    }
}

/// 원본의 사본과 결과를 함께 들고 있는다.
pub fn need(lib: &Library, revision_id: &str) -> Amounts {
    let size = lib
        .read(|c| revision::get(c, revision_id))
        .map_or(0, |r| r.size);
    Amounts::memory(size * 2)
}

/// 소리를 OGG(Vorbis)로 바꾼 새 리비전을 만든다.
pub fn to_ogg(
    lib: &Library,
    revision_id: &str,
    quality: u8,
    exe: &Path,
    item: &Item,
) -> Result<String> {
    let version = tool::probe(ToolKind::Ffmpeg, exe)?;
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let bytes = lib.read_blob(&from.hash)?;
    let max = Limits::default().max_file_bytes;
    let dir = lib.root().join("work").join(new_id());
    fs::create_dir_all(&dir)?;
    let made = ffmpeg::to_ogg(exe, &bytes, &from.format, quality, &dir, max, &item.cancel);
    let _ = fs::remove_dir_all(&dir);
    let made = made?;
    let recipe = Recipe::single("ogg", Op::OggEncode(OggEncode { quality, version }), None);
    let findings: Vec<_> = other_length(&made.from, &made.to).into_iter().collect();
    let sources = [Source::Bytes(&made.bytes)];
    let file_name = format!("{}.ogg", stem(&from.file_name));
    store(
        lib,
        (&sources, &["ogg"]),
        &media(&made.to),
        &findings,
        item,
        |tx, files, node_run_id| {
            // FFmpeg 없이 가져온 원본은 이제야 길이를 안다.
            asset::insert_media(tx, &from.hash, &media(&made.from))?;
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

/// 뒤가 끊긴 파일은 오류 없이 앞부분만 바뀐다.
fn other_length(from: &AudioInfo, to: &AudioInfo) -> Option<Finding> {
    let seconds = |i: &AudioInfo| f64::from(i.duration_ms) / 1000.0;
    (from.duration_ms.abs_diff(to.duration_ms) > SLACK_MS).then(|| Finding {
        rule_id: "audio.duration".into(),
        rule_version: 1,
        severity: Severity::Warn,
        message: format!(
            "원본에 적힌 길이는 {:.2}초인데 결과는 {:.2}초입니다. 원본이 끊겼거나 길이가 잘못 적혀 있을 수 있으니 끝까지 들어 보세요",
            seconds(from),
            seconds(to)
        ),
        evidence: serde_json::json!({ "from_ms": from.duration_ms, "to_ms": to.duration_ms }),
    })
}

/// 바꿀 수 있는 원본인지 확인한다.
pub fn check(file: &Revision) -> Result<()> {
    if readable(&file.format) {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
        "{}: WAV, MP3, M4A만 OGG로 바꿀 수 있습니다",
        file.file_name
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export, import::import_file, jobs::JobSpec, review, serve, settings::Settings, testing::Env,
    };
    use std::{path::PathBuf, process::Command};
    use studio_core::{
        Category, Decision, DecisionRequest, ExportItemRequest, ExportRequest, ExportUsage,
        ImportOptions, ImportOutcome, ImportReport, RevisionState, SourceInfo, SourceOrigin,
        SupportGrade, ToolInfo,
    };

    const TONE: AudioInfo = AudioInfo {
        duration_ms: 500,
        channels: 1,
        sample_rate: 22_050,
    };

    fn mine() -> SourceInfo {
        SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        }
    }

    fn wav(more: &str) -> Vec<u8> {
        [b"RIFF\0\0\0\0WAVEfmt ", more.as_bytes()].concat()
    }

    fn ffmpeg(env: &Env) -> PathBuf {
        studio_adapters::ffmpeg::fake(&crate::testing::fake_tool(), &env.dir.path().join("bin"))
    }

    fn bring(env: &Env, name: &str, bytes: &[u8], exe: Option<&Path>) -> ImportReport {
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Character,
            source: mine(),
            keep_unreadable: false,
        };
        let unit = env.file(name, bytes).into();
        import_file(&env.lib, &unit, &options, exe, &Item::default()).unwrap()
    }

    fn original(env: &Env, r: &ImportReport) -> Revision {
        let asset = r.asset_id.as_ref().unwrap();
        env.lib
            .read(|c| revision::list(c, asset))
            .unwrap()
            .pop()
            .unwrap()
    }

    fn get(env: &Env, id: &str) -> Revision {
        env.lib.read(|c| revision::get(c, id)).unwrap()
    }

    fn work_is_empty(env: &Env) -> bool {
        let work = env.lib.root().join("work");
        fs::read_dir(work).is_ok_and(|d| d.count() == 0)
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

    #[test]
    fn tc_m16_03_sounds_are_kept_with_what_ffprobe_says() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let bytes = wav("");
        let r = bring(&env, "종.wav", &bytes, Some(&exe));
        assert_eq!(
            (r.outcome, r.grade),
            (ImportOutcome::Imported, SupportGrade::Transform)
        );
        let kept = original(&env, &r);
        assert_eq!(kept.audio, Some(TONE));
        assert_eq!(env.lib.read_blob(&kept.hash).unwrap(), bytes);
        let (_, category) = env.lib.read(|c| asset::label(c, &kept.asset_id)).unwrap();
        assert_eq!(category, Category::Audio, "고른 분류와 상관없이 소리다");
    }

    #[test]
    fn tc_m16_03_sounds_are_kept_even_when_they_cannot_be_read() {
        let env = Env::new();
        let bytes = wav("");
        let r = bring(&env, "종.wav", &bytes, None);
        assert_eq!(r.outcome, ImportOutcome::StoredOnly);
        assert_eq!(r.error.as_ref().unwrap().code, ErrorCode::ToolMissing);
        let kept = original(&env, &r);
        assert_eq!((kept.audio, kept.format.as_str()), (None, "wav"));

        // FFmpeg를 깐 뒤 다시 가져오면 길이를 알게 된다.
        let exe = ffmpeg(&env);
        let again = bring(&env, "종.wav", &bytes, Some(&exe));
        assert_eq!(again.outcome, ImportOutcome::Duplicate);
        assert_eq!(get(&env, &kept.id).audio, Some(TONE));

        for (word, code) in [
            ("broken", ErrorCode::FileTruncated),
            ("drms", ErrorCode::FormatUnsupported),
        ] {
            let r = bring(&env, &format!("{word}.wav"), &wav(word), Some(&exe));
            assert_eq!(r.outcome, ImportOutcome::StoredOnly, "{word}");
            assert_eq!(r.error.unwrap().code, code, "{word}");
        }
    }

    #[test]
    fn tc_m16_04_ogg_is_a_new_result_and_the_original_stays() {
        let env = Env::new();
        // 가져올 때 FFmpeg가 없었어도 바꾸면서 길이를 읽는다.
        let first = original(&env, &bring(&env, "종소리.wav", &wav(""), None));
        let exe = ffmpeg(&env);
        let id = to_ogg(&env.lib, &first.id, 7, &exe, &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(
            (made.format.as_str(), made.file_name.as_str(), made.state),
            ("ogg", "종소리.ogg", RevisionState::InReview)
        );
        assert_eq!(
            (&made.asset_id, made.parent_id.as_ref()),
            (&first.asset_id, Some(&first.id))
        );
        assert_eq!(made.audio, Some(TONE));
        let op = &made.recipe.unwrap().nodes[0].op;
        let version = "9.1-시험 (GPLv3)".into();
        assert_eq!(
            *op,
            Op::OggEncode(OggEncode {
                quality: 7,
                version
            })
        );
        let after = get(&env, &first.id);
        assert_eq!((after.hash, after.audio), (first.hash, Some(TONE)));
        assert!(work_is_empty(&env), "외부 프로그램에 준 사본을 지운다");
        let d = env.lib.read(|c| asset::detail(c, &first.asset_id)).unwrap();
        assert_eq!(d.row.base_id, first.id, "다시 바꿀 때도 원본에서 시작한다");
        assert!(
            env.lib
                .read(|c| revision::findings(c, &id))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_result_of_another_length_is_pointed_out() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "잘림.wav", &wav("cut"), Some(&exe)));
        let id = to_ogg(&env.lib, &first.id, 5, &exe, &env.item()).unwrap();
        let found = env.lib.read(|c| revision::findings(c, &id)).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].rule_id.as_str(), found[0].severity),
            ("audio.duration", Severity::Warn)
        );
        assert!(found[0].message.contains("0.50초"), "{}", found[0].message);
        assert!(found[0].message.contains("0.30초"), "{}", found[0].message);
    }

    #[test]
    fn tc_m16_04_cancel_leaves_neither_process_nor_result() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "김.wav", &wav("hang"), Some(&exe)));
        let item = env.item();
        let work = env.lib.root().join("work");
        let started = || {
            let mut dirs = fs::read_dir(&work).ok()?;
            let held = dirs.next()?.ok()?.path().join("held");
            // 자식이 잡고 있으면 열리지 않는다.
            (held.exists() && fs::File::open(held).is_err()).then_some(())
        };
        let e = std::thread::scope(|s| {
            let run = s.spawn(|| to_ogg(&env.lib, &first.id, 5, &exe, &item));
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while started().is_none() {
                assert!(!run.is_finished(), "취소하기 전에 끝났습니다");
                assert!(std::time::Instant::now() < until, "시작하지 않았습니다");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            item.cancel.cancel();
            run.join().unwrap().unwrap_err()
        });
        assert_eq!(e.code, ErrorCode::Cancelled);
        assert!(work_is_empty(&env), "남은 프로세스가 없어 폴더가 지워진다");
        let all = env
            .lib
            .read(|c| revision::list(c, &first.asset_id))
            .unwrap();
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn only_sounds_can_be_converted_and_only_with_ffmpeg() {
        let env = Env::new();
        let sound = original(&env, &bring(&env, "종.wav", &wav(""), None)).id;
        let (_, picture) = env.import("검.png", &Env::picture(1), mine());
        let mut all = Settings::default();
        all.choose_tool(ToolKind::Ffmpeg, ffmpeg(&env)).unwrap();
        let tool = all.tool(ToolKind::Ffmpeg);
        let spec = |id: &str, quality, tool: &ToolInfo| {
            JobSpec::ogg(&env.lib, &env.project, &[id.into()], quality, tool)
        };
        assert!(spec(&sound, 10, &tool).is_ok());
        assert_eq!(
            spec(&sound, 11, &tool).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            spec(&picture, 5, &tool).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        let gone = ToolInfo {
            problem: Some(ErrorCode::ToolMissing.into()),
            ..tool
        };
        assert_eq!(
            spec(&sound, 5, &gone).unwrap_err().code,
            ErrorCode::ToolMissing
        );
    }

    #[test]
    fn approved_ogg_is_exported_as_it_is() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "종.wav", &wav(""), Some(&exe)));
        let id = to_ogg(&env.lib, &first.id, 5, &exe, &env.item()).unwrap();
        approve(&env, &id);
        let out = env.dir.path().join("나가는 곳");
        fs::create_dir(&out).unwrap();
        let mut request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        let plan = export::plan(&env.lib, &request).unwrap();
        assert_eq!(plan.items[0].path, "audio/종.ogg");
        export::run(&env.lib, &request, &plan.plan_hash, false, &env.item()).unwrap();
        let made = fs::read(out.join("audio/종.ogg")).unwrap();
        assert_eq!(made, env.lib.read_blob(&get(&env, &id).hash).unwrap());
        let manifest = fs::read(out.join("asset-studio-manifest.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        let item = &manifest["items"][0];
        assert_eq!(item["audio"], serde_json::to_value(TONE).unwrap());
        assert!(item.get("image").is_none() && item["anchor"].is_null());
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/verify_export.py");
        let said = Command::new("python")
            .arg("-I")
            .arg(script)
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            said.status.success(),
            "{}",
            String::from_utf8_lossy(&said.stdout)
        );

        // 이름은 내용의 형식을 따라야 하고, 바꾸지 않은 원본은 내보내지 않는다.
        let mut code = |id: &str, path: Option<&str>| {
            request.items = vec![ExportItemRequest {
                revision_id: id.into(),
                path: path.map(Into::into),
            }];
            export::plan(&env.lib, &request).map_err(|e| e.code).err()
        };
        assert_eq!(code(&id, Some("a.png")), Some(ErrorCode::ExportPathInvalid));
        assert_eq!(code(&id, Some("a.ogg")), None);
        approve(&env, &first.id);
        assert_eq!(code(&first.id, None), Some(ErrorCode::InvalidInput));
    }

    #[test]
    fn sounds_are_served_for_listening() {
        let env = Env::new();
        let (_, sound) = env.import("종.wav", &wav(""), mine());
        let served = serve::sound(&env.lib, &format!("/{sound}")).unwrap();
        assert_eq!((served.mime, served.bytes), ("audio/wav", wav("")));
        let (_, picture) = env.import("검.png", &Env::picture(1), mine());
        assert!(serve::sound(&env.lib, &format!("/{picture}")).is_err());
        assert!(serve::sound(&env.lib, "/없음").is_err());
    }
}
