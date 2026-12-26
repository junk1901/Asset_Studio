// 화면이 보여 줄 문구와 판단. 화면 부품과 Rust 호출을 쓰지 않는다.

import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { AudioInfo } from "./bindings/AudioInfo";
import type { Category } from "./bindings/Category";
import type { Clip } from "./bindings/Clip";
import type { Direction } from "./bindings/Direction";
import type { Finding } from "./bindings/Finding";
import type { ImportOutcome } from "./bindings/ImportOutcome";
import type { Job } from "./bindings/Job";
import type { JobEvent } from "./bindings/JobEvent";
import type { JobItem } from "./bindings/JobItem";
import type { JobKind } from "./bindings/JobKind";
import type { JobState } from "./bindings/JobState";
import type { LicenseTerms } from "./bindings/LicenseTerms";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { ModelNormalize } from "./bindings/ModelNormalize";
import type { Node } from "./bindings/Node";
import type { NodeState } from "./bindings/NodeState";
import type { Permission } from "./bindings/Permission";
import type { PixelResize } from "./bindings/PixelResize";
import type { Recipe } from "./bindings/Recipe";
import type { ReferenceView } from "./bindings/ReferenceView";
import type { RenderLook } from "./bindings/RenderLook";
import type { Revision } from "./bindings/Revision";
import type { RevisionState } from "./bindings/RevisionState";
import type { RightsState } from "./bindings/RightsState";
import type { Service } from "./bindings/Service";
import type { SheetRow } from "./bindings/SheetRow";
import type { SourceOrigin } from "./bindings/SourceOrigin";
import type { StylePreset } from "./bindings/StylePreset";
import type { TurnFrame } from "./bindings/TurnFrame";
import type { TurnVerdict } from "./bindings/TurnVerdict";
import type { UpAxis } from "./bindings/UpAxis";
import type { UserAction } from "./bindings/UserAction";
import type { VideoInfo } from "./bindings/VideoInfo";

export const CATEGORY: Record<Category, string> = {
  character: "캐릭터",
  prop: "소품",
  building: "건물",
  background: "배경",
  tile: "타일",
  ui: "UI",
  vfx: "효과",
  audio: "소리",
  palette: "팔레트",
  reference: "참고 자료",
  base_mesh: "베이스 메시",
  other: "기타",
};
export const ORIGIN: Record<SourceOrigin, string> = {
  unknown: "모름",
  self_made: "직접 제작",
  store: "스토어·무료 배포",
  ai_generated: "AI 생성",
  editor: "편집 도구",
  derived: "다른 에셋에서 만든 것",
};
export const STATE: Record<RevisionState, string> = {
  draft: "원본",
  in_review: "확인 전",
  approved: "쓰기로 함",
  rejected: "쓰지 않기로 함",
  superseded: "전에 쓰던 것",
};
export const RIGHTS: Record<RightsState, string> = {
  cleared: "확인됨",
  review_required: "증빙 필요",
  unknown: "확인 안 됨",
  restricted: "사용 제한",
};
export const PERMISSION: Record<Permission, string> = {
  unknown: "모름",
  yes: "허용",
  no: "금지",
};
export const OUTCOME: Record<ImportOutcome, string> = {
  imported: "등록됨",
  stored_only: "보관만",
  duplicate: "이미 있음",
  rejected: "실패",
};
export const ITEM_STATE: Record<NodeState, string> = {
  pending: "기다리는 중",
  running: "처리 중",
  awaiting_review: "확인 필요",
  succeeded: "완료",
  failed: "실패",
  cancelled: "취소됨",
  skipped: "건너뜀",
};
const JOB_KIND: Record<JobKind, string> = {
  import: "가져오기",
  pipeline: "변환",
  export: "내보내기",
  maintenance: "내려받기",
  generate: "그림 생성",
};
const JOB_STATE: Record<JobState, string> = {
  queued: "기다리는 중",
  running: "실행 중",
  awaiting_review: "확인 필요",
  succeeded: "완료",
  failed: "실패",
  cancelled: "취소됨",
  interrupted: "앱이 꺼져 중단됨",
};
const MISSING: Record<string, string> = {
  license: "라이선스",
  creator: "제작자",
  name: "라이선스 이름",
  source_url: "출처 주소",
  commercial_use: "상업 이용 조건",
  modification: "수정 조건",
  attribution_text: "표시할 문구",
  proof: "증빙 파일",
};
const HINT: Record<UserAction, string> = {
  retry: "다시 시도해 주세요.",
  choose_folder: "다른 폴더를 골라 주세요.",
  update_app: "앱을 업데이트해 주세요.",
  open_log: "앱 로그에 자세한 기록이 있습니다.",
  pick_file: "다른 파일을 골라 주세요.",
  keep_original_only: "보관만 하려면 읽지 못한 파일도 보관하기를 켜세요.",
  refresh: "화면을 새로 열어 확인해 주세요.",
  edit_input: "입력한 값을 고쳐 주세요.",
  review_issues: "검사 결과를 확인해 주세요.",
  review_rights: "출처와 라이선스를 확인해 주세요.",
  confirm_overwrite: "바뀌는 파일을 확인해 주세요.",
  open_settings: "설정 화면에서 확인해 주세요.",
};

export const hints = (e: AppError) => e.actions.map((a) => HINT[a]).join(" ");
export const missingText = (missing: string[]) =>
  missing.map((m) => MISSING[m] ?? m).join(", ");

export const isPalette = (format: string) => ["gpl", "hex"].includes(format);
export const isAse = (format: string) => ["ase", "aseprite"].includes(format);
export const isImage = (r: { width: number | null }) => r.width !== null;
/** OGG로 바꿀 수 있는 원본. Rust의 `sound::readable`과 같아야 한다. */
export const isSound = (format: string) =>
  ["wav", "mp3", "m4a"].includes(format);
