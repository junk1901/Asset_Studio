//! 작업 실행기. 상태는 DB에 남기므로 앱이 꺼져도 이어서 실행할 수 있다.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use studio_adapters::{blender::Blender, model, provider::Services};
use studio_core::{
    AppError, Cancel, Canvas, Category, ErrorCode, ExportRequest, GenerateRequest, ImportOptions,
    Job, JobEvent, JobItem, JobKind, JobOutput, JobState, ModelNormalize, NodeState, Projection,
    Recipe, RenderChoice, RenderClip, RenderLook, Result, SheetPack, SheetSplit, ToolInfo,
    TurnPick,
};
use studio_processing::{Limits, image_memory};
use studio_storage::{Library, asset, job, paid, preset, project, revision};

use crate::{
    Item, Report,
    bundle::Unit,
    depth, export, generate,
    graph::{self, Graph, PixelNodes},
    import::{self, import_file},
    matte::{self, ModelFiles},
    pipeline, reference,
    scheduler::{Amounts, Context, Ended, Scheduler, Turn, Turns},
    sheet, sound, turntable,
};

/// 다시 실행하는 데 필요한 모든 입력. `job.graph_json`에 저장한다.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobSpec {
    Import {
        #[serde(alias = "paths")]
        units: Vec<Unit>,
        options: ImportOptions,
        /// 소리의 길이를 읽을 프로그램. 설정에서 찾고, 화면에서 받지 않는다.
        #[serde(default)]
        ffmpeg: Option<PathBuf>,
    },
    Pipeline {
        project_id: String,
        inputs: Vec<PipelineInput>,
        recipe: Recipe,
    },
    Export {
        request: ExportRequest,
        /// 사용자가 확인한 계획. 실행할 때 내용이 달라졌으면 거부한다.
        plan_hash: String,
        overwrite: bool,
    },
    SheetPack {
        project_id: String,
        name: String,
        inputs: Vec<PipelineInput>,
        options: SheetPack,
    },
    SheetSplit {
        project_id: String,
        input: PipelineInput,
        options: SheetSplit,
    },
    SheetUnfold {
        project_id: String,
        input: PipelineInput,
    },
    SheetAseprite {
        project_id: String,
        input: PipelineInput,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        exe: PathBuf,
    },
    SvgRaster {
        project_id: String,
        input: PipelineInput,
        side: u32,
    },
    Ogg {
        project_id: String,
        inputs: Vec<PipelineInput>,
        quality: u8,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        exe: PathBuf,
    },
    Model {
        project_id: String,
        input: PipelineInput,
        options: ModelNormalize,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        blender: Option<Blender>,
    },
    Render {
        project_id: String,
        input: PipelineInput,
        recipe: Recipe,
        blender: Blender,
        /// 그리기 전에 이렇게 맞춘다. 이미 맞춘 GLB면 없다.
        #[serde(default)]
        fit: Option<ModelNormalize>,
    },
    RemoveBackground {
        project_id: String,
        inputs: Vec<PipelineInput>,
        /// 이 PC에서 찾은 파일. 화면에서 받지 않는다.
        files: ModelFiles,
    },
    /// 그림에서 깊이나 면의 방향을 짐작한다.
    Estimate {
        project_id: String,
        input: PipelineInput,
        look: RenderLook,
        files: ModelFiles,
    },
    /// 묶음의 그림을 모두 같은 키와 발 위치로 맞춘다.
    Align {
        project_id: String,
        set_id: String,
        name: String,
        views: Vec<reference::View>,
    },
    /// 빙 돌려 찍은 영상에서 고른 그림을 꺼내 방향별로 묶는다.
    Turntable {
        project_id: String,
        input: PipelineInput,
        picks: Vec<TurnPick>,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        exe: PathBuf,
    },
    /// 유료 서비스로 그림 한 장을 만든다.
    Generate {
        project_id: String,
        category: Category,
        request: GenerateRequest,
        /// 사용자가 보고 승인한 금액. 이보다 비싸면 보내지 않는다.
        approved_micros: u64,
    },
    /// 배경 제거나 깊이에 필요한 파일을 받는다. 승인한 해시가 아니면 요청하지 않는다.
    Download {
        folder: PathBuf,
        approved: BTreeSet<String>,
        /// 배경 제거가 아니라 깊이에 쓸 파일.
        #[serde(default)]
        depth: bool,
    },
    Graph {
        project_id: String,
        graph: Graph,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineInput {
    pub revision_id: String,
    pub label: String,
}

/// 설정에서 찾은 Blender와 앱의 스크립트. 쓸 수 없으면 그 까닭을 알린다.
fn blender(tool: ToolInfo, script: &Path) -> Result<Blender> {
    match tool.problem {
        Some(problem) => Err(problem),
        None => Ok(Blender {
            exe: tool.path.unwrap_or_default().into(),
            script: script.into(),
        }),
    }
}

impl JobSpec {
    /// 여러 리비전에 같은 레시피를 적용하는 작업. 레시피와 ID를 미리 확인한다.
    pub fn pipeline(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        recipe: Recipe,
    ) -> Result<Self> {
        recipe.validate()?;
        Ok(Self::Pipeline {
            project_id: project_id.to_owned(),
            inputs: named(lib, revision_ids)?,
            recipe,
        })
    }

    pub fn sheet_pack(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        name: &str,
        options: SheetPack,
    ) -> Result<Self> {
        if revision_ids.is_empty() || name.trim().is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("시트의 이름과 묶을 그림이 필요합니다"));
        }
        Ok(Self::SheetPack {
            project_id: project_id.to_owned(),
            name: name.trim().to_owned(),
            inputs: named(lib, revision_ids)?,
            options,
        })
    }

    pub fn sheet_split(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        options: SheetSplit,
    ) -> Result<Self> {
        Ok(Self::SheetSplit {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            options,
        })
    }

    /// 움직이는 그림을 프레임으로 펼치는 작업.
    pub fn sheet_unfold(lib: &Library, project_id: &str, revision_id: &str) -> Result<Self> {
        Ok(Self::SheetUnfold {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
        })
    }

    /// ASE 파일을 Aseprite로 펼치는 작업.
    pub fn sheet_aseprite(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        tool: &ToolInfo,
    ) -> Result<Self> {
        if let Some(problem) = &tool.problem {
            return Err(problem.clone());
        }
        Ok(Self::SheetAseprite {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            exe: tool.path.clone().unwrap_or_default().into(),
        })
    }

    /// 소리마다 OGG로 바꾸는 작업.
    pub fn ogg(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        quality: u8,
        tool: &ToolInfo,
    ) -> Result<Self> {
        if let Some(problem) = &tool.problem {
            return Err(problem.clone());
        }
        if quality > sound::MAX_QUALITY {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail(format!("품질은 0부터 {}까지입니다", sound::MAX_QUALITY)));
        }
        for id in revision_ids {
            sound::check(&lib.read(|c| revision::get(c, id))?)?;
        }
        Ok(Self::Ogg {
            project_id: project_id.to_owned(),
            inputs: named(lib, revision_ids)?,
            quality,
            exe: tool.path.clone().unwrap_or_default().into(),
        })
    }

    /// 영상에서 고른 그림을 꺼내 묶는 작업.
    pub fn turntable(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        picks: Vec<TurnPick>,
        tool: &ToolInfo,
    ) -> Result<Self> {
        if let Some(problem) = &tool.problem {
            return Err(problem.clone());
        }
        turntable::check(&lib.read(|c| revision::get(c, revision_id))?)?;
        Ok(Self::Turntable {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            picks,
            exe: tool.path.clone().unwrap_or_default().into(),
        })
    }

    /// 모델을 표준 좌표의 GLB로 맞추는 작업. GLB가 아닐 때만 Blender를 찾는다.
    pub fn model(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        options: ModelNormalize,
        tool: impl FnOnce() -> ToolInfo,
        script: &Path,
    ) -> Result<Self> {
        let file = lib.read(|c| revision::get(c, revision_id))?;
        if file.model.is_none() {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
                "{}: 읽을 수 있는 3D 모델이 아닙니다",
                file.file_name
            )));
        }
        let blender = match file.format.as_str() {
            "glb" => None,
            _ => Some(blender(tool(), script)?),
        };
        Ok(Self::Model {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            options: ModelNormalize {
                blender: None,
                ..options
            },
            blender,
        })
    }

    /// 모델을 지금 프로젝트 규격의 방향마다 그리는 작업.
    pub fn render(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        RenderChoice { clip, fit, look }: RenderChoice,
        tool: ToolInfo,
        script: &Path,
    ) -> Result<Self> {
        let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
        let (file, preset) = lib.read(|c| {
            let id = project::get(c, project_id)?.preset_revision_id;
            let preset = id.map(|id| preset::get(c, &id)).transpose()?;
            Ok((revision::get(c, revision_id)?, preset))
        })?;
        // 앞이 어디이고 1이 몇 m인지는 표준 좌표로 맞춘 GLB에서만 믿을 수 있다.
        let Some(model) = file.model.filter(|_| fit.is_some() || file.format == "glb") else {
            return bad("표준 좌표로 맞춘 GLB에서만 그릴 수 있습니다");
        };
        let Some(preset) = preset else {
            return bad("프로젝트 규격을 먼저 정해야 합니다");
        };
        if preset.spec.camera.projection != Projection::Orthographic {
            return bad("원근 투영은 방향마다 크기가 달라져 그리지 않습니다");
        }
        if look != RenderLook::Color && clip.is_some() {
            return bad("참고 그림은 멈춘 자세만 그립니다");
        }
        // 네 배로 그린 그림이 그래픽카드가 한 번에 그릴 수 있는 크기를 넘지 않게 한다.
        let Canvas { width, height } = preset.spec.canvas;
        if width.max(height) / preset.spec.pixel_size > 2048 {
            return bad("한 변이 도트 2048개를 넘는 그림은 그리지 않습니다");
        }
        let fps = preset.spec.animation.fps;
        let clip = clip
            .map(|choice| match model.clips.get(choice.clip as usize) {
                Some(c) => Ok(RenderClip::new(choice.clip, c, choice.looped, fps)),
                None => Err(AppError::new(ErrorCode::NoAnimation)),
            })
            .transpose()?;
        // 다 그린 뒤에 시트가 너무 크다고 하면 기다린 것이 헛일이 된다.
        let count = clip.as_ref().map_or(1, |c| c.frames);
        let across = u64::from(count) * u64::from(width);
        let down = preset.spec.directions.len() as u64 * u64::from(height);
        let limits = Limits::default();
        if across.max(down) > u64::from(limits.max_side) || across * down > limits.max_pixels {
            return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
                "{count}장씩 그리면 시트가 {across}×{down}입니다. 규격에서 초당 프레임 수나 그림의 크기를 줄여 주세요"
            )));
        }
        Ok(Self::Render {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            recipe: match look {
                RenderLook::Color => Recipe::from_model(&preset.id, &preset.spec, clip),
                _ => Recipe::from_model_as(look, &preset.id, &preset.spec),
            },
            blender: blender(tool, script)?,
            fit: fit.map(|to| ModelNormalize {
                blender: None,
                ..to
            }),
        })
    }

    /// 그림마다 배경을 지우는 작업.
    pub fn remove_background(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        files: ModelFiles,
    ) -> Result<Self> {
        Ok(Self::RemoveBackground {
            project_id: project_id.to_owned(),
            inputs: named(lib, revision_ids)?,
            files,
        })
    }

    /// 그림 한 장에서 깊이나 면의 방향을 짐작하는 작업.
    pub fn estimate(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        look: RenderLook,
        files: ModelFiles,
    ) -> Result<Self> {
        Ok(Self::Estimate {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            look,
            files,
        })
    }

    /// 묶음의 그림을 맞추는 작업. 전에 맞춘 그림이 아니라 그 바탕에서 다시 시작한다.
    pub fn align(lib: &Library, set_id: &str) -> Result<Self> {
        lib.read(|c| {
            let set = studio_storage::reference::get(c, set_id)?;
            let views = set.views.iter().map(|v| {
                Ok(reference::View {
                    azimuth_deg: v.azimuth_deg,
                    revision_id: asset::detail(c, &v.asset_id)?.row.base_id,
                    label: v.name.clone(),
                })
            });
            let views: Vec<_> = views.collect::<Result<_>>()?;
            if views.is_empty() {
                return Err(
                    AppError::new(ErrorCode::InvalidInput).with_detail("묶음에 그림이 없습니다")
                );
            }
            Ok(Self::Align {
                project_id: set.project_id,
                set_id: set.id,
                name: set.name,
                views,
            })
        })
    }

    /// SVG를 긴 변이 `side`픽셀인 그림으로 그리는 작업.
    pub fn svg_raster(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        side: u32,
    ) -> Result<Self> {
        let max = Limits::default().max_side;
        if side == 0 || side > max {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail(format!("긴 변은 1부터 {max}픽셀까지입니다")));
        }
        Ok(Self::SvgRaster {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            side,
        })
    }

    fn kind(&self) -> JobKind {
        match self {
            Self::Import { .. } => JobKind::Import,
            Self::Pipeline { .. }
            | Self::Graph { .. }
            | Self::SheetPack { .. }
            | Self::SheetSplit { .. }
            | Self::SheetUnfold { .. }
            | Self::SheetAseprite { .. }
            | Self::SvgRaster { .. }
            | Self::Ogg { .. }
            | Self::Model { .. }
            | Self::Render { .. }
            | Self::Align { .. }
            | Self::Turntable { .. }
            | Self::Estimate { .. }
            | Self::RemoveBackground { .. } => JobKind::Pipeline,
            Self::Download { .. } => JobKind::Maintenance,
            Self::Generate { .. } => JobKind::Generate,
            Self::Export { .. } => JobKind::Export,
        }
    }

    fn project_id(&self) -> Option<&str> {
        Some(match self {
            Self::Download { .. } => return None,
            Self::Import { options, .. } => &options.project_id,
            Self::Pipeline { project_id, .. }
            | Self::Graph { project_id, .. }
            | Self::SheetPack { project_id, .. }
            | Self::SheetSplit { project_id, .. }
            | Self::SheetUnfold { project_id, .. }
            | Self::SheetAseprite { project_id, .. }
            | Self::SvgRaster { project_id, .. }
            | Self::Generate { project_id, .. }
            | Self::Ogg { project_id, .. }
            | Self::Model { project_id, .. }
            | Self::Render { project_id, .. }
            | Self::Align { project_id, .. }
            | Self::Turntable { project_id, .. }
            | Self::Estimate { project_id, .. }
            | Self::RemoveBackground { project_id, .. } => project_id,
            Self::Export { request, .. } => &request.project_id,
        })
    }

    fn labels(&self) -> Vec<String> {
        match self {
            Self::Import { units, .. } => units.iter().map(|u| u.label.clone()).collect(),
            Self::Pipeline { inputs, .. }
            | Self::Ogg { inputs, .. }
            | Self::RemoveBackground { inputs, .. } => {
                inputs.iter().map(|i| i.label.clone()).collect()
            }
            Self::Download { depth, .. } => remote(*depth).map(|f| f.name.to_owned()).into(),
            Self::Export { request, .. } => vec![request.target_dir.clone()],
            Self::Generate { request, .. } => vec![generate::title(&request.prompt, "생성한 그림")],
            Self::SheetPack { name, .. } | Self::Align { name, .. } => vec![name.clone()],
            Self::SheetSplit { input, .. }
            | Self::SheetUnfold { input, .. }
            | Self::SheetAseprite { input, .. }
            | Self::SvgRaster { input, .. }
            | Self::Model { input, .. }
            | Self::Render { input, .. }
            | Self::Turntable { input, .. }
            | Self::Estimate { input, .. } => {
                vec![input.label.clone()]
            }
            Self::Graph { graph, .. } => graph.nodes.iter().map(|n| n.key.clone()).collect(),
        }
    }

    /// 항목 하나를 실행하는 데 필요한 자원. 그래프는 노드마다 따로 정한다.
    fn need(&self, lib: &Library, index: usize) -> Amounts {
        match self {
            Self::Import { units, .. } => import::need(&units[index]),
            Self::Pipeline { inputs, recipe, .. } => lib
                .read(|c| revision::get(c, &inputs[index].revision_id))
                .map_or(Amounts::memory(0), |r| {
                    pipeline::need(lib, &r.hash, recipe.nodes.iter().map(|n| &n.op))
                }),
            Self::SheetPack { inputs, .. } => sheet::need(lib, inputs),
            Self::SheetSplit { input, .. } => sheet::need(lib, std::slice::from_ref(input)),
            Self::SheetUnfold { .. } | Self::SheetAseprite { .. } => sheet::unfold_need(),
            Self::SvgRaster { side, .. } => Amounts::memory(image_memory((*side, *side))),
            Self::Ogg { inputs, .. } => sound::need(lib, &inputs[index].revision_id),
            Self::Model { input, .. } => crate::model::need(lib, &input.revision_id),
            Self::Render { input, recipe, .. } => {
                let mut need = crate::model::need(lib, &input.revision_id);
                need.memory += crate::model::picture_need(recipe);
                need
            }
            Self::RemoveBackground { .. } => matte::need(),
            Self::Estimate { input, .. } => lib
                .read(|c| revision::get(c, &input.revision_id))
                .map_or(Amounts::memory(0), |r| depth::need(lib, &r.hash)),
            Self::Align { views, .. } => reference::need(lib, views),
            Self::Turntable { input, picks, .. } => {
                turntable::need(lib, &input.revision_id, picks.len())
            }
            Self::Download { .. } | Self::Generate { .. } => Amounts {
                network: 1,
                ..Amounts::memory(0)
            },
            // 파일을 하나씩 쓰고, 작업에 항목이 하나뿐이라 혼자 실행한다.
            Self::Export { .. } | Self::Graph { .. } => Amounts::memory(0),
        }
    }

    /// 항목 하나를 실행한다. 결과를 등록할 때 `item.succeed`를 같은 트랜잭션에서 부른다.
    fn run(&self, lib: &Library, services: &Services, index: usize, item: &Item) -> Result<()> {
        match self {
            Self::Import {
                units,
                options,
                ffmpeg,
            } => import_file(lib, &units[index], options, ffmpeg.as_deref(), item)?
                .error_if_rejected(),
            Self::Pipeline { inputs, recipe, .. } => {
                pipeline::run(lib, &inputs[index].revision_id, recipe, item).map(drop)
            }
            Self::Export {
                request,
                plan_hash,
                overwrite,
            } => export::run(lib, request, plan_hash, *overwrite, item).map(drop),
            Self::SheetPack {
                project_id,
                name,
                inputs,
                options,
            } => sheet::pack(lib, project_id, inputs, name, options, item).map(drop),
            Self::SheetSplit {
                project_id,
                input,
                options,
            } => sheet::split(lib, project_id, &input.revision_id, options, item).map(drop),
            Self::SheetUnfold { project_id, input } => {
                sheet::unfold(lib, project_id, &input.revision_id, item).map(drop)
            }
            Self::SheetAseprite {
                project_id,
                input,
                exe,
            } => sheet::aseprite(lib, project_id, &input.revision_id, exe, item).map(drop),
            Self::SvgRaster {
                project_id,
                input,
                side,
            } => sheet::rasterize(lib, project_id, &input.revision_id, *side, item).map(drop),
            Self::Ogg {
                inputs,
                quality,
                exe,
                ..
            } => sound::to_ogg(lib, &inputs[index].revision_id, *quality, exe, item).map(drop),
            Self::Model {
                input,
                options,
                blender,
                ..
            } => crate::model::normalize(lib, &input.revision_id, options, blender.as_ref(), item)
                .map(drop),
            Self::Render {
                project_id,
                input,
                recipe,
                blender,
                fit,
            } => {
                let id = &input.revision_id;
                match fit {
                    Some(fit) => crate::model::fit_and_render(
                        lib, project_id, id, fit, recipe, blender, item,
                    ),
                    None => crate::model::render(lib, project_id, id, recipe, blender, item),
                }
                .map(drop)
            }
            Self::RemoveBackground {
                project_id,
                inputs,
                files,
            } => matte::remove(lib, project_id, &inputs[index].revision_id, files, item).map(drop),
            Self::Turntable {
                project_id,
                input,
                picks,
                exe,
            } => turntable::split(lib, project_id, &input.revision_id, picks, exe, item).map(drop),
            Self::Estimate {
                project_id,
                input,
                look,
                files,
            } => depth::estimate(lib, project_id, &input.revision_id, *look, files, item).map(drop),
            Self::Align { set_id, views, .. } => {
                reference::align(lib, set_id, views, item).map(drop)
            }
            Self::Generate {
                project_id,
                category,
                request,
                ..
            } => {
                let provider = services.connect(request.service)?;
                generate::run(lib, &*provider, (project_id, *category), request, item).map(drop)
            }
            Self::Download {
                folder,
                approved,
                depth,
            } => {
                let file = &remote(*depth)[index];
                file.approved(approved)?.fetch(folder, &item.cancel)?;
                let output = JobOutput::Model {
                    name: file.name.to_owned(),
                };
                lib.write(|tx| item.succeed(tx, &output))
            }
            Self::Graph { .. } => Err(AppError::new(ErrorCode::Internal)
                .with_detail("그래프는 항목으로 나눠 실행하지 않습니다")),
        }
    }
}

