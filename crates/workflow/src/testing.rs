//! 여러 모듈의 테스트가 함께 쓰는 준비 코드.

use std::{fs, path::PathBuf, sync::Arc};

use studio_core::{
    Category, Decision, DecisionRequest, ExportItemRequest, ExportRequest, ExportUsage,
    ImportOptions, JobKind, JobState, PresetRevision, Recipe, Revision, SourceInfo, SourceOrigin,
    StylePreset, new_id,
};
use studio_processing::{Rgba, RgbaImage, encode_png};
use studio_storage::{Library, asset, job, preset, project, revision};

use crate::{Item, export, import::import_file, pipeline, review};

pub struct Env {
    pub dir: tempfile::TempDir,
    pub lib: Arc<Library>,
    pub project: String,
}

impl Env {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::create(&dir.path().join("lib")).unwrap());
        let project = lib.write(|tx| project::create(tx, "시험", "")).unwrap().id;
        Self { dir, lib, project }
    }

    /// 앱을 껐다 켠 것처럼 라이브러리를 닫고 다시 연다.
    pub fn reopen(&mut self) {
        let root = self.lib.root().to_owned();
        let spare = self.dir.path().join(studio_core::new_id());
        self.lib = Arc::new(Library::create(&spare).unwrap());
        self.lib = Arc::new(Library::open(&root).unwrap());
        self.lib.write(|tx| job::recover(tx)).unwrap();
    }

    pub fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    pub fn source(origin: SourceOrigin) -> SourceInfo {
        SourceInfo {
            origin,
            url: None,
            creator: None,
            tool: None,
            tool_version: None,
        }
    }

    /// 파일을 가져와 (에셋, 원본 리비전)을 돌려준다.
    pub fn import(&self, name: &str, bytes: &[u8], source: SourceInfo) -> (String, String) {
        let options = ImportOptions {
            project_id: self.project.clone(),
            category: Category::Character,
            source,
            keep_unreadable: true,
        };
        let r = import_file(
            &self.lib,
            &self.file(name, bytes).into(),
            &options,
            None,
            &Item::default(),
        )
        .unwrap();
        let asset = r.asset_id.unwrap();
        let rev = self
            .lib
            .read(|c| revision::list(c, &asset))
            .unwrap()
            .remove(0)
            .id;
        (asset, rev)
    }

    /// `seed`마다 다른 100×160 그림. 투명한 배경에 불투명한 사각형이 있다.
    pub fn picture(seed: u8) -> Vec<u8> {
        encode_png(&RgbaImage::from_fn(100, 160, |x, y| {
            if (20..80).contains(&x) && (10..150).contains(&y) {
                Rgba([(x * 2) as u8, y as u8, seed, 255])
            } else {
                Rgba([0; 4])
            }
        }))
        .unwrap()
    }

    /// 팔레트가 있는 128px 프리셋을 만들어 프로젝트에 고정한다.
    pub fn use_preset(&self) -> PresetRevision {
        let (_, palette) = self.import(
            "팔레트.hex",
            b"000000\nffffff\nc02030\n3050a0\n",
            Self::source(SourceOrigin::SelfMade),
        );
        let spec = StylePreset {
            palette_revision_id: Some(palette),
            ..Default::default()
        };
        self.lib
            .write(|tx| {
                let p = preset::save(tx, "128px", &spec)?;
                project::set_preset(tx, &self.project, Some(&p.id))?;
                Ok(p)
            })
            .unwrap()
    }

    /// 작업 기록이 있는 항목.
    pub fn item(&self) -> Item {
        let attempt = self.lib.write(|tx| {
            let id = job::create(tx, JobKind::Pipeline, Some(&self.project), "{}", 1)?;
            job::begin(tx, &job::nodes(tx, &id)?[0].id)
        });
        Item {
            attempt: Some(attempt.unwrap()),
            ..Default::default()
        }
    }

    /// 작업 기록을 하나 만들고 변환을 실행한다.
    pub fn convert(&self, revision_id: &str, recipe: &Recipe) -> String {
        let (job, attempt) = self
            .lib
            .write(|tx| {
                let job = job::create(tx, JobKind::Pipeline, Some(&self.project), "{}", 1)?;
                job::claim(tx, &job)?;
                let attempt = job::begin(tx, &job::nodes(tx, &job)?[0].id)?;
                Ok((job, attempt))
            })
            .unwrap();
        let item = Item {
            attempt: Some(attempt),
            ..Default::default()
        };
        let made = pipeline::run(&self.lib, revision_id, recipe, &item).unwrap();
        self.lib
            .write(|tx| job::finish(tx, &job, JobState::Succeeded))
            .unwrap();
        made
    }

    /// 저장된 파일의 내용을 망가뜨린다.
    pub fn damage(&self, hash: &str) {
        let path = self.lib.blob_path(hash).unwrap();
        let mut p = fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        fs::set_permissions(&path, p).unwrap();
        fs::write(&path, b"broken").unwrap();
    }

    pub fn count(&self, table: &str) -> u32 {
        let sql = format!("SELECT count(*) FROM {table}");
        self.lib
            .read(|c| Ok(c.query_row(&sql, [], |r| r.get(0))?))
            .unwrap()
    }
}