/** 목록의 형식은 최신 결과의 것이다. 결과가 둘 이상인 OGG는 앱이 바꾼 것이다. */
export const isSoundRow = (r: AssetRow) =>
  isSound(r.format) || (r.format === "ogg" && r.revision_count > 1);

/** 그림을 꺼낼 수 있는 영상. Rust의 `turntable::readable`과 같아야 한다. */
export const isVideo = (format: string) => ["mp4", "webm"].includes(format);

/** 정보를 읽는 3D 형식. Rust의 `mesh::readable`과 같아야 한다. */
export const isModel = (format: string) =>
  ["glb", "gltf", "fbx", "obj"].includes(format);

/** 개수와 이름. 이름은 20개까지만 적는다. */
function named(names: string[]): string {
  if (!names.length) return "없음";
  const shown = names.slice(0, 20).map((n) => n || "이름 없음");
  const more =
    names.length > shown.length ? ` 외 ${names.length - shown.length}개` : "";
  return `${names.length.toLocaleString()}개: ${shown.join(", ")}${more}`;
}

/**
 * 화면에 그려도 되는 크기인가. OBJ와 FBX는 화면 코드가 통째로 풀어 읽어서 메모리를 많이 쓴다.
 * ponytail: 더 큰 모델이 필요해지면 Rust에서 GLB로 바꿔 보낸다.
 */
export const drawable = (r: Pick<Revision, "format" | "size">) =>
  !["obj", "fbx"].includes(r.format) || r.size <= 100 * 1024 * 1024;
/**
 * 목록에 넣을 작은 그림을 그려도 되는 모델인가. 묻지 않고 읽는 것이라 형식과 상관없이 크기를 막는다.
 */
export const thumbable = (r: Pick<Revision, "format" | "size">) =>
  isModel(r.format) && r.size <= 100 * 1024 * 1024;
/** 모델 안의 한 자리. 화면과 같은 m 단위이고 Y축이 위다. */
export type Place = [number, number, number];
/** 검사에서 찾은 자리. 규칙마다 1,000곳까지만 온다. */
export const placesOf = (f: Finding | undefined) =>
  (f?.evidence.spots ?? NOWHERE) as Place[];
const NOWHERE: Place[] = [];

type Size = [number, number, number];

/** 가로, 높이, 깊이. */
export function sizeText(size: Size, inMeters: boolean): string {
  const side = (v: number) => {
    if (!inMeters) return `${Number(v.toFixed(3))}`;
    return v < 1
      ? `${Number((v * 100).toFixed(1))}cm`
      : `${Number(v.toFixed(2))}m`;
  };
  return `가로 ${side(size[0])}, 높이 ${side(size[1])}, 깊이 ${side(size[2])}`;
}

/** 표준 좌표로 맞추려고 고른 것. `height`면 세운 다음의 키가 `height`m가 되게 한다. */
export type Fitting = {
  unit: "1" | "0.01" | "0.001" | "0.0254" | "height";
  height: string;
  up: UpAxis;
  turn: "0" | "90" | "180" | "270";
};

/** 배율과 맞춘 뒤의 크기. 계산은 Rust의 `mesh::normalize`와 같아야 한다. */
export function fitted([w, h, d]: Size, to: Fitting) {
  const [tall, deep] = to.up === "z" ? [d, h] : [h, d];
  const [x, z] = to.turn === "90" || to.turn === "270" ? [deep, w] : [w, deep];
  const scale =
    to.unit === "height" ? Number(to.height) / tall : Number(to.unit);
  if (!(scale > 0 && Number.isFinite(scale))) return null;
  return { scale, size: [x, tall, z].map((v) => v * scale) as Size };
}

type Measured = Pick<ModelInfo, "size" | "in_meters" | "bones">;

/** 그리는 칸에 처음 보여 줄 높이(m). 단위가 없는 파일은 사람의 키로 본다. */
export const heightOf = (m: Measured) =>
  m.size && m.in_meters ? String(Number(m.size[1].toFixed(2))) : "1.7";

/**
 * 바로 그릴 때 모델을 맞추는 법. `height`가 null이면 높이를 고치지 않은 것이다. 그대로 그릴 수 있는 GLB면
 * `fit`이 null이고, 맞출 수 없으면 전체가 null이다.
 */
export function quickFit(
  m: Measured,
  format: string,
  height: string | null,
): { fit: ModelNormalize | null } | null {
  const same = height === null || Number(height) === Number(heightOf(m));
  if (same && format === "glb") return { fit: null };
  const keep = same && m.in_meters;
  const to =
    m.size &&
    fitted(m.size, {
      unit: keep ? "1" : "height",
      height: height ?? heightOf(m),
      up: "y",
      turn: "0",
    });
  if (!to) return null;
  // 뼈가 있는 캐릭터는 만든 사람이 두 발 사이를 원점으로 잡아 둔 경우가 많다.
  const center = m.bones === 0;
  return { fit: { scale: to.scale, up: "y", turn: 0, center, blender: null } };
}

export const LOOKS: Record<RenderLook, string> = {
  color: "도트 그림",
  clay: "회색 점토",
  depth: "깊이",
  normal: "표면 방향",
};
export const LOOK_USE: Record<RenderLook, string> = {
  color: "게임에 바로 쓰는 그림입니다.",
  clay: "모양과 명암만 보는 참고 그림입니다.",
  depth: "가까울수록 밝게 그린 참고 그림입니다.",
  normal: "면이 보는 쪽을 색으로 적은 참고 그림입니다.",
};

const FACING =
  "색이 그 면이 보는 쪽입니다. 빨강이 셀수록 오른쪽, 초록이 셀수록 위, 파랑이 셀수록 앞을 봅니다.";