/// 받을 파일. 깊이 모델이거나 배경 제거 모델이다.
fn remote(depth: bool) -> [model::Remote; 2] {
    if depth {
        model::depth()
    } else {
        model::background()
    }
}

/// 작업 화면에 보여 줄 파일 이름을 함께 적는다.
fn named(lib: &Library, revision_ids: &[String]) -> Result<Vec<PipelineInput>> {
    lib.read(|c| {
        let one = |id: &String| {
            Ok(PipelineInput {
                revision_id: id.clone(),
                label: revision::get(c, id)?.file_name,
            })
        };
        revision_ids.iter().map(one).collect()
    })
}

type Sink = Box<dyn Fn(JobEvent) + Send + Sync>;

struct Shared {
    lib: Arc<Library>,
    services: Arc<Services>,
    scheduler: Scheduler,
    cancels: Mutex<HashMap<String, Cancel>>,
    closing: AtomicBool,
    sink: Sink,
}

/// 작업은 차례로 하나씩, 작업 안의 항목은 동시에 실행한다. 버리면 실행 중인 작업을 멈추고, 그 작업은 다음 시작 때
/// `interrupted`로 나타난다.
pub struct Jobs {
    shared: Arc<Shared>,
    queue: Option<mpsc::Sender<String>>,
    worker: Option<JoinHandle<()>>,
}