/// 화면을 확인할 때 쓰는 예제 라이브러리를 `STUDIO_DEMO_DIR`에 만든다. `scripts/smoke_app.mjs`가 부른다.
#[test]
#[ignore = "예제 라이브러리가 필요할 때만 실행한다"]
fn make_demo_library() {
    let target = std::env::var_os("STUDIO_DEMO_DIR").expect("STUDIO_DEMO_DIR이 필요합니다");
    let env = Env::new();
    let preset = env.use_preset();
    let recipe = Recipe::from_preset(&preset.id, &preset.spec);
    for i in 0..3 {
        let source = Env::source(SourceOrigin::SelfMade);
        let (_, original) = env.import(&format!("예제 {i}.png"), &Env::picture(i * 80), source);
        if i > 0 {
            env.convert(&original, &recipe);
        }
    }
    // 목록을 1만 건으로 확인하기 위한 프로젝트. 그림 하나를 함께 쓰고 분류만 다르게 한다.
    let hash = env
        .lib
        .read(|c| {
            Ok(c.query_row(
                "SELECT hash FROM blob WHERE format = 'png' LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )?)
        })
        .unwrap();
    env.lib
        .write(|tx| {
            let many = project::create(tx, "대량 목록", "")?.id;
            for i in 0..10_000 {
                let new = asset::NewOriginal {
                    project_id: &many,
                    category: if i % 4 == 0 {
                        Category::Tile
                    } else {
                        Category::Prop
                    },
                    file_name: &format!("대량 {i:05}.png"),
                    hash: &hash,
                    with: &[],
                    sheet: None,
                    source: &Env::source(SourceOrigin::Unknown),
                    original_path: "",
                    detail: serde_json::json!({}),
                };
                asset::insert_original(tx, &new)?;
            }
            Ok(())
        })
        .unwrap();
    let Env { dir, lib, .. } = env;
    drop(lib);
    fs::rename(dir.path().join("lib"), target).unwrap();
}

/// 외부 프로그램 대신 쓰는 실행 파일. `cargo test --workspace`가 함께 만든다.
pub fn fake_tool() -> PathBuf {
    let me = std::env::current_exe().unwrap();
    me.ancestors()
        .map(|d| d.join("examples/fake_tool.exe"))
        .find(|p| p.is_file())
        .expect("cargo build -p studio-adapters --example fake_tool")
}

/// Windows에 들어 있는 실행 라이브러리와, 세 색의 평균을 내는 작은 모델로 흐름만 확인한다.
/// 진짜 모델은 사용자가 승인해야 받을 수 있다.
pub fn tiny() -> Option<crate::matte::ModelFiles> {
    let system = std::env::var_os("SystemRoot")?;
    let library = std::path::Path::new(&system).join(r"System32\onnxruntime.dll");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    library.is_file().then(|| crate::matte::ModelFiles {
        library,
        model: root.join("../../tests/fixtures/onnx/mean.onnx"),
        name: "평균".into(),
        sha256: "493ad4fea5d2830c7b60bdac6807056757c1d9b01fb02e0d3770ffeeb8fb0b78".into(),
    })
}

/// 승인하고 내보낸다. 목록에 적힌 것과 폴더를 돌려준다.
pub fn export_one(env: &Env, made: &Revision) -> (serde_json::Value, PathBuf) {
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
