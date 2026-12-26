// Rust 명령을 타입과 함께 부르는 유일한 통로. 명령 이름은 src-tauri의 테스트가 대조한다.
import {
  Channel,
  type InvokeArgs,
  type InvokeOptions,
  invoke,
} from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppError } from "./bindings/AppError";
import type { AssetDetail } from "./bindings/AssetDetail";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { AssetPage } from "./bindings/AssetPage";
import type { Category } from "./bindings/Category";
import type { Comparison } from "./bindings/Comparison";
import type { DecisionRequest } from "./bindings/DecisionRequest";
import type { ExportItemRequest } from "./bindings/ExportItemRequest";
import type { ExportPlan } from "./bindings/ExportPlan";
import type { ExportUsage } from "./bindings/ExportUsage";
import type { Finding } from "./bindings/Finding";
import type { GeneratePrice } from "./bindings/GeneratePrice";
import type { GenerateRequest } from "./bindings/GenerateRequest";
import type { ImportOptions } from "./bindings/ImportOptions";
import type { Job } from "./bindings/Job";
import type { JobEvent } from "./bindings/JobEvent";
import type { JobItem } from "./bindings/JobItem";
import type { LibraryInfo } from "./bindings/LibraryInfo";
import type { License } from "./bindings/License";
import type { LicenseTerms } from "./bindings/LicenseTerms";
import type { ModelNormalize } from "./bindings/ModelNormalize";
import type { Picked } from "./bindings/Picked";
import type { PresetRevision } from "./bindings/PresetRevision";
import type { PreviewInfo } from "./bindings/PreviewInfo";
import type { Project } from "./bindings/Project";
import type { ProjectChange } from "./bindings/ProjectChange";
import type { Recipe } from "./bindings/Recipe";
import type { ReferenceCheck } from "./bindings/ReferenceCheck";
import type { ReferencePlace } from "./bindings/ReferencePlace";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import type { RenderChoice } from "./bindings/RenderChoice";
import type { RenderLook } from "./bindings/RenderLook";
import type { ResourceLimits } from "./bindings/ResourceLimits";
import type { Revision } from "./bindings/Revision";
import type { Rights } from "./bindings/Rights";
import type { Service } from "./bindings/Service";
import type { ServiceInfo } from "./bindings/ServiceInfo";
import type { SettingsView } from "./bindings/SettingsView";
import type { SheetMeta } from "./bindings/SheetMeta";
import type { SheetPack } from "./bindings/SheetPack";
import type { SheetSplit } from "./bindings/SheetSplit";
import type { SourceInfo } from "./bindings/SourceInfo";
import type { StylePreset } from "./bindings/StylePreset";
import type { ToolKind } from "./bindings/ToolKind";
import type { TurnPick } from "./bindings/TurnPick";
import type { Turntable } from "./bindings/Turntable";

/** 실패하면 항상 `AppError`를 던진다. */
async function call<T>(
  command: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
): Promise<T> {
  try {
    return await invoke<T>(command, args, options);
  } catch (e) {
    if (typeof e === "object" && e !== null && "code" in e) throw e as AppError;
    throw {
      code: "INTERNAL",
      message: "예상하지 못한 오류가 발생했습니다",
      detail: String(e),
      retriable: false,
      actions: [],
    } satisfies AppError;
  }
}

type ExportArgs = {
  projectId: string;
  /** `exportPick`이 돌려준 토큰 */
  folder: string;
  usage: ExportUsage;
  items: ExportItemRequest[];
};