impl Jobs {
    /// 유료 서비스에 연결하지 않는다.
    pub fn start(
        lib: Arc<Library>,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        let offline = Services::testing("");
        Self::start_with(lib, offline.into(), Amounts::limits(), sink)
    }

    pub fn start_with(
        lib: Arc<Library>,
        services: Arc<Services>,
        limits: Amounts,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        lib.write(|tx| job::recover(tx))?;
        // 지난번에 갑자기 꺼졌으면 외부 프로그램에 준 사본이 남아 있다.
        let work = lib.root().join("work");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work)?;
        // 그림 하나를 나눠 계산하는 스레드도 같은 수로 줄인다. 이미 정해져 있으면 그대로 쓴다.
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(limits.threads as usize)
            .build_global();
        let shared = Arc::new(Shared {
            lib,
            services,
            scheduler: Scheduler::new(limits),
            cancels: Mutex::default(),
            closing: AtomicBool::new(false),
            sink: Box::new(sink),
        });
        let (queue, waiting) = mpsc::channel::<String>();
        let worker = std::thread::Builder::new().name("jobs".into()).spawn({
            let shared = shared.clone();
            move || {
                for id in waiting {
                    if shared.closing.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Err(e) = shared.run(&id) {
                        shared.abandon(&id, &e);
                    }
                    shared.cancels().remove(&id);
                }
            }
        })?;
        Ok(Self {
            shared,
            queue: Some(queue),
            worker: Some(worker),
        })
    }

    pub fn submit(&self, spec: &JobSpec) -> Result<String> {
        let labels = spec.labels();
        if labels.is_empty() {
            return Err(
                AppError::new(ErrorCode::InvalidInput).with_detail("처리할 항목이 없습니다")
            );
        }
        let json = serde_json::to_string(spec)?;
        let id = if let JobSpec::Graph {
            project_id,
            graph: g,
        } = spec
        {
            graph::check(g, &PixelNodes(&self.shared.lib))?;
            self.shared
                .lib
                .write(|tx| job::create_graph(tx, project_id, &json, g.rows()))?
        } else {
            self.shared.lib.write(|tx| {
                let id = job::create(tx, spec.kind(), spec.project_id(), &json, labels.len())?;
                if let JobSpec::Generate {
                    request,
                    approved_micros,
                    ..
                } = spec
                {
                    paid::approve(tx, &job::nodes(tx, &id)?[0].id, request, *approved_micros)?;
                }
                Ok(id)
            })?
        };
        self.enqueue(&id)?;
        Ok(id)
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        if self.shared.lib.write(|tx| job::cancel_queued(tx, id))? {
            let job = self.get(id)?;
            self.shared.emit(
                id,
                JobState::Cancelled,
                job.succeeded + job.failed,
                job.total,
            );
        } else if let Some(cancel) = self.shared.cancels().get(id) {
            cancel.cancel();
        }
        Ok(())
    }

    /// 성공하지 못한 항목만 다시 실행한다.
    pub fn retry(&self, id: &str) -> Result<()> {
        self.shared.lib.write(|tx| job::requeue(tx, id))?;
        self.enqueue(id)
    }

    pub fn get(&self, id: &str) -> Result<Job> {
        self.shared.lib.read(|c| job::get(c, id))
    }

    pub fn list(&self, limit: u32) -> Result<Vec<Job>> {
        self.shared.lib.read(|c| job::list(c, limit))
    }

    pub fn items(&self, id: &str) -> Result<Vec<JobItem>> {
        let (graph, nodes) = self
            .shared
            .lib
            .read(|c| Ok((job::graph(c, id)?, job::nodes(c, id)?)))?;
        let labels = serde_json::from_str::<JobSpec>(&graph)?.labels();
        Ok(nodes
            .into_iter()
            .zip(labels)
            .map(|(n, label)| JobItem {
                key: n.key,
                label,
                state: n.state,
                attempts: n.attempts,
                error: n.error,
                output: n.output,
                reused: n.reused_from.is_some(),
            })
            .collect())
    }

    fn enqueue(&self, id: &str) -> Result<()> {
        self.shared
            .cancels()
            .insert(id.to_owned(), Cancel::default());
        self.queue
            .as_ref()
            .and_then(|q| q.send(id.to_owned()).ok())
            .ok_or_else(|| {
                AppError::new(ErrorCode::Internal).with_detail("작업 실행기가 멈췄습니다")
            })
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Relaxed);
        self.shared.cancels().values().for_each(Cancel::cancel);
        self.queue = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Shared {
    fn cancels(&self) -> MutexGuard<'_, HashMap<String, Cancel>> {
        self.cancels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, id: &str, state: JobState, done: u32, total: u32) {
        (self.sink)(JobEvent {
            job_id: id.to_owned(),
            state,
            done,
            total,
        });
    }

    fn run(self: &Arc<Self>, id: &str) -> Result<()> {
        if !self.lib.write(|tx| job::claim(tx, id))? {
            return Ok(()); // 기다리는 동안 취소되었다.
        }
        let cancel = self.cancels().get(id).cloned().unwrap_or_default();
        let (graph, nodes) = self
            .lib
            .read(|c| Ok((job::graph(c, id)?, job::nodes(c, id)?)))?;
        let spec: JobSpec = serde_json::from_str(&graph)?;
        let total = nodes.len() as u32;
        let mut done = nodes
            .iter()
            .filter(|n| n.state == NodeState::Succeeded)
            .count() as u32;
        let mut throttle = Throttle::default();
        self.emit(id, JobState::Running, done, total);
        let mut tick = || {
            done += 1;
            if throttle.allow(Instant::now()) {
                self.emit(id, JobState::Running, done, total);
            }
        };
        let context = Context {
            lib: &self.lib,
            scheduler: &self.scheduler,
            cancel: &cancel,
            closing: &self.closing,
        };
        let state = if let JobSpec::Graph { graph, .. } = &spec {
            // ponytail: 지금은 AI 노드가 없어 고를 것이 없다. T2-13에서 사용자의 선택을 넘긴다.
            let choices = BTreeMap::new();
            graph::run(
                context,
                id,
                graph,
                &PixelNodes(&self.lib),
                &choices,
                &mut tick,
            )?
            .state
        } else {
            let report = (total == 1).then(|| self.report(id));
            run_items(context, &self.services, id, &spec, nodes, report, &mut tick)?
        };
        // 앱을 닫는 중이면 기록을 그대로 두고 다음 시작 때 복구한다.
        if state == JobState::Cancelled && self.closing.load(Ordering::Relaxed) {
            return Ok(());
        }
        self.lib.write(|tx| job::finish(tx, id, state))?;
        self.emit(id, state, done, total);
        Ok(())
    }

    /// 하나뿐인 항목이 어디까지 했는지 알린다. 마지막은 줄이지 않고 꼭 알린다.
    fn report(self: &Arc<Self>, id: &str) -> Report {
        let (shared, id) = (self.clone(), id.to_owned());
        let throttle = Mutex::new(Throttle::default());
        Arc::new(move |done, total| {
            let mut throttle = throttle.lock().unwrap_or_else(PoisonError::into_inner);
            if throttle.allow(Instant::now()) || done == total {
                shared.emit(&id, JobState::Running, done, total);
            }
        })
    }

    /// 항목이 아니라 실행기 자체가 실패했다. 라이브러리에 쓸 수 없을 때라 기록도 실패할 수 있다.
    fn abandon(&self, id: &str, error: &AppError) {
        tracing::error!(job = id, %error, "작업을 중단했습니다");
        let _ = self.lib.write(|tx| job::finish(tx, id, JobState::Failed));
        self.emit(id, JobState::Failed, 0, 0);
    }
}