/** 모델에서 잰 참고 그림이거나 그림에서 짐작한 것이면 그 뜻. 다른 그림이면 null이다. */
export function measuredText(recipe: Recipe | null): string | null {
  const node = recipe?.nodes[0];
  if (node?.type === "depth_estimate") {
    const what = recipe?.nodes[1] ? FACING : "밝을수록 가깝습니다.";
    return `${what} AI가 그림 한 장을 보고 짐작한 것이고, 실제로 잰 값이 아닙니다.`;
  }
  if (node?.type !== "model_render") return null;
  const { look, depth_m } = node.params;
  if (look === "color") return null;
  const what = {
    clay: "모델을 회색 점토처럼 그렸습니다. 색 없이 모양과 명암만 봅니다.",
    depth: `밝을수록 카메라에 가깝습니다.${depth_m ? ` 가장 밝은 곳과 가장 어두운 곳은 앞뒤로 ${(depth_m[1] - depth_m[0]).toFixed(2)}m 떨어져 있습니다.` : ""}`,
    normal: FACING,
  }[look];
  return `${what} 실제 모델에서 잰 것이고, AI가 짐작한 것이 아닙니다.`;
}

export const clipText = (c: Clip) =>
  `${c.name || "이름 없음"} ${Number((c.duration_ms / 1000).toFixed(1))}초`;

/** 3D 모델의 정보를 이름과 값으로. */
export function modelFacts(m: ModelInfo): [string, string][] {
  const some = (n: number, unit: string) =>
    n ? `${n.toLocaleString()}${unit}` : "없음";
  const size = m.size
    ? `${sizeText(m.size, m.in_meters)}${m.in_meters ? "" : " (파일에 단위가 없음)"}`
    : "알 수 없음";
  const faces =
    m.faces === m.triangles
      ? some(m.faces, "개")
      : `${some(m.faces, "개")} (삼각형 ${some(m.triangles, "개")})`;
  return [
    ["크기", size],
    [
      "모양",
      `메시 ${some(m.meshes, "개")}, 정점 ${some(m.vertices, "개")}, 면 ${faces}`,
    ],
    ["재질", named(m.materials)],
    ["그림", some(m.textures, "장")],
    ["뼈", some(m.bones, "개")],
    ["애니메이션", named(m.clips.map(clipText))],
  ];
}

function lengthText(ms: number): string {
  const tenths = Math.round(ms / 100);
  return tenths < 600
    ? `${tenths / 10}초`
    : `${Math.floor(tenths / 600)}분 ${Math.floor((tenths % 600) / 10)}초`;
}
export const videoText = (v: VideoInfo) =>
  `${lengthText(v.duration_ms)}, ${v.width} × ${v.height}`;
export function audioText(a: AudioInfo): string {
  const channels =
    { 1: "모노", 2: "스테레오" }[a.channels] ?? `${a.channels}채널`;
  return `${lengthText(a.duration_ms)}, ${channels}, ${a.sample_rate.toLocaleString()}Hz`;
}

/** 위쪽 순서 메뉴의 네 단계. */
export type Step = "import" | "make" | "check" | "export";
/** 화면 `at`이 어느 순서인가. `state`는 보고 있는 에셋이나 거른 목록의 상태다. */
export function stepAt(at: string, state: RevisionState | null): Step | null {
  if (at === "import" || at === "export") return at;
  if (at === "generate" || at === "sets") return "make";
  if (at !== "asset" && at !== "library") return null;
  if (state === "draft") return "make";
  return state === "in_review" || (state && at === "asset") ? "check" : null;
}

type Kind = Pick<AssetRow, "format" | "width" | "revision_count">;
export function kindOf(r: Kind): "2D" | "3D" | "영상" | "소리" | "색" | "파일" {
  if (isImage(r)) return "2D";
  if (isModel(r.format)) return "3D";
  if (isPalette(r.format)) return "색";
  if (isVideo(r.format)) return "영상";
  return isSound(r.format) || r.format === "ogg" ? "소리" : "파일";
}
/** 그림이나 OGG로 만들 수 있는 원본인가. */
export const makeable = (r: AssetRow) =>
  isImage(r) || isModel(r.format) || isSoundRow(r);

export const SIDE: Partial<Record<string, string>> = {
  S: "앞",
  SE: "앞 오른쪽",
  E: "오른쪽",
  NE: "뒤 오른쪽",
  N: "뒤",
  NW: "뒤 왼쪽",
  W: "왼쪽",
  SW: "앞 왼쪽",
};
/** 시트 구간의 이름을 읽기 쉽게. 동작이 하나뿐이면 방향만 적는다. */
export function tagNames(tags: string[]): string[] {
  const parts = tags.map((name) => {
    const [, action = "", way = ""] = /^(?:(.*)_)?([A-Z]+)$/.exec(name) ?? [];
    return { name, action, side: SIDE[way] };
  });
  const actions = new Set(parts.map((p) => p.action));
  return parts.map(({ name, action, side }) =>
    side ? (actions.size > 1 ? `${action} ${side}`.trim() : side) : name,
  );
}

export function rowStatus(r: AssetRow): string {
  if (isPalette(r.format)) return "팔레트";
  if (isVideo(r.format)) return "영상";
  const model = isModel(r.format);
  if (model && r.state === "draft") return "3D 모델";
  if (!model && !isImage(r) && !isSoundRow(r)) return "보관만";
  if (r.state !== "approved" || r.rights === "cleared") return STATE[r.state];
  const rights = r.rights === "restricted" ? "사용 제한" : "출처 확인 필요";
  return `${STATE.approved}, ${rights}`;
}