export const ipc = {
  libraryStatus: () => call<LibraryInfo>("library_status"),
  libraryPick: () => call<Picked | null>("library_pick"),
  libraryOpen: (token: string) => call<LibraryInfo>("library_open", { token }),
  libraryCreate: (token: string | null) =>
    call<LibraryInfo>("library_create", { token }),

  projectList: () => call<Project[]>("project_list"),
  projectCreate: (name: string, description: string) =>
    call<Project>("project_create", { name, description }),
  projectUpdate: (id: string, change: ProjectChange) =>
    call<Project>("project_update", { id, change }),

  pickFiles: () => call<Picked | null>("pick_files"),
  /** 가져올 것을 고른다. 폴더와 ZIP은 안에 든 것이 하나씩 나온다. */
  pickImport: (folder: boolean) =>
    call<Picked | null>("pick_import", { folder }),
  importStart: (token: string, options: ImportOptions) =>
    call<string>("import_start", { token, options }),

  assetList: (filter: AssetFilter, after: string | null) =>
    call<AssetPage>("asset_list", { filter, after }),
  assetGet: (id: string) => call<AssetDetail>("asset_get", { id }),
  assetRename: (id: string, name: string) =>
    call<null>("asset_rename", { id, name }),
  assetDelete: (ids: string[], deleted: boolean) =>
    call<null>("asset_delete", { ids, deleted }),
  revisionDelete: (id: string, deleted: boolean) =>
    call<null>("revision_delete", { id, deleted }),
  referenceList: (projectId: string) =>
    call<ReferenceSet[]>("reference_list", { projectId }),
  /** `id`가 없으면 새로 만들고, 있으면 이름과 그림을 통째로 바꾼다. */
  referenceSave: (
    id: string | null,
    projectId: string,
    name: string,
    places: ReferencePlace[],
  ) => call<ReferenceSet>("reference_save", { id, projectId, name, places }),
  /** 묶음의 그림을 같은 키와 발 위치로 맞춘다. */
  referenceAlign: (id: string) => call<string>("reference_align", { id }),
  /** 맞춘 묶음의 그림이 쓸 만한지, 서로 맞는지 본다. */
  referenceCheck: (id: string) =>
    call<ReferenceCheck>("reference_check", { id }),
  referenceDelete: (id: string, deleted: boolean) =>
    call<null>("reference_delete", { id, deleted }),
  settingsGet: () => call<SettingsView>("settings_get"),
  settingsLimits: (limits: ResourceLimits) =>
    call<null>("settings_limits", { limits }),
  modelDownload: (approved: string[], depth: boolean) =>
    call<string>("model_download", { approved, depth }),
  depthEstimate: (projectId: string, revisionId: string, look: RenderLook) =>
    call<string>("depth_estimate", { projectId, revisionId, look }),
  backgroundRemove: (projectId: string, revisionIds: string[]) =>
    call<string>("background_remove", { projectId, revisionIds }),
  serviceList: () => call<ServiceInfo[]>("service_list"),
  serviceKeySave: (service: Service, key: string) =>
    call<null>("service_key_save", { service, key }),
  serviceKeyRemove: (service: Service) =>
    call<null>("service_key_remove", { service }),
  generatePrice: (request: GenerateRequest) =>
    call<GeneratePrice>("generate_price", { request }),
  generateStart: (
    projectId: string,
    category: Category,
    request: GenerateRequest,
    approvedMicros: number,
  ) =>
    call<string>("generate_start", {
      projectId,
      category,
      request,
      approvedMicros,
    }),
  toolPick: (kind: ToolKind) => call<null>("tool_pick", { kind }),
  toolReset: (kind: ToolKind) => call<null>("tool_reset", { kind }),
  tagList: () => call<string[]>("tag_list"),
  tagChange: (assetIds: string[], add: string[], remove: string[]) =>
    call<null>("tag_change", { assetIds, add, remove }),

  sourceSet: (assetId: string, source: SourceInfo) =>
    call<null>("source_set", { assetId, source }),
  licenseList: () => call<License[]>("license_list"),
  licenseAdd: (terms: LicenseTerms, proof: string | null, assetIds: string[]) =>
    call<License>("license_add", { terms, proof, assetIds }),
  licenseAttach: (assetId: string, licenseId: string) =>
    call<null>("license_attach", { assetId, licenseId }),
  licenseDetach: (assetId: string, licenseId: string) =>
    call<null>("license_detach", { assetId, licenseId }),
  rightsGet: (revisionId: string) => call<Rights>("rights_get", { revisionId }),

  presetList: () => call<PresetRevision[]>("preset_list"),
  presetSave: (name: string, spec: StylePreset) =>
    call<PresetRevision>("preset_save", { name, spec }),
  pipelineRecipe: (presetRevisionId: string) =>
    call<Recipe>("pipeline_recipe", { presetRevisionId }),
  pipelinePreview: (revisionId: string, recipe: Recipe) =>
    call<PreviewInfo>("pipeline_preview", { revisionId, recipe }),
  pipelineRun: (projectId: string, revisionIds: string[], recipe: Recipe) =>
    call<string>("pipeline_run", { projectId, revisionIds, recipe }),

  sheetInfo: (revisionId: string) =>
    call<SheetMeta | null>("sheet_info", { revisionId }),
  /** 여러 그림을 시트 한 장으로 묶어 새 에셋으로 만든다. */
  sheetPack: (
    projectId: string,
    revisionIds: string[],
    name: string,
    options: SheetPack,
  ) => call<string>("sheet_pack", { projectId, revisionIds, name, options }),
  sheetSplit: (projectId: string, revisionId: string, options: SheetSplit) =>
    call<string>("sheet_split", { projectId, revisionId, options }),
  sheetUnfold: (projectId: string, revisionId: string) =>
    call<string>("sheet_unfold", { projectId, revisionId }),
  sheetAseprite: (projectId: string, revisionId: string) =>
    call<string>("sheet_aseprite", { projectId, revisionId }),
  modelNormalize: (
    projectId: string,
    revisionId: string,
    options: ModelNormalize,
  ) => call<string>("model_normalize", { projectId, revisionId, options }),
  modelDrawn: (revision: string, png: ArrayBuffer) =>
    call<null>("model_drawn", png, { headers: { revision } }),
  modelRender: (projectId: string, revisionId: string, how: RenderChoice) =>
    call<string>("model_render", { projectId, revisionId, how }),
  soundOgg: (projectId: string, revisionIds: string[], quality: number) =>
    call<string>("sound_ogg", { projectId, revisionIds, quality }),
  /** 영상의 그림마다 본 방향을 짐작한다. 몇 초 걸린다. */
  turntableRead: (revisionId: string) =>
    call<Turntable>("turntable_read", { revisionId }),
  turntableSplit: (projectId: string, revisionId: string, picks: TurnPick[]) =>
    call<string>("turntable_split", { projectId, revisionId, picks }),
  svgRaster: (projectId: string, revisionId: string, side: number) =>
    call<string>("svg_raster", { projectId, revisionId, side }),

  revisionFindings: (revisionId: string) =>
    call<Finding[]>("revision_findings", { revisionId }),
  modelCheck: (revisionId: string, projectId: string) =>
    call<Finding[]>("model_check", { revisionId, projectId }),
  revisionCompare: (a: string, b: string) =>
    call<Comparison>("revision_compare", { a, b }),
  revisionDecide: (request: DecisionRequest) =>
    call<Revision>("revision_decide", { request }),

  jobList: () => call<Job[]>("job_list"),
  jobItems: (id: string) => call<JobItem[]>("job_items", { id }),
  jobCancel: (id: string) => call<null>("job_cancel", { id }),
  jobRetry: (id: string) => call<null>("job_retry", { id }),
  jobSubscribe: (onEvent: (event: JobEvent) => void) =>
    call<null>("job_subscribe", { channel: new Channel<JobEvent>(onEvent) }),

  exportPick: () => call<Picked | null>("export_pick"),
  exportPlan: (args: ExportArgs) => call<ExportPlan>("export_plan", args),
  exportRun: (args: ExportArgs & { planHash: string; overwrite: boolean }) =>
    call<string>("export_run", args),
};

/** 창에 끌어다 놓은 파일을 받는다. 돌려받은 함수를 부르면 멈춘다. */
export const onFilesDropped = (handle: (picked: Picked) => void) =>
  listen<Picked>("files-dropped", (e) => handle(e.payload));

/** 리비전 이미지 주소. `full`은 원본 파일이다. */
export const thumbUrl = (revisionId: string, size: 128 | 256 | 512 | "full") =>
  `http://thumb.localhost/${revisionId}/${size}`;
/** 소리나 영상 */
export const soundUrl = (revisionId: string) =>
  `http://sound.localhost/${revisionId}`;
/**
 * 3D 모델이나, `name`을 주면 모델과 함께 보관한 파일의 주소. 이름의 `/`는 주소의 칸이 아니다.
 * glTF에 적힌 이름은 이미 `%20`처럼 바뀌어 있다.
 */
export const modelUrl = (revisionId: string, name = "", escaped = false) =>
  `http://model.localhost/${revisionId}/${
    escaped
      ? name.replace(/[^%\w.-]/gu, encodeURIComponent)
      : encodeURIComponent(name)
  }`;
export const previewUrl = (id: string) => `http://preview.localhost/${id}`;