/// 서로 상관없는 항목을 상한 안에서 동시에 실행한다.
fn run_items(
    context: Context<'_>,
    services: &Services,
    job_id: &str,
    spec: &JobSpec,
    nodes: Vec<job::Node>,
    report: Option<Report>,
    tick: &mut dyn FnMut(),
) -> Result<JobState> {
    let left = nodes
        .into_iter()
        .filter(|n| n.state == NodeState::Pending)
        .enumerate()
        .collect();
    let turns = Arc::<Turns>::default();
    let (mut failed, mut stopped) = (false, false);
    context.scheduler.run(
        left,
        |(_, node): &(usize, job::Node)| spec.need(context.lib, node.index),
        |(at, node)| {
            let turn = Arc::new(Turn::new(turns.clone(), at));
            context.attempt(&node.id, true, |attempt| {
                let item = Item {
                    job_id: Some(job_id.to_owned()),
                    attempt: Some(attempt.clone()),
                    cancel: context.cancel.clone(),
                    turn: Some(turn.clone()),
                    report: report.clone(),
                    more: false,
                };
                spec.run(context.lib, services, node.index, &item)
            })
        },
        |ended, queue| {
            match ended {
                Ended::Stopped => {
                    stopped = true;
                    queue.clear();
                    return Ok(());
                }
                Ended::Failed => failed = true,
                Ended::Done(()) => {}
            }
            tick();
            Ok(())
        },
    )?;
    Ok(match (stopped, failed) {
        (true, _) => JobState::Cancelled,
        (false, true) => JobState::Failed,
        (false, false) => JobState::Succeeded,
    })
}

