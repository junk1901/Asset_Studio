//! 여러 모듈의 테스트가 함께 쓰는 준비 코드.

use std::{fs, path::PathBuf, sync::Arc};

use studio_core::{
    Category, ImportOptions, JobKind, PresetRevision, Recipe, SourceInfo, SourceOrigin, StylePreset,
};
use studio_processing::{Rgba, RgbaImage, encode_png};
use studio_storage::{Library, job, preset, project, revision};

use crate::{Item, import::import_file, pipeline};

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
            &self.file(name, bytes),
            &options,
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

    /// 작업 기록을 하나 만들고 변환을 실행한다.
    pub fn convert(&self, revision_id: &str, recipe: &Recipe) -> String {
        let attempt = self
            .lib
            .write(|tx| {
                let job = job::create(tx, JobKind::Pipeline, Some(&self.project), "{}", 1)?;
                job::begin(tx, &job::nodes(tx, &job)?[0].id)
            })
            .unwrap();
        let item = Item {
            attempt: Some(attempt),
            ..Default::default()
        };
        pipeline::run(&self.lib, revision_id, recipe, &item).unwrap()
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
    let Env { dir, lib, .. } = env;
    drop(lib);
    fs::rename(dir.path().join("lib"), target).unwrap();
}
