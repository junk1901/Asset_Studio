//! 이 PC에서만 쓰는 설정. 라이브러리를 다른 PC로 옮겨도 따라가지 않도록 앱 데이터 폴더에 둔다.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use studio_adapters::{model, process::check_exe, tool};
use studio_core::{AppError, ErrorCode, ResourceLimits, Result, SettingsView, ToolInfo, ToolKind};

use crate::{matte, scheduler::Amounts};

const MAX_MEMORY_GB: u32 = 256;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    /// 다음에 켤 때 열 라이브러리.
    pub library: Option<PathBuf>,
    /// 사용자가 직접 고른 프로그램. 없으면 흔히 깔리는 곳에서 찾는다.
    pub tools: HashMap<ToolKind, PathBuf>,
    pub limits: ResourceLimits,
    /// 사용자가 내려받기를 승인한 파일의 해시.
    pub approved: BTreeSet<String>,
}

fn logical_cores() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

impl Settings {
    /// 파일이 없거나 읽을 수 없으면 기본값으로 시작한다. 설정 때문에 앱이 켜지지 않으면 안 된다.
    pub fn load(file: &Path) -> Self {
        let Ok(bytes) = fs::read(file) else {
            return Self::default();
        };
        let mut found: Self = serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "설정 파일을 읽지 못해 기본값을 씁니다");
            Self::default()
        });
        if let Err(e) = found.check_limits() {
            tracing::warn!(error = %e, "자원 상한이 잘못되어 기본값을 씁니다");
            found.limits = ResourceLimits::default();
        }
        found
    }

    /// 확인하고 저장한다. 고른 프로그램은 나중에 지워졌을 수 있으므로 고를 때만 확인한다. 쓰는 중에 꺼져도 옛 파일이 남도록 새 파일을 만들어 바꾼다.
    pub fn save(&self, file: &Path) -> Result<()> {
        self.check_limits()?;
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let all = Self {
            schema_version: 1,
            ..self.clone()
        };
        let new = file.with_extension("json.new");
        fs::write(&new, serde_json::to_vec_pretty(&all)?)?;
        Ok(fs::rename(new, file)?)
    }

    fn check_limits(&self) -> Result<()> {
        let within = |name: &str, value: Option<u32>, max: u32| match value {
            Some(v) if v == 0 || v > max => Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail(format!("{name}: 1부터 {max}까지 적을 수 있습니다"))),
            _ => Ok(()),
        };
        within("동시에 쓸 코어 수", self.limits.threads, logical_cores())?;
        within("메모리 상한", self.limits.memory_gb, MAX_MEMORY_GB)
    }

    /// 작업에 쓸 자원 상한.
    pub fn amounts(&self) -> Amounts {
        let usual = Amounts::limits();
        Amounts {
            threads: self.limits.threads.unwrap_or(usual.threads),
            memory: self
                .limits
                .memory_gb
                .map_or(usual.memory, |gb| u64::from(gb) << 30),
            ..usual
        }
    }

    pub fn tool(&self, kind: ToolKind) -> ToolInfo {
        tool::find(kind, self.tools.get(&kind).map(PathBuf::as_path))
    }

    /// 프로그램을 실행해 확인한 뒤에만 기억한다.
    pub fn choose_tool(&mut self, kind: ToolKind, exe: PathBuf) -> Result<()> {
        check_exe(&exe)?;
        tool::probe(kind, &exe)?;
        self.tools.insert(kind, exe);
        Ok(())
    }

    /// 화면에서 본 파일만 승인한다. 목록에 없는 해시는 받지 않는다.
    pub fn approve(&mut self, hashes: Vec<String>) -> Result<()> {
        let known = model::background().into_iter().chain(model::depth());
        let known: Vec<_> = known.map(|k| k.sha256).collect();
        if hashes.is_empty() || !hashes.iter().all(|h| known.contains(h)) {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("목록에 없는 파일은 승인할 수 없습니다"));
        }
        self.approved.extend(hashes);
        Ok(())
    }

    pub fn view(&self, models: &Path) -> SettingsView {
        let usual = Amounts::limits();
        SettingsView {
            limits: self.limits.clone(),
            usual: ResourceLimits {
                threads: Some(usual.threads),
                memory_gb: Some((usual.memory >> 30) as u32),
            },
            max: ResourceLimits {
                threads: Some(logical_cores()),
                memory_gb: Some(MAX_MEMORY_GB),
            },
            tools: ToolKind::ALL.iter().map(|k| self.tool(*k)).collect(),
            background: matte::listed(models, model::background()),
            depth: matte::listed(models, model::depth()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc_m24_03_bad_settings_are_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("앱/settings.json");
        let good = Settings {
            library: Some(r"D:\에셋".into()),
            limits: ResourceLimits {
                threads: Some(1),
                memory_gb: Some(4),
            },
            ..Default::default()
        };
        good.save(&file).unwrap();
        assert_eq!(good.amounts().threads, 1);
        assert_eq!(good.amounts().memory, 4 << 30);

        let with_threads = |n| Settings {
            limits: ResourceLimits {
                threads: Some(n),
                memory_gb: None,
            },
            ..good.clone()
        };
        for bad in [with_threads(0), with_threads(u32::MAX)] {
            assert!(bad.save(&file).is_err(), "{bad:?}");
        }
        for exe in [r"C:\없음\Aseprite.exe", "Aseprite.exe"] {
            let mut all = good.clone();
            let e = all.choose_tool(ToolKind::Aseprite, exe.into());
            assert!(e.is_err(), "{exe}");
            assert_eq!(all, good);
        }
        let minus = r#"{ "threads": -1, "memory_gb": null }"#;
        assert!(serde_json::from_str::<ResourceLimits>(minus).is_err());
        let kept = Settings::load(&file);
        assert_eq!((kept.library, kept.limits), (good.library, good.limits));
    }

    #[test]
    fn other_settings_are_saved_after_a_chosen_program_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let all = Settings {
            library: Some(r"D:\새 폴더".into()),
            tools: HashMap::from([(ToolKind::Aseprite, r"C:\지운 것\Aseprite.exe".into())]),
            ..Default::default()
        };
        all.save(&file).unwrap();
        assert_eq!(Settings::load(&file).library, all.library);
        assert!(all.tool(ToolKind::Aseprite).problem.is_some());
    }

    #[test]
    fn only_listed_files_can_be_approved() {
        let mut all = Settings::default();
        assert!(all.approve(vec![]).is_err());
        assert!(all.approve(vec!["0".repeat(64)]).is_err());
        assert!(all.approved.is_empty());
        let hash = model::background()[0].sha256.clone();
        all.approve(vec![hash.clone()]).unwrap();
        assert_eq!(all.approved, BTreeSet::from([hash]));
    }

    #[test]
    fn broken_or_old_files_still_open_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        assert_eq!(Settings::load(&file), Settings::default());
        fs::write(&file, "{").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        // 1단계에서 저장한 파일.
        fs::write(&file, r#"{ "schema_version": 1, "library": "D:\\a" }"#).unwrap();
        assert_eq!(Settings::load(&file).library, Some(r"D:\a".into()));
        fs::write(
            &file,
            r#"{ "library": "D:\\a", "limits": { "threads": 0 } }"#,
        )
        .unwrap();
        let fixed = Settings::load(&file);
        assert_eq!(fixed.library, Some(r"D:\a".into()));
        assert_eq!(fixed.limits, ResourceLimits::default());
    }
}