/// 진행 이벤트를 초당 10회 이하로 줄인다. 상태가 바뀌는 이벤트에는 쓰지 않는다.
#[derive(Default)]
struct Throttle(Option<Instant>);

impl Throttle {
    fn allow(&mut self, now: Instant) -> bool {
        let ok = self
            .0
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(100));
        if ok {
            self.0 = Some(now);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    use studio_adapters::{mock::Server, provider::Secret};
    use studio_core::Service;
    use studio_core::{Category, ImportOutcome, JobOutput, SourceInfo, SourceOrigin};
    use studio_processing::{Rgba, RgbaImage, encode_png};
    use studio_storage::project;

    struct Env {
        dir: tempfile::TempDir,
        project: String,
    }

    impl Env {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let lib = Library::create(&dir.path().join("lib")).unwrap();
            let project = lib.write(|tx| project::create(tx, "시험", "")).unwrap().id;
            Self { dir, project }
        }
        fn open(&self) -> Arc<Library> {
            Arc::new(Library::open(&self.dir.path().join("lib")).unwrap())
        }
        /// 서로 다른 그림 `n`장.
        fn pictures(&self, n: u32) -> Vec<PathBuf> {
            (0..n)
                .map(|i| {
                    let im = RgbaImage::from_pixel(4, 4, Rgba([i as u8, (i >> 8) as u8, 1, 255]));
                    let path = self.dir.path().join(format!("{i}.png"));
                    fs::write(&path, encode_png(&im).unwrap()).unwrap();
                    path
                })
                .collect()
        }
        fn spec(&self, paths: Vec<PathBuf>) -> JobSpec {
            JobSpec::Import {
                units: paths.into_iter().map(Unit::from).collect(),
                options: ImportOptions {
                    project_id: self.project.clone(),
                    category: Category::Prop,
                    source: SourceInfo {
                        origin: SourceOrigin::Unknown,
                        url: None,
                        creator: None,
                        tool: None,
                        tool_version: None,
                    },
                    keep_unreadable: false,
                },
                ffmpeg: None,
            }
        }
    }