export const SERVICE: Record<Service, string> = {
  retro_diffusion: "Retro Diffusion",
  pixellab: "PixelLab",
};
/** 출처에 적는 주소. Rust의 `service_url`과 같아야 한다. */
export const SERVICE_URL: Record<Service, string> = {
  retro_diffusion: "https://retrodiffusion.ai",
  pixellab: "https://www.pixellab.ai",
};
const TERMS_URL: Record<Service, string> = {
  retro_diffusion: "https://retrodiffusion.ai/terms",
  pixellab: "https://www.pixellab.ai/termsofservice",
};
/** 2026-12-26에 읽은 약관으로 채운다. 약관은 바뀌므로 이름에 채운 날짜를 넣어 구분한다. */
export const serviceTerms = (
  service: Service,
  today = new Date(),
): LicenseTerms => ({
  name: `${SERVICE[service]} 약관 (${today.toLocaleDateString("sv")})`,
  spdx: null,
  source_url: TERMS_URL[service],
  creator: null,
  commercial_use: "yes",
  modification: "yes",
  attribution_text: null,
  share_alike: false,
  terms_captured_at: null,
});
/** 채운 약관에서 사용자가 알아야 할 조건. */
export const TERMS_NOTE: Record<Service, string> = {
  retro_diffusion:
    "만든 그림은 사용자의 것입니다. 결제를 환불하거나 취소하면 그 돈으로 만든 그림의 권리가 사라지고, 그림으로 다른 AI를 학습시킬 수 없습니다.",
  pixellab:
    "만든 그림은 사용자의 것이고 상업용으로 쓸 수 있습니다. 그림으로 다른 AI를 학습시킬 수 없습니다.",
};
/** 서비스마다 고를 수 있는 그림체. 비용은 서비스에 물어서 보여 준다. */
export const STYLES: Record<Service, Record<string, string>> = {
  retro_diffusion: {
    rd_lite__default: "Lite, 기본",
    rd_lite__simple: "Lite, 단순하게",
    rd_lite__topdown: "Lite, 위에서 본 시점",
    rd_lite__isometric: "Lite, 아이소메트릭",
    rd_lite__platformer: "Lite, 옆에서 본 시점",
    rd_core__default: "Core, 기본",
    rd_pro__default: "Pro, 기본",
    rd_pro__topdown: "Pro, 위에서 본 시점",
  },
  pixellab: {
    any: "시점 맡기기",
    side: "옆에서 본 시점",
    "low top-down": "약간 위에서 본 시점",
    "high top-down": "위에서 본 시점",
  },
};
/** 100만분의 1달러를 읽기 좋게 쓴다. 1센트보다 작은 자리도 버리지 않는다. */
export const money = (micros: number) =>
  `$${(micros / 1e6).toFixed(6).replace(/(\.\d\d\d*?)0+$/, "$1")}`;
export const jobTitle = (j: Job) => `${JOB_KIND[j.kind]} ${j.total}개`;
export const isActive = (s: JobState) => s === "queued" || s === "running";
export const jobStatus = (j: Job) =>
  j.state === "failed" && j.failed > 0
    ? `${j.failed}개 실패`
    : JOB_STATE[j.state];
/** 얼마나 했는지. 항목이 하나인 작업은 진행 소식이 그 안에서 끝난 몫을 알려 준다. */
export const jobProgress = (j: Job, event: JobEvent | null | undefined) =>
  isActive(j.state) && event?.job_id === j.id
    ? { done: event.done, total: event.total }
    : { done: j.succeeded + j.failed, total: j.total };
/** 파일 하나를 알릴 것 없이 가져왔을 때, 새로 만든 에셋. 연 화면에서도 보이는 알림은 세지 않는다. */
export function onlyMade(items: JobItem[] | undefined): string | null {
  const [item, ...more] = items ?? [];
  if (item?.state !== "succeeded" || more.length > 0) return null;
  const made = item.output;
  return made?.kind === "import" &&
    made.outcome === "imported" &&
    made.warnings.every(
      (w) => w.code === "ANIMATION_IGNORED" && made.format !== "webp",
    )
    ? made.asset_id
    : null;
}
export function retryLabel(j: Job): string | null {
  if (j.state === "failed") return `실패한 ${j.total - j.succeeded}개 다시`;
  if (j.state === "interrupted" || j.state === "cancelled")
    return j.total > j.succeeded
      ? `남은 ${j.total - j.succeeded}개 계속`
      : "마무리하기";
  return null;
}