    fn count(lib: &Library, table: &str) -> u32 {
        lib.read(|c| Ok(c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?))
            .unwrap()
    }

    fn start(lib: &Arc<Library>) -> (Jobs, mpsc::Receiver<JobEvent>) {
        let (tx, rx) = mpsc::channel();
        (
            Jobs::start(lib.clone(), move |e| drop(tx.send(e))).unwrap(),
            rx,
        )
    }

    fn wait(rx: &mpsc::Receiver<JobEvent>) -> JobEvent {
        loop {
            let e = rx
                .recv_timeout(Duration::from_secs(30))
                .expect("작업이 끝나지 않았다");
            if !matches!(e.state, JobState::Queued | JobState::Running) {
                return e;
            }
        }
    }

    fn folder_is_empty(lib: &Library, name: &str) -> bool {
        fs::read_dir(lib.root().join(name))
            .unwrap()
            .next()
            .is_none()
    }

    #[test]
    fn failed_items_do_not_stop_others_and_retry_runs_only_them() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let mut paths = env.pictures(3);
        let late = env.dir.path().join("나중에.png");
        paths.insert(1, late.clone());
        let id = jobs.submit(&env.spec(paths)).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Failed, 4, 4));
        let items = jobs.items(&id).unwrap();
        assert_eq!(items[1].label, "나중에.png");
        assert_eq!(items[1].state, NodeState::Failed);
        assert_eq!(items[1].error.as_ref().unwrap().code, ErrorCode::Io);
        assert_eq!(items[1].output, None);
        let Some(JobOutput::Import(report)) = &items[0].output else {
            panic!("파일별 보고서가 남아야 한다: {:?}", items[0]);
        };
        assert_eq!(report.outcome, studio_core::ImportOutcome::Imported);
        assert!(report.asset_id.is_some());
        assert_eq!(count(&lib, "asset"), 3);

        fs::copy(env.dir.path().join("0.png"), &late).unwrap();
        fs::write(&late, encode_png(&RgbaImage::new(9, 9)).unwrap()).unwrap();
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        let items = jobs.items(&id).unwrap();
        assert_eq!(
            items.iter().map(|i| i.attempts).collect::<Vec<_>>(),
            [1, 2, 1, 1]
        );
        assert_eq!(count(&lib, "asset"), 4);
        assert_eq!(jobs.retry(&id).unwrap_err().code, ErrorCode::InvalidState);
    }

    #[test]
    fn tc_m18_09_unapproved_download_job_fails_before_any_request() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let folder = env.dir.path().join("models");
        let spec = JobSpec::Download {
            folder: folder.clone(),
            approved: BTreeSet::new(),
            depth: true,
        };
        let id = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        for item in jobs.items(&id).unwrap() {
            assert_eq!(item.error.unwrap().code, ErrorCode::ApprovalNeeded);
        }
        assert!(!folder.exists());
    }

    #[test]
    fn tc_m19_02_cancel_leaves_no_output_or_temporary_files() {
        let env = Env::new();
        let lib = env.open();
        // 첫 진행 이벤트가 온 순간, 즉 첫 항목을 시작하기 전에 취소한다.
        let (tx, rx) = mpsc::channel();
        let slot: Arc<Mutex<Option<Arc<Jobs>>>> = Arc::default();
        let seen = slot.clone();
        let jobs = Arc::new(
            Jobs::start(lib.clone(), move |e: JobEvent| {
                if e.state == JobState::Running
                    && let Some(jobs) = seen.lock().unwrap().as_ref()
                {
                    jobs.cancel(&e.job_id).unwrap();
                }
                drop(tx.send(e));
            })
            .unwrap(),
        );
        *slot.lock().unwrap() = Some(jobs.clone());
        let id = jobs.submit(&env.spec(env.pictures(5))).unwrap();
        assert_eq!(wait(&rx).state, JobState::Cancelled);
        assert_eq!(
            (
                count(&lib, "asset"),
                count(&lib, "blob"),
                count(&lib, "import_journal")
            ),
            (0, 0, 0)
        );
        assert!(folder_is_empty(&lib, "staging") && folder_is_empty(&lib, "work"));
        assert_eq!(jobs.get(&id).unwrap().state, JobState::Cancelled);

        // 취소한 작업도 다시 실행할 수 있다.
        *slot.lock().unwrap() = None;
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(count(&lib, "asset"), 5);
    }

    #[test]
    fn closing_the_app_marks_running_and_waiting_jobs_interrupted() {
        let env = Env::new();
        let lib = env.open();
        let (first, second) = {
            let (jobs, rx) = start(&lib);
            let first = jobs.submit(&env.spec(env.pictures(300))).unwrap();
            let second = jobs.submit(&env.spec(env.pictures(2))).unwrap();
            rx.recv().unwrap();
            (first, second)
        };
        let done = count(&lib, "asset");
        assert!(done < 300);
        let (jobs, rx) = start(&lib);
        for id in [&first, &second] {
            assert_eq!(jobs.get(id).unwrap().state, JobState::Interrupted);
        }
        jobs.retry(&first).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(
            count(&lib, "asset"),
            300,
            "이미 끝난 항목을 다시 등록하지 않는다"
        );
    }

    #[test]
    fn pipeline_job_converts_each_input_once() {
        use crate::testing::Env;
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let source = || Env::source(SourceOrigin::SelfMade);
        let ids: Vec<_> = (0..3)
            .map(|i| {
                env.import(&format!("{i}.png"), &Env::picture(i), source())
                    .1
            })
            .collect();
        let (jobs, rx) = start(&env.lib);
        let before = env.count("revision");
        let spec = JobSpec::pipeline(&env.lib, &env.project, &ids, recipe.clone()).unwrap();
        let id = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(env.count("revision"), before + 3);
        let item = jobs.items(&id).unwrap().remove(2);
        assert_eq!(item.label, "2.png");
        let Some(JobOutput::Revision {
            revision_id,
            asset_id,
        }) = item.output
        else {
            panic!("만든 리비전을 알 수 있어야 한다");
        };
        let made = env.lib.read(|c| revision::get(c, &revision_id)).unwrap();
        assert_eq!(asset_id.as_ref(), Some(&made.asset_id));
        assert_eq!(made.parent_id.as_ref(), Some(&ids[2]));
        let e = JobSpec::pipeline(&env.lib, &env.project, &["없음".into()], recipe).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }

    #[test]
    fn tc_m19_04_only_failed_items_run_again() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let mut paths = env.pictures(97);
        let late: Vec<_> = (0..3)
            .map(|i| env.dir.path().join(format!("나중에 {i}.png")))
            .collect();
        for (path, at) in late.iter().zip([5, 50, 99]) {
            paths.insert(at, path.clone());
        }
        let id = jobs.submit(&env.spec(paths)).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Failed, 100, 100));
        let job = jobs.get(&id).unwrap();
        assert_eq!((job.succeeded, job.failed), (97, 3));
        assert_eq!(count(&lib, "asset"), 97);

        for (i, path) in late.iter().enumerate() {
            let side = 200 + i as u32;
            fs::write(path, encode_png(&RgbaImage::new(side, side)).unwrap()).unwrap();
        }
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        let again: Vec<_> = jobs
            .items(&id)
            .unwrap()
            .into_iter()
            .filter(|i| i.attempts > 1)
            .map(|i| (i.label, i.attempts))
            .collect();
        let want = [0, 1, 2].map(|i| (format!("나중에 {i}.png"), 2));
        assert_eq!(again, want);
        assert_eq!(count(&lib, "job_attempt"), 103);
        assert_eq!((count(&lib, "asset"), count(&lib, "revision")), (100, 100));
    }

    #[test]
    fn the_same_picture_twice_in_one_job_makes_one_asset() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let picture = env.pictures(1).remove(0);
        let id = jobs.submit(&env.spec(vec![picture; 40])).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!((count(&lib, "asset"), count(&lib, "blob")), (1, 1));
        let outcomes: Vec<_> = jobs
            .items(&id)
            .unwrap()
            .into_iter()
            .map(|i| match i.output {
                Some(JobOutput::Import(r)) => r.outcome,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(outcomes[0], ImportOutcome::Imported, "첫 파일이 등록된다");
        assert!(outcomes[1..].iter().all(|o| *o == ImportOutcome::Duplicate));
    }

    #[test]
    fn results_are_registered_in_the_order_of_the_list() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let mut paths = env.pictures(12);
        // 큰 그림이 늦게 끝나고, 없는 파일이 끼어도 순서는 그대로다.
        for at in [0, 5] {
            let path = env.dir.path().join(format!("큰 그림 {at}.png"));
            let picture = RgbaImage::from_pixel(1500, 1500 + at as u32, Rgba([9, 9, 9, 255]));
            fs::write(&path, encode_png(&picture).unwrap()).unwrap();
            paths.insert(at, path);
        }
        paths.insert(3, env.dir.path().join("없음.png"));
        let id = jobs.submit(&env.spec(paths)).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        let listed: Vec<_> = jobs
            .items(&id)
            .unwrap()
            .into_iter()
            .filter_map(|i| match i.output {
                Some(JobOutput::Import(r)) => r.asset_id,
                _ => None,
            })
            .collect();
        assert_eq!(listed.len(), 14);
        assert!(listed.is_sorted(), "ID는 만든 순서대로 커진다");
    }

    #[test]
    fn tc_m19_03_work_over_the_memory_budget_still_finishes() {
        let env = Env::new();
        let lib = env.open();
        let (tx, rx) = mpsc::channel();
        let limits = Amounts {
            memory: 1,
            ..Amounts::limits()
        };
        let jobs = Jobs::start_with(
            lib.clone(),
            Services::testing("").into(),
            limits,
            move |e| drop(tx.send(e)),
        )
        .unwrap();
        jobs.submit(&env.spec(env.pictures(10))).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(count(&lib, "asset"), 10);
    }

    #[test]
    fn a_file_in_use_is_tried_again_a_few_times() {
        use std::os::windows::fs::OpenOptionsExt;
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let picture = env.pictures(1).remove(0);
        let lock = || fs::File::options().read(true).share_mode(0).open(&picture);
        let held = lock().unwrap();
        let id = jobs.submit(&env.spec(vec![picture.clone()])).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        let item = jobs.items(&id).unwrap().remove(0);
        assert_eq!(item.attempts, 4, "처음 한 번과 자동 재시도 세 번");
        assert_eq!(item.error.unwrap().code, ErrorCode::FileBusy);

        jobs.retry(&id).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        drop(held);
        assert_eq!(wait(&rx).state, JobState::Succeeded);
    }

    #[test]
    fn graph_job_runs_and_says_what_was_reused() {
        use crate::testing::Env;
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let source = Env::source(SourceOrigin::SelfMade);
        let (_, original) = env.import("원화.png", &Env::picture(1), source);
        let hash = env.lib.read(|c| revision::get(c, &original)).unwrap().hash;
        let graph: Graph = serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "inputs": { "$input": { "type": "image", "hash": hash } },
            "nodes": recipe.nodes,
        }))
        .unwrap();
        let spec = |graph| JobSpec::Graph {
            project_id: env.project.clone(),
            graph,
        };
        let (jobs, rx) = start(&env.lib);
        for reused in [false, true] {
            let id = jobs.submit(&spec(graph.clone())).unwrap();
            let e = wait(&rx);
            assert_eq!(e.state, JobState::Succeeded);
            assert_eq!((e.done, e.total), (e.total, recipe.nodes.len() as u32));
            let items = jobs.items(&id).unwrap();
            let names = |list: Vec<&str>| list.into_iter().map(str::to_owned).collect::<Vec<_>>();
            assert_eq!(
                items.iter().map(|i| i.label.clone()).collect::<Vec<_>>(),
                names(recipe.nodes.iter().map(|n| n.key.as_str()).collect())
            );
            assert!(items.iter().all(|i| i.key == i.label && i.reused == reused));
        }

        let before = env.count("job");
        let mut wrong = graph;
        wrong.nodes[0].inputs.clear();
        let e = jobs.submit(&spec(wrong)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert_eq!(env.count("job"), before, "거부한 그래프는 저장하지 않는다");
    }

    #[test]
    fn export_job_reports_why_it_was_refused() {
        use crate::testing::Env;
        use studio_core::ExportUsage;
        let env = Env::new();
        let (_, id) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let (jobs, rx) = start(&env.lib);
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: env.dir.path().to_string_lossy().into_owned(),
            usage: ExportUsage::Commercial,
            items: vec![studio_core::ExportItemRequest {
                revision_id: id,
                path: None,
            }],
        };
        let spec = JobSpec::Export {
            request,
            plan_hash: String::new(),
            overwrite: false,
        };
        let job = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        let error = jobs.items(&job).unwrap().remove(0).error.unwrap();
        assert_eq!(error.code, ErrorCode::NotApproved);
    }

    /// 자식 프로세스를 실제로 강제 종료한다. 정리 코드가 전혀 실행되지 않는 경우를 확인한다.
    #[test]
    fn tc_m19_01_killed_process_can_be_resumed() {
        const ROOT: &str = "STUDIO_TEST_KILL_ROOT";
        if let Ok(root) = std::env::var(ROOT) {
            let spec: JobSpec =
                serde_json::from_str(&fs::read_to_string(format!("{root}/spec.json")).unwrap())
                    .unwrap();
            let lib = Arc::new(Library::open(&Path::new(&root).join("lib")).unwrap());
            let jobs = Jobs::start(lib, |_| {}).unwrap();
            jobs.submit(&spec).unwrap();
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        let env = Env::new();
        let spec = env.spec(env.pictures(1500));
        fs::write(
            env.dir.path().join("spec.json"),
            serde_json::to_string(&spec).unwrap(),
        )
        .unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "jobs::tests::tc_m19_01_killed_process_can_be_resumed",
                "--exact",
            ])
            .env(ROOT, env.dir.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let blobs = env.dir.path().join("lib/blobs");
        let begin = Instant::now();
        while fs::read_dir(&blobs).unwrap().count() < 3 {
            assert!(
                begin.elapsed() < Duration::from_secs(30),
                "자식이 시작하지 않았다"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        child.kill().unwrap();
        child.wait().unwrap();

        let lib = env.open();
        assert_eq!(count(&lib, "import_journal"), 0);
        assert!(folder_is_empty(&lib, "staging"));
        let before = count(&lib, "asset");
        assert!(before < 1500, "종료 전에 작업이 끝나 버렸다");
        let (jobs, _rx) = start(&lib);
        let job = jobs.list(10).unwrap().remove(0);
        assert_eq!(job.state, JobState::Interrupted);
        assert_eq!(
            job.succeeded, before,
            "등록한 에셋과 성공 기록이 같아야 한다"
        );
        // 남은 항목을 모두 돌리면 오래 걸리므로 다시 실행되는 것까지만 본다.
        jobs.retry(&job.id).unwrap();
        while count(&lib, "asset") <= before {
            assert!(begin.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
        let twice: u32 = lib
            .read(|c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM (SELECT blob_hash FROM revision_file GROUP BY blob_hash HAVING count(*) > 1)",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(twice, 0);
    }

    #[test]
    fn tc_m19_05_progress_is_limited_to_ten_per_second() {
        let begin = Instant::now();
        let mut throttle = Throttle::default();
        let sent = (0..1000)
            .filter(|i| throttle.allow(begin + Duration::from_millis(*i)))
            .count();
        assert!((5..=10).contains(&sent), "{sent}");
    }

    #[test]
    fn tc_m19_05_last_state_always_arrives() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        jobs.submit(&env.spec(env.pictures(30))).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Succeeded, 30, 30));
    }

    /// 응답은 공식 문서의 예시를 옮긴 것이다. 진짜 서비스에서 받은 것이 아니다.
    #[test]
    fn tc_m18_11_retro_diffusion_from_approval_to_asset() {
        let env = Env::new();
        let picture = base64::prelude::BASE64_STANDARD.encode(crate::testing::Env::picture(9));
        let service = Server::start(move |r| {
            let text = match r.line.as_str() {
                "POST /inferences" if r.body.contains("check_cost") => {
                    r#"{"balance_cost":0.05,"model":"check_cost","base64_images":[],"remaining_balance":9.5}"#.into()
                }
                "POST /inferences" if r.body.contains("나쁜") => {
                    r#"{"status":"accepted","task_id":"bad"}"#.into()
                }
                "POST /inferences" => r#"{"status":"accepted","task_id":"good"}"#.into(),
                "GET /inferences/tasks/bad" => {
                    r#"{"status":"failed","error":{"code":"generation_failed","message":"no"}}"#.into()
                }
                _ => format!(
                    r#"{{"status":"succeeded","result":{{"balance_cost":0.05,"base64_images":["{picture}"],"model":"rd_lite","remaining_balance":9.45}}}}"#
                ),
            };
            Some((200, text.into_bytes()))
        });
        let services = Arc::new(Services::testing(&service.url));
        let key = Secret::new("rdpk-test-0123").unwrap();
        services.keys.set(Service::RetroDiffusion, key).unwrap();
        let lib = env.open();
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start_with(lib.clone(), services, Amounts::limits(), move |e| {
            drop(tx.send(e))
        })
        .unwrap();
        let spec = |prompt: &str, approved_micros| JobSpec::Generate {
            project_id: env.project.clone(),
            category: Category::Character,
            request: GenerateRequest {
                service: Service::RetroDiffusion,
                style: "rd_lite__default".into(),
                prompt: prompt.into(),
                width: 32,
                height: 32,
                transparent: true,
                seed: None,
            },
            approved_micros,
        };
        let paid = || {
            let all = service.seen();
            all.iter()
                .filter(|r| r.line == "POST /inferences" && !r.body.contains("check_cost"))
                .count()
        };
        // 승인한 금액이 견적보다 적으면 보내지 않는다.
        jobs.submit(&spec("기사", 49_999)).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        assert_eq!(paid(), 0);

        let id = jobs.submit(&spec("기사", 50_000)).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(paid(), 1);
        let item = jobs.items(&id).unwrap().remove(0);
        let Some(JobOutput::Import(report)) = item.output else {
            panic!("{item:?}")
        };
        let asset = report.asset_id.unwrap();
        let made = lib
            .read(|c| studio_storage::asset::detail(c, &asset))
            .unwrap();
        let made = made.generated.unwrap();
        assert_eq!(
            (made.request.prompt.as_str(), made.model.as_str()),
            ("기사", "rd_lite")
        );
        assert_eq!(
            (made.approved_micros, made.spent_micros),
            (50_000, Some(50_000))
        );

        // 서비스가 실패를 알리면 다시 눌러도 새 승인 없이 보내지 않는다.
        let id = jobs.submit(&spec("나쁜 기사", 50_000)).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        assert_eq!(paid(), 2);
        assert_eq!(count(&lib, "asset"), 1);
    }
}