export function timeAgo(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / 60_000);
  if (minutes < 1) return "방금";
  if (minutes < 60) return `${minutes}분 전`;
  if (minutes < 1440) return `${Math.floor(minutes / 60)}시간 전`;
  return `${Math.floor(minutes / 1440)}일 전`;
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes}B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)}KB`;
  return `${(bytes / 1024 ** 2).toFixed(1)}MB`;
}

export const SEVERITY = { error: "오류", warn: "주의", info: "참고" };
export const openErrors = (findings: Finding[]) =>
  findings.filter((f) => f.severity === "error");

/** 검사 결과를 한 줄로. 하나도 없으면 부르지 않는다. */
export function findingSummary(findings: Finding[]): string {
  const counts = (["error", "warn", "info"] as const)
    .map((s) => [SEVERITY[s], findings.filter((f) => f.severity === s).length])
    .filter(([, n]) => n)
    .map(([name, n]) => `${name} ${n}개`);
  const usable = openErrors(findings).length === 0;
  return `${usable ? "쓸 수 있음" : "고칠 것이 있음"}. ${counts.join(", ")}`;
}

/** 지금 쓰기로 정할 수 없는 이유. 마지막 확인은 Rust가 다시 한다. */
export function approvalProblem(
  findings: Finding[],
  waived: string[],
  note: string,
): string | null {
  const errors = openErrors(findings);
  if (errors.some((f) => !waived.includes(f.rule_id)))
    return "오류를 고치거나 예외로 허용해야 쓸 수 있습니다";
  if (errors.length > 0 && !note.trim())
    return "예외로 허용하는 사유를 적어 주세요";
  return null;
}

/** 단계의 순서. 색을 맞추기 전에 떨림을 없애고, 맞춘 뒤에 도트를 다듬는다. */
const STEPS = [
  ...["alpha", "snap", "trim", "scale", "room", "pad"],
  ...["stabilize", "palette", "despeckle", "outline", "dots"],
];

type Part = Node extends infer N
  ? N extends { type: string; params: unknown }
    ? Pick<N, "type" | "params">
    : never
  : never;

/** 이름이 `key`인 단계를 넣거나 바꾼다. `step`이 null이면 뺀다. */
export function withStep(
  recipe: Recipe,
  key: string,
  step: Part | null,
): Recipe {
  const nodes: Node[] = recipe.nodes.filter((n) => n.key !== key);
  if (step) {
    const rank = STEPS.indexOf(key);
    const at = nodes.findIndex((n) => STEPS.indexOf(n.key) > rank);
    const node = { ...step, key, version: 1, inputs: {} } as Node;
    nodes.splice(at < 0 ? nodes.length : at, 0, node);
  }
  let from = "$input";
  return {
    ...recipe,
    nodes: nodes.map((n): Node => {
      const inputs = { image: from };
      from = `${n.key}.image`;
      return { ...n, inputs };
    }),
  };
}

const scaled = (recipe: Recipe, change: (p: PixelResize) => PixelResize) => ({
  ...recipe,
  nodes: recipe.nodes.map((n) =>
    n.key === "scale" && n.type === "pixel_resize"
      ? { ...n, params: change(n.params) }
      : n,
  ),
});

/** 격자 맞추기를 넣거나 뺀다. */
export function withSnap(
  recipe: Recipe,
  snap: { cell: number | null } | null,
): Recipe {
  const step = snap && ({ type: "pixel_snap", params: snap } as const);
  // 찾은 도트를 다시 늘리면 칸 크기가 고르지 않게 된다.
  const fit = snap ? "original" : "contain";
  return scaled(withStep(recipe, "snap", step), (p) => ({ ...p, fit }));
}

/** 외곽선을 넣거나 뺀다. 선이 그림 밖으로 나가지 않도록 둘레를 한 도트씩 비운다. */
export function withOutline(
  recipe: Recipe,
  outline: { color: [number, number, number] | null } | null,
): Recipe {
  const had = recipe.nodes.some((n) => n.key === "room");
  const by = Number(had) * 2 - Number(outline !== null) * 2;
  const room = { left: 1, top: 1, right: 1, bottom: 1 };
  const spaced = withStep(
    recipe,
    "room",
    outline && { type: "pad", params: room },
  );
  return scaled(
    withStep(
      spaced,
      "outline",
      outline && { type: "outline", params: outline },
    ),
    (p) => ({
      ...p,
      width: Math.max(1, p.width + by),
      height: Math.max(1, p.height + by),
    }),
  );
}

type Area = { width: number; height: number };
type Whole = Area & { dot: number };

/** 캐릭터처럼 한 칸에 맞추지 않고, 원본 크기를 지키는 것이 보통인 분류. */
export const keepsSize = (category: Category) =>
  ["building", "background", "tile", "ui"].includes(category);

/** 원본과 거의 같으면서 `dot`으로 나누어떨어지는 크기. */
export function wholeSize({ width, height }: Area, dot: number): Whole {
  const snap = (n: number) => Math.max(1, Math.round(n / dot)) * dot;
  return { width: snap(width), height: snap(height), dot };
}

/** 긴 변이 도트 256개쯤 되는 굵기. 옛날 게임 화면과 비슷하다. */
export const suggestDot = ({ width, height }: Area, preset: number) =>
  preset > 1 ? preset : Math.max(2, Math.round(Math.max(width, height) / 256));

/** 둘레를 자르지 않고 그림 전체를 `to` 크기의 도트로 바꾸는 레시피로 고친다. */
export function withWhole(recipe: Recipe, to: Whole): Recipe {
  const outline = recipe.nodes.find((n) => n.type === "outline");
  let next = withOutline(recipe, null);
  for (const key of ["snap", "trim", "pad", "dots"])
    next = withStep(next, key, null);
  const size = { width: to.width / to.dot, height: to.height / to.dot };
  next = scaled(next, (p) => ({
    ...p,
    ...size,
    fit: "stretch",
    align: "center",
  }));
  if (to.dot > 1)
    next = withStep(next, "dots", {
      type: "pixel_resize",
      params: {
        method: "nearest",
        width: to.width,
        height: to.height,
        fit: "stretch",
        align: "center",
      },
    });
  return outline?.type === "outline" ? withOutline(next, outline.params) : next;
}

/** `withWhole`로 만든 레시피면 그 크기. Rust의 `whole_dot`과 같은 규칙이다. */
export function wholeOf(recipe: Recipe): Whole | null {
  if (recipe.nodes.some((n) => ["crop_trim", "model_render"].includes(n.type)))
    return null;
  const small = { width: 0, height: 0 };
  let big: Area | null = null;
  for (const n of recipe.nodes) {
    if (n.type === "pixel_resize" && n.key === "dots") big = n.params;
    else if (n.type === "pixel_resize") Object.assign(small, sizeOf(n.params));
    else if (n.type === "pad") {
      small.width += n.params.left + n.params.right;
      small.height += n.params.top + n.params.bottom;
    }
  }
  if (!small.width) return null;
  const { width, height } = big ?? small;
  return { width, height, dot: Math.round(width / small.width) };
}
const sizeOf = ({ width, height }: Area): Area => ({ width, height });

/** 너비와 높이를 모두 나누는 도트 크기. 16보다 굵은 것은 쓸 일이 없다. */
export const dotSizes = ({ width, height }: Area) =>
  Array.from({ length: 16 }, (_, i) => i + 1).filter(
    (n) => n === 1 || (width * height > 0 && !(width % n) && !(height % n)),
  );

/**
 * 규격의 크기를 바꾸고 기준점과 3D의 크기를 같은 비율로 맞춘다. 숫자를 지우고 다시 쓰는 동안에는 크기가
 * 0이나 한 자리가 되므로, 바로 앞의 값이 아니라 고치기 전의 규격 `from`에서 비율을 구한다.
 */
export function resized(
  spec: StylePreset,
  from: StylePreset,
  side: "width" | "height",
  value: number,
): StylePreset {
  const canvas = { ...spec.canvas, [side]: value };
  const at = side === "width" ? "x" : "y";
  const before = from.canvas[side];
  const moved = before
    ? Math.round((from.anchor[at] / before) * value)
    : spec.anchor[at];
  const scale = side === "height" && before ? value / before : null;
  const pixels_per_meter =
    scale === null
      ? spec.camera.pixels_per_meter
      : Math.max(1, Math.round(from.camera.pixels_per_meter * scale));
  return {
    ...spec,
    canvas,
    anchor: { ...spec.anchor, [at]: moved },
    camera: { ...spec.camera, pixels_per_meter },
    pixel_size: dotSizes(canvas).findLast((n) => n <= from.pixel_size) ?? 1,
  };
}

/** 지운 뒤의 알림. 알림을 닫은 뒤에 되살릴 곳도 알려 준다. */
export const deletedText = (count: number) =>
  `에셋 ${count}개를 지웠습니다. 모든 에셋의 상태에서 '지운 것'을 고르면 언제든 되살릴 수 있습니다.`;

/** 변환을 시작할 리비전. 원본이거나, 프레임으로 나눈 시트거나, SVG를 그리거나 배경을 지운 그림이다. */
export function baseOf(revisions: Revision[], from: Revision): Revision {
  const type = from.recipe?.nodes[0]?.type;
  const starts = ["svg_raster", "background_remove"];
  if (!type || type.startsWith("sheet_") || starts.includes(type)) return from;
  const parent = revisions.find((r) => r.id === from.parent_id);
  return parent ? baseOf(revisions, parent) : from;
}

const PREPARED = [
  "svg_raster",
  "background_remove",
  "reference_align",
  "sheet_split",
  "sheet_unfold",
  "sheet_aseprite",
];
/** 에셋을 열면 먼저 물을 것. 이어서 만들 원본인지, 쓸지 정할 결과인지 가린다. */
/** 에셋 화면이 묻는 것. 무엇을 만들지, 쓸지. */
export type Ask = "make" | "decide";
export function firstAsk(r: Revision, review: boolean): Ask {
  if (r.format === "ogg") return "decide";
  if (r.state !== "draft" && (review || r.state !== "in_review"))
    return "decide";
  const type = r.recipe?.nodes[0]?.type ?? "";
  return r.origin === "original" || isModel(r.format) || PREPARED.includes(type)
    ? "make"
    : "decide";
}

/** 묶기 전에 알릴 점. 번호가 빠졌거나 크기가 다르면 움직임이 어긋난다. */
export function sequenceNotes(
  rows: Pick<AssetRow, "name" | "width" | "height">[],
): string[] {
  const notes: string[] = [];
  const parts = rows.map((r) => /^(.*?)(\d+)$/.exec(r.name));
  const prefix = parts[0]?.[1];
  if (parts.every((p) => p && p[1] === prefix)) {
    const found = new Set(parts.map((p) => Number(p?.[2])));
    const low = Math.min(...found);
    const missing: number[] = [];
    // 번호가 띄엄띄엄 멀면 연속한 프레임이 아니다.
    if (Math.max(...found) - low < rows.length * 2)
      for (let n = low; n <= Math.max(...found); n++)
        if (!found.has(n)) missing.push(n);
    if (missing.length)
      notes.push(`빠진 번호가 있습니다: ${missing.join(", ")}`);
  }
  if (new Set(rows.map((r) => `${r.width}x${r.height}`)).size > 1)
    notes.push(
      "그림의 크기가 서로 다릅니다. 칸은 가장 큰 그림에 맞추고 왼쪽 위부터 놓습니다.",
    );
  return notes;
}

export const squareColumns = (n: number) => Math.ceil(Math.sqrt(n));

/** 정사각형 칸으로 나누어떨어지는 가장 큰 크기. */
export function cellGuess(width: number, height: number) {
  const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);
  const side = gcd(width, height);
  return { width: side, height: side };
}

/** 시트의 칸 수. 나누어떨어지지 않으면 null이다. */
export function gridSize(
  width: number,
  height: number,
  cell: { width: number; height: number; margin: number; spacing: number },
): { columns: number; lines: number } | null {
  const cells = (side: number, one: number) => {
    const n =
      (side - cell.margin * 2 + cell.spacing) / (one + cell.spacing || 1);
    return one > 0 && n >= 1 && Number.isInteger(n) ? n : 0;
  };
  const [columns, lines] = [
    cells(width, cell.width),
    cells(height, cell.height),
  ];
  return columns && lines ? { columns, lines } : null;
}

const DIRECTIONS = "S SSE SE ESE E ENE NE NNE N NNW NW WNW W WSW SW SSW".split(
  " ",
) as Direction[];

/** 카메라의 방위각. 대상의 앞이 0이고 대상의 왼쪽(얼굴이 화면 왼쪽을 향한다)으로 돈다. */
export const azimuthOf = (d: Direction) =>
  ((16 - DIRECTIONS.indexOf(d)) % 16) * 22.5;
export const sideAt = (azimuth: number) =>
  DIRECTIONS[(16 - Math.round(azimuth / 22.5)) % 16] ?? "S";
/** 이름에 적힌 방향. 모르면 null이고 사용자가 고른다. */
export function guessSide(name: string): Direction | null {
  const has = (en: string, ko: string) =>
    new RegExp(`(?<![a-z])(${en})(?![a-z])|${ko}`, "i").test(name);
  const face = has("front", "앞|정면") ? "S" : has("back|rear", "뒤|뒷") && "N";
  const side = has("left", "왼") ? "W" : has("right", "오른") && "E";
  return (((face || "") + (side || "")) as Direction) || null;
}

/** 묶음에서 살펴볼 곳. 여러 그림에 같은 말을 할 때는 방향을 모아 한 번만 한다. */
export function setNotes(findings: Finding[]) {
  const notes: { sides: string[]; message: string }[] = [];
  for (const f of findings) {
    const sides = (f.evidence.azimuths as number[]).map(
      (a) => SIDE[sideAt(a)] ?? "",
    );
    const same = notes.find((n) => n.message === f.message);
    if (same) same.sides.push(...sides);
    else notes.push({ sides, message: f.message });
  }
  return notes;
}

/** 이보다 어긋난 그림은 그 방향으로 치지 않는다. */
const NEAR = 15;
/**
 * 빙 돌려 찍은 영상에서 `front`번째 그림을 앞으로 놓았을 때, 영상이 도는 쪽으로 `want`도에 가장 가까운 쓸 만한
 * 그림. `span`은 영상이 도는 각도다. 가까운 것이 없으면 null이다.
 */
export function frameAt(
  frames: TurnFrame[],
  front: number,
  span: number,
  want: number,
): number | null {
  const start = frames[front]?.azimuth_deg ?? 0;
  let best: number | null = null;
  let least = NEAR;
  frames.forEach((f, i) => {
    if (f.verdict !== "good") return;
    const turned = ((f.azimuth_deg - start) * span) / 360 - want;
    const off = Math.abs(((((turned + 180) % 360) + 360) % 360) - 180);
    if (off < least) [best, least] = [i, off];
  });
  return best;
}
/** 앞모습을 고르기 좋게 고르게 뽑은 그림. */
export function frontChoices(frames: TurnFrame[], count: number): number[] {
  const all = Array.from({ length: count }, (_, i) =>
    frameAt(frames, 0, 360, (i * 360) / count),
  );
  return [...new Set(all.filter((i) => i !== null))].sort((a, b) => a - b);
}
/** 앞모습에서 90도 돈 그림. `ahead`면 영상이 도는 쪽이다. */
export function sideFrame(frames: TurnFrame[], front: number, span: number) {
  for (const ahead of [true, false]) {
    const frame = frameAt(frames, front, span, ahead ? 90 : 270);
    if (frame !== null) return { frame, ahead };
  }
  return null;
}
/** 방향마다 놓을 그림. `toLeft`면 영상이 도는 쪽이 대상의 왼쪽이다. */
export function turnViews(
  frames: TurnFrame[],
  front: number,
  span: number,
  toLeft: boolean,
  count: 4 | 8,
): { side: Direction; frame: number | null }[] {
  return directions(count).map((side) => {
    const at = azimuthOf(side);
    const want = toLeft ? at : (360 - at) % 360;
    return { side, frame: frameAt(frames, front, span, want) };
  });
}
/** `from`에서 앞이나 뒤로 가장 가까운 쓸 만한 그림. 끝에서는 처음으로 돌아간다. */
export function nextFrame(frames: TurnFrame[], from: number, by: 1 | -1) {
  const n = frames.length;
  for (let i = 1; i < n; i++) {
    const at = (from + by * i + n * i) % n;
    if (frames[at]?.verdict === "good") return at;
  }
  return from;
}
/** 영상에서 몇 장을 보고 무엇을 뺐는지. */
export function turnSummary(frames: TurnFrame[]): string {
  const many = (verdict: TurnVerdict) =>
    frames.filter((f) => f.verdict === verdict).length;
  const out = [
    ["흐린 그림", many("blurred")],
    ["모양이나 밝기가 튀는 그림", many("distorted")],
    ["똑같은 그림", many("duplicate")],
  ].filter(([, n]) => n);
  const seen = `그림 ${frames.length}장을 살펴보았습니다.`;
  if (!out.length) return seen;
  return `${seen} ${out.map(([what, n]) => `${what} ${n}장`).join(", ")}은 뺐습니다.`;
}

/** 묶음에 놓을 그림. `side`가 비면 아직 고르지 않은 것이고 `-`면 넣지 않는다. */
export type Placed = Omit<ReferenceView, "azimuth_deg" | "aligned"> & {
  side: Direction | "" | "-";
};
/** 묶음의 그림에 고른 에셋을 더한다. 이미 있는 에셋은 그 자리에서 새 그림으로 바꾼다. */
export function placeAll(views: ReferenceView[], rows: AssetRow[]): Placed[] {
  const placed: Placed[] = views.map((v) => ({
    ...v,
    side: sideAt(v.azimuth_deg),
  }));
  for (const r of rows) {
    const at = placed.findIndex((p) => p.asset_id === r.id);
    placed.splice(at < 0 ? placed.length : at, 1, {
      ...r,
      asset_id: r.id,
      // 도트로 줄이기 전의 그림이라야 모양을 알아볼 수 있다.
      revision_id: r.base_id,
      width: r.width ?? 0,
      height: r.height ?? 0,
      side: placed[at]?.side ?? guessSide(r.name) ?? "",
    });
  }
  return placed;
}
/** 묶음을 저장할 수 없는 이유. */
export function placeNote(placed: Placed[]): string | null {
  if (placed.some((p) => p.side === "")) return "그림마다 방향을 고르세요.";
  const sides = placed.map((p) => p.side).filter((s) => s !== "-");
  const twice = sides.find((s, i) => sides.indexOf(s) !== i);
  if (twice)
    return `'${SIDE[twice]}'을 고른 그림이 둘입니다. 한 방향에는 하나만 넣을 수 있습니다.`;
  return sides.length ? null : "넣을 그림이 없습니다.";
}

/** 앞을 보는 S에서 시작해 `count`개로 고르게 나눈 방향. */
export const directions = (count: 4 | 8 | 16): Direction[] =>
  DIRECTIONS.filter((_, i) => i % (16 / count) === 0);

/** 정사각형 캐릭터 규격. 키 1.7m인 캐릭터가 다 들어가고 발밑이 아래에서 1/10쯤에 놓인다. 비스듬히 위에서 보면
 * 키는 짧아지고 앞으로 내민 발은 더 아래로 내려오므로 발밑을 조금 올린다. */
const character = (
  side: number,
  elevation_deg: number,
  faces: Direction[],
): StylePreset => ({
  schema_version: 1,
  canvas: { width: side, height: side },
  pixel_size: 1,
  palette_revision_id: null,
  alpha: { threshold: 128, mode: "binary" },
  scale: { method: "nearest" },
  camera: {
    projection: "orthographic",
    elevation_deg,
    pixels_per_meter: side / 2,
  },
  directions: faces,
  anchor: {
    kind: "ground_center",
    x: side / 2,
    y: Math.round((side * (elevation_deg > 0 ? 108 : 116)) / 128),
  },
  animation: { fps: 12, name_pattern: "{asset}_{action}_{dir}_{frame:02}" },
  max_triangles: null,
});

/** 처음 쓰는 사람이 그대로 고를 수 있는 규격. 첫 번째가 기본값이다. */
export const READY: [ReadyPreset, ...ReadyPreset[]] = [
  {
    name: "캐릭터 128",
    about:
      "가장 무난합니다. 가로세로 128픽셀이고, 3D는 비스듬히 위에서 8방향으로 그립니다.",
    spec: character(128, 35.264, directions(8)),
  },
  {
    name: "작은 캐릭터 64",
    about:
      "옛날 게임처럼 도트가 굵습니다. 가로세로 64픽셀이고, 3D는 비스듬히 위에서 8방향으로 그립니다.",
    spec: character(64, 35.264, directions(8)),
  },
  {
    name: "옆모습 캐릭터 128",
    about:
      "옆으로 걷고 뛰는 게임에 맞습니다. 가로세로 128픽셀이고, 3D는 옆에서 오른쪽과 왼쪽만 그립니다.",
    spec: character(128, 0, ["E", "W"]),
  },
];
type ReadyPreset = { name: string; about: string; spec: StylePreset };

/** 아직 저장하지 않은 준비된 규격. 저장한 것은 저장한 규격으로 보인다. */
export const readyPresets = (saved: string[]) =>
  READY.filter((r) => !saved.includes(r.name));

/** `동작 방향 프레임수`를 한 줄에 하나씩 읽는다. 잘못되면 이유를 돌려준다. */
export function parseRows(text: string): SheetRow[] | string {
  const rows: SheetRow[] = [];
  for (const line of text.split("\n").filter((l) => l.trim())) {
    const words = line.trim().split(/\s+/);
    const last = words.at(-1) ?? "";
    const frames =
      words.length > 1 && /^\d+$/.test(last) ? Number(words.pop()) : null;
    const direction =
      words.length > 1
        ? DIRECTIONS.find((d) => d === words[1]?.toUpperCase())
        : undefined;
    const [action] = words;
    if (!action || words.length > (direction ? 2 : 1))
      return `"${line.trim()}"을 읽을 수 없습니다. 방향은 ${DIRECTIONS.join(", ")} 중 하나입니다.`;
    rows.push({ action, direction: direction ?? null, frames });
  }
  return rows;
}

export const ZOOMS = [1, 2, 4, 8, 16];
/** 칸에 다 들어가는 가장 큰 배율. 1배로도 넘치면 1배다. */
export const fitZoom = (paneW: number, paneH: number, w: number, h: number) =>
  ZOOMS.findLast((z) => w * z <= paneW && h * z <= paneH) ?? 1;

type Pair = [width: number, height: number];
/**
 * 그림을 칸에 가득 키우는 배율. 화면의 화소로 정수배라야 도트가 고르게 보인다.
 * 칸보다 큰 그림은 줄여서 다 보여 준다.
 */
export function enlarge([w, h]: Pair, [paneW, paneH]: Pair, ratio: number) {
  const most = Math.min(paneW / w, paneH / h) * ratio;
  return (most >= 1 ? Math.floor(most) : most) / ratio;
}

/** 방향키를 누른 뒤의 위치. 다른 키면 null이다. */
export function moveFocus(
  at: number,
  key: string,
  columns: number,
  total: number,
): number | null {
  const last = total - 1;
  switch (key) {
    case "ArrowRight":
      return Math.min(at + 1, last);
    case "ArrowLeft":
      return Math.max(at - 1, 0);
    case "ArrowDown":
      return Math.min(at + columns, last);
    case "ArrowUp":
      return at < columns ? at : at - columns;
    case "Home":
      return 0;
    case "End":
      return last;
    default:
      return null;
  }
}

/** 이 이름 때문에 난 오류인지. Rust가 `이름` 또는 `이름: 이유`로 알려 준다. */
export const errorAt = (e: AppError, path: string | null) =>
  e.code === "EXPORT_PATH_INVALID" &&
  path !== null &&
  (e.detail === path || (e.detail?.startsWith(`${path}: `) ?? false));

/** 무엇을 읽지 못했는지는 자세한 내용에만 있다. 다른 오류의 자세한 내용은 개발용이라 뺀다. */
export const notice = (e: AppError) =>
  e.detail &&
  [
    "PARTLY_SUPPORTED",
    "FORMAT_UNSUPPORTED",
    "SIDECAR_MISSING",
    "ARCHIVE_UNSAFE",
  ].includes(e.code)
    ? `${e.message}: ${e.detail}`
    : e.message;

/** 쉼표로 나눠 적은 태그. 한글은 완성된 글자로 맞춘다. */
export const parseTags = (text: string): string[] => [
  ...new Set(
    text
      .normalize("NFC")
      .split(",")
      .map((t) => t.trim())
      .filter(Boolean),
  ),
];

/** 줄이 너무 많으면 볼 필요가 있는 것부터 `limit`개만 고른다. 고른 줄의 순서는 그대로다. */
export function mostUseful(
  count: number,
  limit: number,
  needsLook: (index: number) => boolean,
): number[] {
  const all = Array.from({ length: count }, (_, i) => i);
  if (count <= limit) return all;
  const first = all.filter(needsLook).slice(0, limit);
  const rest = all.filter((i) => !needsLook(i)).slice(0, limit - first.length);
  return [...first, ...rest].sort((a, b) => a - b);
}
