import { describe, expect, test } from "vitest";
import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { Finding } from "./bindings/Finding";
import type { ImportReport } from "./bindings/ImportReport";
import type { Job } from "./bindings/Job";
import type { JobItem } from "./bindings/JobItem";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { Recipe } from "./bindings/Recipe";
import type { Revision } from "./bindings/Revision";
import type { TurnFrame } from "./bindings/TurnFrame";
import { modelUrl } from "./ipc";
import {
  approvalProblem,
  audioText,
  azimuthOf,
  baseOf,
  cellGuess,
  directions,
  dotSizes,
  drawable,
  enlarge,
  errorAt,
  findingSummary,
  firstAsk,
  fitted,
  fitZoom,
  frontChoices,
  gridSize,
  guessSide,
  heightOf,
  hints,
  isSoundRow,
  jobProgress,
  jobStatus,
  jobTitle,
  kindOf,
  makeable,
  measuredText,
  modelFacts,
  money,
  mostUseful,
  moveFocus,
  nextFrame,
  onlyMade,
  type Placed,
  parseRows,
  parseTags,
  placeAll,
  placeNote,
  quickFit,
  READY,
  readyPresets,
  resized,
  retryLabel,
  rowStatus,
  sequenceNotes,
  serviceTerms,
  setNotes,
  sideAt,
  sideFrame,
  stepAt,
  suggestDot,
  tagNames,
  timeAgo,
  turnSummary,
  turnViews,
  videoText,
  wholeOf,
  wholeSize,
  withOutline,
  withSnap,
  withStep,
  withWhole,
} from "./logic";

const row: AssetRow = {
  id: "a",
  name: "투수",
  category: "character",
  rights: "cleared",
  created_at: 0,
  revision_count: 1,
  base_id: "o",
  revision_id: "r",
  state: "draft",
  format: "png",
  size: 100,
  width: 10,
  height: 10,
  tags: [],
};
const job: Job = {
  id: "j",
  kind: "import",
  state: "running",
  project_id: null,
  total: 50,
  succeeded: 48,
  failed: 2,
  created_at: 0,
  finished_at: null,
};
const finding: Finding = {
  rule_id: "palette.outside",
  rule_version: 1,
  severity: "error",
  message: "팔레트에 없는 색이 있습니다",
  evidence: { count: 14, first: [52, 31] },
};

describe("에셋 상태 문구", () => {
  test("최신 결과의 상태를 쓴다", () => {
    expect(rowStatus(row)).toBe("원본");
    expect(rowStatus({ ...row, state: "in_review" })).toBe("확인 전");
    expect(rowStatus({ ...row, state: "approved" })).toBe("쓰기로 함");
    expect(rowStatus({ ...row, state: "rejected" })).toBe("쓰지 않기로 함");
  });
  test("쓰기로 했어도 권리 문제를 함께 알린다", () => {
    const approved = { ...row, state: "approved" } as const;
    expect(rowStatus({ ...approved, rights: "unknown" })).toBe(
      "쓰기로 함, 출처 확인 필요",
    );
    expect(rowStatus({ ...approved, rights: "restricted" })).toBe(
      "쓰기로 함, 사용 제한",
    );
  });
  test("변환할 수 없는 파일은 원본이라고 하지 않는다", () => {
    const file = { ...row, width: null, height: null };
    expect(rowStatus({ ...file, format: "psd" })).toBe("보관만");
    expect(rowStatus({ ...file, format: "gpl", category: "palette" })).toBe(
      "팔레트",
    );
    expect(rowStatus({ ...file, format: "hex" })).toBe("팔레트");
  });
  test("3D 파일은 모델이라고 한다", () => {
    const file = { ...row, width: null, height: null };
    for (const format of ["glb", "gltf", "fbx", "obj"])
      expect(rowStatus({ ...file, format })).toBe("3D 모델");
    expect(rowStatus({ ...file, format: "blend" })).toBe("보관만");
    const glb = { ...file, format: "glb", rights: "unknown" } as const;
    expect(rowStatus({ ...glb, state: "rejected" })).toBe("쓰지 않기로 함");
    expect(rowStatus({ ...glb, state: "approved" })).toBe(
      "쓰기로 함, 출처 확인 필요",
    );
  });
  test("OGG로 바꾼 소리는 그림처럼 상태를 보여 준다", () => {
    const file = { ...row, width: null, height: null };
    const ogg = { ...file, format: "ogg", state: "in_review" } as const;
    expect(rowStatus({ ...file, format: "mp3" })).toBe("원본");
    expect(rowStatus({ ...ogg, revision_count: 2 })).toBe("확인 전");
    expect(rowStatus({ ...file, format: "ogg" })).toBe("보관만");
    const sounds = [
      { ...file, format: "m4a" },
      { ...ogg, revision_count: 2 },
      { ...file, format: "ogg" },
      row,
    ].map(isSoundRow);
    expect(sounds).toEqual([true, true, false, false]);
  });
  test("소리의 정보를 읽기 좋게 쓴다", () => {
    const text = (duration_ms: number, channels: number) =>
      audioText({ duration_ms, channels, sample_rate: 44100 });
    expect(text(1204, 2)).toBe("1.2초, 스테레오, 44,100Hz");
    expect(text(125_000, 1)).toBe("2분 5초, 모노, 44,100Hz");
    expect(text(59_960, 6)).toBe("1분 0초, 6채널, 44,100Hz");
  });
});

describe("순서 안내", () => {
  test("화면과 에셋의 상태로 지금 순서를 안다", () => {
    expect(stepAt("import", null)).toBe("import");
    expect(stepAt("generate", null)).toBe("make");
    expect(stepAt("sets", null)).toBe("make");
    expect(stepAt("export", null)).toBe("export");
    expect(stepAt("asset", "draft")).toBe("make");
    expect(stepAt("asset", "in_review")).toBe("check");
    expect(stepAt("asset", "approved")).toBe("check");
    expect(stepAt("library", "draft")).toBe("make");
    expect(stepAt("library", "in_review")).toBe("check");
  });
  test("순서와 상관없는 화면에서는 아무것도 짚지 않는다", () => {
    for (const at of ["home", "jobs", "settings", "library", "asset"])
      expect(stepAt(at, null)).toBeNull();
    expect(stepAt("library", "rejected")).toBeNull();
  });
  test("방향을 이름에서 짐작한다", () => {
    const guess: [string, string | null][] = [
      ["girl_front", "S"],
      ["소녀 뒷모습", "N"],
      ["Left", "W"],
      ["앞 오른쪽", "SE"],
      ["back-left 2", "NW"],
      ["background", null],
      ["옆모습", null],
    ];
    for (const [name, side] of guess) expect(guessSide(name)).toBe(side);
  });
  test("방위각은 대상의 앞에서 대상의 왼쪽으로 돈다", () => {
    expect(["S", "W", "N", "E", "SW"].map((d) => azimuthOf(d as "S"))).toEqual([
      0, 90, 180, 270, 45,
    ]);
    expect([0, 90, 315].map(sideAt)).toEqual(["S", "W", "SE"]);
  });
  test("묶음에 그림을 더하고 같은 에셋은 새 그림으로 바꾼다", () => {
    const view = { ...row, asset_id: "a", azimuth_deg: 90, revision_id: "old" };
    const more = { ...row, id: "b", name: "투수 앞", base_id: "b1" };
    const placed = placeAll(
      [{ ...view, width: 1, height: 1, aligned: true }],
      [{ ...row, base_id: "new" }, more],
    );
    expect(placed.map((p) => [p.asset_id, p.revision_id, p.side])).toEqual([
      ["a", "new", "W"],
      ["b", "b1", "S"],
    ]);
    expect(placeNote(placed)).toBeNull();
    const [first, second] = placed as [Placed, Placed];
    expect(placeNote([first, { ...second, side: "" }])).toContain("고르세요");
    expect(placeNote([first, { ...second, side: "W" }])).toContain("왼쪽");
    const none = [first, second].map((p) => ({ ...p, side: "-" as const }));
    expect(placeNote(none)).not.toBeNull();
  });
  test("무엇인가로 만들 수 있는 원본만 권한다", () => {
    const file = { ...row, width: null, height: null };
    expect(makeable(row)).toBe(true);
    for (const format of ["glb", "fbx", "mp3"])
      expect(makeable({ ...file, format })).toBe(true);
    for (const format of ["gpl", "tmx", "ogg"])
      expect(makeable({ ...file, format })).toBe(false);
  });
  test("종류를 짧게 적는다", () => {
    const file = { ...row, width: null, height: null };
    const kinds = [
      row,
      ...["glb", "ogg", "hex", "tmx"].map((format) => ({ ...file, format })),
    ];
    expect(kinds.map(kindOf)).toEqual(["2D", "3D", "소리", "색", "파일"]);
    expect(kindOf({ ...file, format: "mp4" })).toBe("영상");
    expect(rowStatus({ ...file, format: "webm" })).toBe("영상");
  });
  test("만들 차례인지 쓸지 정할 차례인지 안다", () => {
    const made = (type: string | null, more: object = {}) =>
      ({
        origin: type ? "derived" : "original",
        state: type ? "in_review" : "draft",
        format: "png",
        recipe: type ? { nodes: [{ type }] } : null,
        ...more,
      }) as unknown as Revision;
    // 원본, 모델, 바꿀 준비만 한 그림은 이어서 만든다.
    expect(firstAsk(made(null), false)).toBe("make");
    expect(firstAsk(made("background_remove"), false)).toBe("make");
    expect(firstAsk(made("reference_align"), false)).toBe("make");
    expect(firstAsk(made("sheet_unfold"), false)).toBe("make");
    expect(firstAsk(made("model_normalize", { format: "glb" }), false)).toBe(
      "make",
    );
    // 다 만든 것은 쓸지 묻는다.
    for (const type of ["alpha_clean", "model_render", "sheet_pack"])
      expect(firstAsk(made(type), false)).toBe("decide");
    expect(firstAsk(made("ogg_encode", { format: "ogg" }), false)).toBe(
      "decide",
    );
    // 확인하러 열었거나 이미 정한 것, 바꿀 것이 없는 OGG도 그렇다.
    expect(firstAsk(made("background_remove"), true)).toBe("decide");
    expect(firstAsk(made(null, { state: "approved" }), false)).toBe("decide");
    expect(firstAsk(made(null, { format: "ogg" }), false)).toBe("decide");
  });
  test("묶음의 같은 말은 방향을 모아 한 번만 한다", () => {
    const finding = (message: string, ...azimuths: number[]) => ({
      rule_id: "",
      rule_version: 1,
      severity: "warn" as const,
      message,
      evidence: { azimuths },
    });
    expect(
      setNotes([
        finding("작습니다", 0),
        finding("작습니다", 90),
        finding("서로 다릅니다", 90, 270),
      ]),
    ).toEqual([
      { sides: ["앞", "왼쪽"], message: "작습니다" },
      { sides: ["왼쪽", "오른쪽"], message: "서로 다릅니다" },
    ]);
  });
  test("방향은 화면에서 보는 쪽으로 읽는다", () => {
    expect(tagNames(["walk_S", "walk_SE", "walk_N"])).toEqual([
      "앞",
      "앞 오른쪽",
      "뒤",
    ]);
    expect(tagNames(["walk_W", "idle_W"])).toEqual(["walk 왼쪽", "idle 왼쪽"]);
    expect(tagNames(["E", "blink", "NEWS"])).toEqual([
      "오른쪽",
      "blink",
      "NEWS",
    ]);
  });
});

describe("작업", () => {
  test("제목과 상태", () => {
    expect(jobTitle(job)).toBe("가져오기 50개");
    expect(jobStatus(job)).toBe("실행 중");
    expect(jobStatus({ ...job, state: "failed" })).toBe("2개 실패");
    expect(jobStatus({ ...job, state: "failed", failed: 0 })).toBe("실패");
    expect(jobStatus({ ...job, state: "interrupted" })).toBe(
      "앱이 꺼져 중단됨",
    );
  });
  test("다시 할 일이 있을 때만 버튼 이름이 있다", () => {
    expect(retryLabel(job)).toBeNull();
    expect(retryLabel({ ...job, state: "succeeded" })).toBeNull();
    expect(retryLabel({ ...job, state: "failed" })).toBe("실패한 2개 다시");
    // 마지막 항목을 끝낸 직후 앱이 꺼진 작업
    expect(
      retryLabel({ ...job, state: "interrupted", total: 1, succeeded: 1 }),
    ).toBe("마무리하기");
    expect(
      retryLabel({
        ...job,
        state: "interrupted",
        total: 300,
        succeeded: 128,
        failed: 0,
      }),
    ).toBe("남은 172개 계속");
  });
  test("지난 시간", () => {
    const now = 1_000_000_000_000;
    expect(timeAgo(now - 5_000, now)).toBe("방금");
    expect(timeAgo(now - 10 * 60_000, now)).toBe("10분 전");
    expect(timeAgo(now - 3 * 3_600_000, now)).toBe("3시간 전");
    expect(timeAgo(now - 2 * 86_400_000, now)).toBe("2일 전");
  });
});

describe("쓰기로 정하는 조건", () => {
  test("오류가 없으면 바로 쓸 수 있다", () => {
    expect(approvalProblem([], [], "")).toBeNull();
    expect(
      approvalProblem([{ ...finding, severity: "warn" }], [], ""),
    ).toBeNull();
  });
  test("오류는 예외로 고르고 사유를 적어야 한다", () => {
    expect(approvalProblem([finding], [], "사유")).toContain("예외");
    expect(approvalProblem([finding], ["palette.outside"], "  ")).toContain(
      "사유",
    );
    expect(
      approvalProblem([finding], ["palette.outside"], "의도한 색"),
    ).toBeNull();
  });
});

test("배율은 칸에 들어가는 가장 큰 정수배다", () => {
  expect(fitZoom(600, 500, 128, 128)).toBe(2);
  expect(fitZoom(600, 520, 128, 128)).toBe(4);
  expect(fitZoom(600, 500, 1024, 1536)).toBe(1);
  expect(fitZoom(9000, 9000, 16, 16)).toBe(16);
  expect(fitZoom(0, 0, 16, 16)).toBe(1);
});

test("방향키는 목록 밖으로 나가지 않는다", () => {
  expect(moveFocus(0, "ArrowRight", 6, 20)).toBe(1);
  expect(moveFocus(0, "ArrowLeft", 6, 20)).toBe(0);
  expect(moveFocus(3, "ArrowDown", 6, 20)).toBe(9);
  expect(moveFocus(17, "ArrowDown", 6, 20)).toBe(19);
  expect(moveFocus(3, "ArrowUp", 6, 20)).toBe(3);
  expect(moveFocus(5, "Home", 6, 20)).toBe(0);
  expect(moveFocus(5, "End", 6, 20)).toBe(19);
  expect(moveFocus(5, "a", 6, 20)).toBeNull();
});

test("내보내기 이름 오류는 그 이름을 쓴 줄에서 보여 준다", () => {
  const error = (detail: string) => ({
    code: "EXPORT_PATH_INVALID" as const,
    message: "",
    detail,
    retriable: false,
    actions: [],
  });
  expect(errorAt(error("a/../b.png"), "a/../b.png")).toBe(true);
  expect(errorAt(error("a.txt: 확장자는 .png여야 합니다"), "a.txt")).toBe(true);
  expect(errorAt(error("a.png"), "b.png")).toBe(false);
  expect(errorAt(error("a.png"), null)).toBe(false);
  expect(errorAt({ ...error("a.png"), code: "NOT_FOUND" }, "a.png")).toBe(
    false,
  );
});

test("오류에 맞는 다음 행동을 문장으로 알려 준다", () => {
  expect(
    hints({
      code: "FILE_TRUNCATED",
      message: "",
      detail: null,
      retriable: false,
      actions: ["pick_file", "keep_original_only"],
    }),
  ).toBe(
    "다른 파일을 골라 주세요. 보관만 하려면 읽지 못한 파일도 보관하기를 켜세요.",
  );
});

const recipe: Recipe = {
  schema_version: 1,
  preset_revision_id: "p",
  tools: [],
  nodes: [
    {
      key: "alpha",
      type: "alpha_clean",
      params: { threshold: 128, mode: "binary" },
      version: 1,
      inputs: { image: "$input" },
    },
    {
      key: "scale",
      type: "pixel_resize",
      params: {
        method: "nearest",
        width: 64,
        height: 64,
        fit: "contain",
        align: "bottom",
      },
      version: 1,
      inputs: { image: "alpha.image" },
    },
  ],
};

test("격자 맞추기를 켜고 끄면 처리 순서가 이어진다", () => {
  const on = withSnap(recipe, { cell: null });
  expect(on.nodes.map((n) => [n.key, n.inputs.image])).toEqual([
    ["alpha", "$input"],
    ["snap", "alpha.image"],
    ["scale", "snap.image"],
  ]);
  expect(on.nodes[2]?.params).toMatchObject({ fit: "original" });
  expect(withSnap(on, { cell: 8 }).nodes).toHaveLength(3);
  expect(withSnap(on, null)).toEqual(recipe);
});

describe("스프라이트 시트", () => {
  test("칸 수는 나누어떨어질 때만 나온다", () => {
    const cell = { width: 32, height: 32, margin: 0, spacing: 0 };
    expect(gridSize(128, 64, cell)).toEqual({ columns: 4, lines: 2 });
    expect(gridSize(130, 64, cell)).toBeNull();
    expect(gridSize(0, 0, { ...cell, width: 0 })).toBeNull();
    expect(gridSize(133, 66, { ...cell, margin: 1, spacing: 1 })).toBeNull();
    expect(gridSize(133, 67, { ...cell, margin: 1, spacing: 1 })).toEqual({
      columns: 4,
      lines: 2,
    });
    expect(gridSize(128, 64, { ...cell, margin: 99 })).toBeNull();
    expect(cellGuess(128, 96)).toEqual({ width: 32, height: 32 });
  });
  test("번호가 빠지거나 크기가 다르면 알린다", () => {
    const rows = (...names: string[]) =>
      names.map((name) => ({ name, width: 8, height: 8 }));
    expect(sequenceNotes(rows("walk_01", "walk_02", "walk_03"))).toEqual([]);
    expect(sequenceNotes(rows("walk_01", "walk_02", "walk_04"))[0]).toContain(
      ": 3",
    );
    expect(sequenceNotes(rows("검1", "방패3"))).toEqual([]);
    expect(sequenceNotes(rows("검1", "검900"))).toEqual([]);
    const [a, b] = rows("검", "방패");
    expect(
      sequenceNotes([a, { ...b, width: 9 }] as (typeof a)[] as never),
    ).toHaveLength(1);
  });
  test("줄 이름에서 방향과 프레임 수를 뺄 수 있다", () => {
    expect(parseRows("walk ne 8\n\nidle 4\n공격\n")).toEqual([
      { action: "walk", direction: "NE", frames: 8 },
      { action: "idle", direction: null, frames: 4 },
      { action: "공격", direction: null, frames: null },
    ]);
    expect(parseRows("")).toEqual([]);
    expect(parseRows("walk 북쪽 8")).toContain("walk 북쪽 8");
    expect(parseRows("walk N 8 9")).toContain("읽을 수 없습니다");
  });
  test("방향은 앞에서 시작해 고르게 나눈다", () => {
    expect(directions(4)).toEqual(["S", "E", "N", "W"]);
    expect(directions(8)[1]).toBe("SE");
    expect(directions(16).slice(0, 3)).toEqual(["S", "SSE", "SE"]);
    expect(parseRows("walk sse 8")).toEqual([
      { action: "walk", direction: "SSE", frames: 8 },
    ]);
  });
  test("변환은 원본이나 나눈 시트에서 시작한다", () => {
    const make = (id: string, parent: string | null, type?: string) =>
      ({
        id,
        parent_id: parent,
        recipe: type ? { nodes: [{ type }] } : null,
      }) as unknown as Revision;
    const all = [
      make("d", "c", "alpha_clean"),
      make("c", "a", "sheet_split"),
      make("b", "a", "alpha_clean"),
      make("a", null),
      make("e", "a", "svg_raster"),
      make("f", "e", "alpha_clean"),
    ];
    const base = (id: string) =>
      baseOf(all, all.find((r) => r.id === id) as Revision).id;
    expect(["a", "b", "c", "d", "e", "f"].map(base)).toEqual([
      ...["a", "a", "c", "c", "e", "e"],
    ]);
  });
});

test("다듬는 단계는 정해진 순서로 들어가고 빼면 원래대로다", () => {
  const node = (key: string, type: string, params: object) => ({
    ...{ key, type, params, version: 1 },
    inputs: { image: "" },
  });
  const size = { method: "nearest", width: 128, height: 116, align: "bottom" };
  const plain = withSnap(
    {
      schema_version: 1,
      preset_revision_id: null,
      tools: [],
      nodes: [
        node("alpha", "alpha_clean", { threshold: 128, mode: "binary" }),
        node("scale", "pixel_resize", { ...size, fit: "contain" }),
        node("pad", "pad", { left: 0, top: 0, right: 0, bottom: 12 }),
        node("palette", "palette_map", { dither: 0 }),
        node("dots", "pixel_resize", size),
      ],
    } as unknown as Recipe,
    null,
  );
  let on = withStep(plain, "despeckle", { type: "despeckle", params: {} });
  on = withOutline(on, { color: null });
  on = withStep(on, "stabilize", {
    type: "stabilize",
    params: { tolerance: 4 },
  });
  expect(on.nodes.map((n) => n.key).join(" ")).toBe(
    "alpha scale room pad stabilize palette despeckle outline dots",
  );
  expect(on.nodes.at(-1)?.inputs.image).toBe("outline.image");
  expect(on.nodes[1]?.params).toMatchObject({ width: 126, height: 114 });
  // 색만 바꾸면 크기를 또 줄이지 않는다.
  on = withOutline(on, { color: [1, 2, 3] });
  expect(on.nodes[1]?.params).toMatchObject({ width: 126, height: 114 });
  on = withStep(withOutline(on, null), "stabilize", null);
  expect(withStep(on, "despeckle", null)).toEqual(plain);
});

test("태그는 쉼표로 나누고 겹친 것은 하나로 본다", () => {
  expect(parseTags(" 마을, 밤 ,,마을")).toEqual(["마을", "밤"]);
  expect(parseTags("한복".normalize("NFD"))).toEqual(["한복"]);
});

test("줄이 많으면 볼 필요가 있는 것을 먼저 남긴다", () => {
  expect(mostUseful(3, 5, () => false)).toEqual([0, 1, 2]);
  expect(mostUseful(10, 3, (i) => i >= 8)).toEqual([0, 8, 9]);
  expect(mostUseful(10, 3, (i) => i >= 2)).toEqual([2, 3, 4]);
});

test("돈은 센트 아래 자리까지 보여 준다", () => {
  expect([50_000, 7_930, 1_000_000, 0, 12_345_678].map(money)).toEqual([
    "$0.05",
    "$0.00793",
    "$1.00",
    "$0.00",
    "$12.345678",
  ]);
});

test("서비스 약관을 채워도 증빙은 직접 넣어야 한다", () => {
  const terms = serviceTerms("pixellab", new Date(2026, 11, 6));
  expect(terms.name).toBe("PixelLab 약관 (2026-12-06)");
  expect(terms.source_url).toBe("https://www.pixellab.ai/termsofservice");
  expect([terms.commercial_use, terms.modification]).toEqual(["yes", "yes"]);
  expect(terms.terms_captured_at).toBeNull();
});

describe("3D 모델의 정보", () => {
  const robot: ModelInfo = {
    meshes: 2,
    vertices: 1600,
    faces: 12,
    triangles: 24,
    materials: ["몸", ""],
    textures: 1,
    bones: 2,
    clips: [{ name: "walk", duration_ms: 1200 }],
    size: [0.255, 1.7, 1],
    in_meters: true,
  };
  const facts = (more: Partial<ModelInfo>) =>
    Object.fromEntries(modelFacts({ ...robot, ...more }));
  test("있는 것을 모두 보여 준다", () => {
    expect(facts({})).toEqual({
      크기: "가로 25.5cm, 높이 1.7m, 깊이 1m",
      모양: "메시 2개, 정점 1,600개, 면 12개 (삼각형 24개)",
      재질: "2개: 몸, 이름 없음",
      그림: "1장",
      뼈: "2개",
      애니메이션: "1개: walk 1.2초",
    });
  });
  test("없는 것과 모르는 것을 구분한다", () => {
    const none = { materials: [], textures: 0, bones: 0, clips: [] };
    expect(facts({ ...none, faces: 24, size: null })).toEqual({
      크기: "알 수 없음",
      모양: "메시 2개, 정점 1,600개, 면 24개",
      재질: "없음",
      그림: "없음",
      뼈: "없음",
      애니메이션: "없음",
    });
    expect(facts({ in_meters: false }).크기).toBe(
      "가로 0.255, 높이 1.7, 깊이 1 (파일에 단위가 없음)",
    );
  });
  test("이름이 많으면 앞의 것만 보여 준다", () => {
    const materials = Array.from({ length: 30 }, (_, i) => `m${i}`);
    expect(facts({ materials }).재질).toMatch(/^30개: m0, .*m19 외 10개$/);
  });
});

test("큰 OBJ와 FBX는 그리지 않는다", () => {
  const drawn = (format: string, mb: number) =>
    drawable({ format, size: mb * 1024 * 1024 });
  expect(drawn("obj", 100)).toBe(true);
  expect(drawn("obj", 101)).toBe(false);
  expect(drawn("fbx", 101)).toBe(false);
  expect(drawn("glb", 500)).toBe(true);
});

test("모델과 함께 쓰는 파일의 이름을 주소로 바꾼다", () => {
  const base = "http://model.localhost/r/";
  expect(modelUrl("r")).toBe(base);
  expect(modelUrl("r", "../tex\\나 무%.png")).toBe(
    `${base}..%2Ftex%5C%EB%82%98%20%EB%AC%B4%25.png`,
  );
  // glTF에는 이미 바뀐 이름이 적혀 있다.
  expect(modelUrl("r", "../tex/나%20무.png", true)).toBe(
    `${base}..%2Ftex%2F%EB%82%98%20%EB%AC%B4.png`,
  );
});

describe("표준 좌표로 맞추기", () => {
  const as = { unit: "1", height: "", up: "y", turn: "0" } as const;
  const size: [number, number, number] = [1, 2, 4];

  test("단위, 위쪽, 방향에 따라 맞춘 뒤의 크기를 보여 준다", () => {
    expect(fitted(size, as)).toEqual({ scale: 1, size });
    expect(fitted(size, { ...as, unit: "0.01" })?.scale).toBe(0.01);
    expect(fitted(size, { ...as, up: "z" })?.size).toEqual([1, 4, 2]);
    expect(fitted(size, { ...as, turn: "180" })?.size).toEqual(size);
    const both = { ...as, up: "z", turn: "90" } as const;
    expect(fitted(size, both)?.size).toEqual([2, 4, 1]);
  });

  test("세운 다음의 높이로 배율을 정한다", () => {
    const tall = { ...as, unit: "height", height: "1.6", up: "z" } as const;
    expect(fitted(size, tall)?.scale).toBeCloseTo(0.4);
    expect(fitted(size, tall)?.size[1]).toBeCloseTo(1.6);
    for (const height of ["", "0", "-1", "a"])
      expect(fitted(size, { ...tall, height })).toBeNull();
    expect(fitted([1, 0, 1], { ...tall, up: "y" })).toBeNull();
  });

  test("모델에서 잰 참고 그림만 그 뜻을 적는다", () => {
    const drawn = (look: string, depth_m: number[] | null) =>
      ({
        nodes: [{ type: "model_render", params: { look, depth_m } }],
      }) as unknown as Recipe;
    expect(measuredText(null)).toBeNull();
    expect(measuredText(drawn("color", null))).toBeNull();
    expect(measuredText(drawn("depth", [-0.32, 0.74]))).toContain("1.06m");
    for (const look of ["clay", "normal"])
      expect(measuredText(drawn(look, null))).toContain("실제 모델에서 잰");
    const guessed = (...types: string[]) =>
      ({
        nodes: types.map((type) => ({ type, params: {} })),
      }) as unknown as Recipe;
    const depth = measuredText(guessed("depth_estimate"));
    expect(depth).toContain("밝을수록 가깝습니다. AI가");
    expect(depth).toContain("실제로 잰 값이 아닙니다");
    expect(
      measuredText(guessed("depth_estimate", "normal_from_depth")),
    ).toContain("빨강이 셀수록 오른쪽");
  });

  test("바로 그릴 때는 높이만 정해도 맞춘다", () => {
    const model = { size, in_meters: true, bones: 3 };
    const fit = { scale: 1, up: "y", turn: 0, center: false, blender: null };
    // 그대로 그릴 수 있는 GLB는 새로 만들지 않는다.
    expect(quickFit(model, "glb", null)).toEqual({ fit: null });
    expect(quickFit(model, "glb", "1")).toEqual({
      fit: { ...fit, scale: 0.5 },
    });
    expect(quickFit(model, "glb", "2.0")).toEqual({ fit: null });
    expect(quickFit(model, "fbx", null)).toEqual({ fit });
    expect(quickFit({ ...model, bones: 0 }, "fbx", null)).toEqual({
      fit: { ...fit, center: true },
    });
    expect(quickFit(model, "fbx", "0")).toBeNull();
    // 단위가 없는 OBJ는 사람의 키로 본다.
    const obj = { ...model, in_meters: false };
    expect(heightOf(model)).toBe("2");
    expect(heightOf(obj)).toBe("1.7");
    expect(quickFit(obj, "obj", null)?.fit?.scale).toBeCloseTo(0.85);
    // 크기를 잴 수 없으면 GLB만 그대로 그린다.
    const none = { ...model, size: null };
    expect(quickFit(none, "glb", null)).toEqual({ fit: null });
    expect(quickFit(none, "fbx", null)).toBeNull();
  });
});

describe("프레임을 크게 보기", () => {
  test("칸에 들어가는 가장 큰 정수 배율로 키운다", () => {
    expect(enlarge([128, 128], [900, 416], 1)).toBe(3);
    // 화면 배율이 1.5면 화소 단위로 맞춘다. 416 × 1.5 = 624화소이고 4배가 들어간다.
    expect(enlarge([128, 128], [900, 416], 1.5)).toBeCloseTo(4 / 1.5);
  });
  test("칸보다 큰 그림은 줄여서 다 보여 준다", () => {
    expect(enlarge([1000, 832], [900, 416], 1)).toBe(0.5);
  });
});

describe("쉽게 쓰기", () => {
  test("검사 결과를 한 줄로 줄인다", () => {
    const of = (...all: Finding["severity"][]) =>
      findingSummary(all.map((severity) => ({ ...finding, severity })));
    expect(of("warn", "warn", "info")).toBe("쓸 수 있음. 주의 2개, 참고 1개");
    expect(of("warn", "error")).toBe("고칠 것이 있음. 오류 1개, 주의 1개");
  });

  test("파일 하나를 탈 없이 가져왔을 때만 바로 연다", () => {
    const report: ImportReport = {
      file_name: "a.png",
      outcome: "imported",
      asset_id: "에셋",
      format: "png",
      grade: "transform",
      width: 1,
      height: 1,
      warnings: [],
      error: null,
    };
    const item = (change: Partial<ImportReport>): JobItem => ({
      key: "0",
      label: "a.png",
      state: "succeeded",
      attempts: 1,
      error: null,
      output: { kind: "import", ...report, ...change },
      reused: false,
    });
    const warning: AppError = {
      code: "NOT_FOUND",
      message: "",
      detail: null,
      retriable: false,
      actions: [],
    };
    expect(onlyMade([item({})])).toBe("에셋");
    expect(onlyMade([item({}), item({})])).toBeNull();
    expect(onlyMade([item({ warnings: [warning] })])).toBeNull();
    // 움직이는 그림이라는 말은 연 화면에도 있다. 펼칠 수 없는 WebP에는 없다.
    const moving: AppError = { ...warning, code: "ANIMATION_IGNORED" };
    const gif = { warnings: [moving], format: "gif" };
    expect(onlyMade([item(gif)])).toBe("에셋");
    expect(onlyMade([item({ ...gif, format: "webp" })])).toBeNull();
    expect(onlyMade([item({ outcome: "duplicate" })])).toBeNull();
    expect(onlyMade([{ ...item({}), state: "running" }])).toBeNull();
    expect(onlyMade(undefined)).toBeNull();
  });

  test("항목이 하나인 작업은 그 안에서 몇 장째인지 보여 준다", () => {
    const one: Job = { ...job, total: 1, succeeded: 0, failed: 0 };
    const event = {
      job_id: "j",
      state: "running",
      done: 40,
      total: 96,
    } as const;
    expect(jobProgress(one, event)).toEqual({ done: 40, total: 96 });
    expect(jobProgress(one, { ...event, job_id: "k" })).toEqual({
      done: 0,
      total: 1,
    });
    const ended: Job = { ...one, state: "succeeded", succeeded: 1 };
    expect(jobProgress(ended, event)).toEqual({ done: 1, total: 1 });
  });

  test("준비된 규격은 캐릭터가 같은 비율로 들어간다", () => {
    for (const { spec } of READY) {
      const { canvas, anchor, camera } = spec;
      expect(anchor).toMatchObject({ x: canvas.width / 2 });
      // 비스듬히 위에서 보면 앞으로 내민 발이 발 자리보다 아래에 그려진다.
      const under = camera.elevation_deg > 0 ? 0.156 : 0.094;
      expect(1 - anchor.y / canvas.height).toBeCloseTo(under, 2);
      expect(camera.pixels_per_meter).toBe(canvas.height / 2);
    }
  });

  test("이미 저장한 이름의 준비된 규격은 다시 보이지 않는다", () => {
    expect(readyPresets([]).map((r) => r.name)[0]).toBe("캐릭터 128");
    expect(readyPresets(["캐릭터 128"]).map((r) => r.name)).not.toContain(
      "캐릭터 128",
    );
  });
});

describe("원본 크기 그대로 도트로 바꾸기", () => {
  const town = { width: 384, height: 256 };

  test("줄였다가 같은 크기로 키우고, 자르거나 둘레를 비우지 않는다", () => {
    const trimmed = withStep(recipe, "trim", { type: "crop_trim", params: {} });
    const made = withWhole(trimmed, wholeSize(town, 4));
    expect(made.nodes.map((n) => [n.key, n.inputs.image])).toEqual([
      ["alpha", "$input"],
      ["scale", "alpha.image"],
      ["dots", "scale.image"],
    ]);
    expect(made.nodes[1]?.params).toMatchObject({
      width: 96,
      height: 64,
      fit: "stretch",
    });
    expect(made.nodes[2]?.params).toMatchObject(town);
    expect(wholeOf(made)).toEqual({ ...town, dot: 4 });
    expect(wholeOf(trimmed)).toBeNull();
  });

  test("도트 크기를 바꾸거나 외곽선을 둘러도 크기가 그대로다", () => {
    const lined = withOutline(withWhole(recipe, wholeSize(town, 2)), {
      color: null,
    });
    expect(wholeOf(lined)).toEqual({ ...town, dot: 2 });
    const thick = withWhole(lined, wholeSize(town, 8));
    expect(wholeOf(thick)).toEqual({ ...town, dot: 8 });
    expect(thick.nodes.map((n) => n.key)).toContain("outline");
    expect(wholeOf(withWhole(thick, wholeSize(town, 1)))?.dot).toBe(1);
  });

  test("나누어떨어지지 않으면 가장 가까운 크기로 맞춘다", () => {
    expect(wholeSize({ width: 101, height: 3 }, 8)).toEqual({
      width: 104,
      height: 8,
      dot: 8,
    });
  });

  test("큰 그림일수록 굵은 도트를 권한다", () => {
    expect(suggestDot(town, 1)).toBe(2);
    expect(suggestDot({ width: 1920, height: 1080 }, 1)).toBe(8);
    expect(suggestDot(town, 4)).toBe(4);
  });
});

describe("규격의 크기 바꾸기", () => {
  const start = READY[0].spec;

  test("지웠다가 다시 써도 기준점이 같은 비율의 자리에 있다", () => {
    let now = start;
    for (const typed of [12, 1, 0, 3, 38, 384])
      now = resized(now, start, "width", typed);
    expect(now.canvas).toEqual({ width: 384, height: 128 });
    expect(now.anchor).toMatchObject({ x: 192, y: 108 });
    expect(now.camera).toEqual(start.camera);
  });

  test("높이를 바꾸면 3D도 같은 비율로 작아져 잘리지 않는다", () => {
    let now = start;
    for (const typed of [12, 1, 0, 9, 96])
      now = resized(now, start, "height", typed);
    expect(now.camera.pixels_per_meter).toBe(48);
    expect(now.anchor.y).toBe(81);
  });

  test("도트 크기는 너비와 높이를 모두 나누는 수만 고른다", () => {
    expect(dotSizes({ width: 384, height: 256 })).toEqual([1, 2, 4, 8, 16]);
    expect(dotSizes({ width: 0, height: 256 })).toEqual([1]);
    const thick = { ...start, pixel_size: 4 };
    expect(resized(thick, thick, "width", 130).pixel_size).toBe(2);
    expect(resized(thick, thick, "width", 256).pixel_size).toBe(4);
  });
});

describe("빙 돌려 찍은 영상", () => {
  /** 15도씩 돈 24장. `bad`번은 쓸 수 없다. */
  const frames = (...bad: number[]): TurnFrame[] =>
    Array.from({ length: 24 }, (_, i) => ({
      azimuth_deg: i * 15,
      verdict: bad.includes(i) ? "blurred" : "good",
    }));
  const views = (...args: Parameters<typeof turnViews>) =>
    Object.fromEntries(turnViews(...args).map((v) => [v.side, v.frame]));

  test("앞모습과 도는 쪽으로 네 방향을 고른다", () => {
    expect(views(frames(), 0, 360, true, 4)).toEqual({
      S: 0,
      W: 6,
      N: 12,
      E: 18,
    });
    // 얼굴이 화면 오른쪽을 보면 왼쪽과 오른쪽이 바뀐다.
    expect(views(frames(), 0, 360, false, 4)).toEqual({
      S: 0,
      W: 18,
      N: 12,
      E: 6,
    });
    expect(views(frames(), 20, 360, true, 4)).toEqual({
      S: 20,
      W: 2,
      N: 8,
      E: 14,
    });
    expect(Object.keys(views(frames(), 0, 360, true, 8))).toHaveLength(8);
  });

  test("쓸 수 없는 그림은 건너뛰고, 너무 멀면 비워 둔다", () => {
    const one = views(frames(6), 0, 360, true, 4).W;
    expect(one).toBeNull();
    const fine = frames(6).flatMap((f) => [
      f,
      { azimuth_deg: f.azimuth_deg + 7.5, verdict: "good" as const },
    ]);
    expect(views(fine, 0, 360, true, 4).W).toBe(11);
    expect(nextFrame(frames(6), 5, 1)).toBe(7);
    expect(nextFrame(frames(), 0, -1)).toBe(23);
    expect(nextFrame(frames(), 23, 1)).toBe(0);
  });

  test("반 바퀴만 돌면 보이지 않는 쪽은 비운다", () => {
    expect(views(frames(), 0, 180, true, 4)).toEqual({
      S: 0,
      W: 12,
      N: 23,
      E: null,
    });
    // 가운데가 앞모습이면 두 옆모습이 있다.
    expect(views(frames(), 12, 180, true, 4)).toEqual({
      S: 12,
      W: 23,
      N: null,
      E: 0,
    });
    expect(sideFrame(frames(), 0, 180)).toEqual({ frame: 12, ahead: true });
    expect(sideFrame(frames(), 23, 180)).toEqual({ frame: 11, ahead: false });
  });

  test("앞모습 후보와 요약", () => {
    expect(frontChoices(frames(), 12)).toEqual([
      0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22,
    ]);
    expect(turnSummary(frames())).toBe("그림 24장을 살펴보았습니다.");
    expect(turnSummary(frames(3, 4))).toBe(
      "그림 24장을 살펴보았습니다. 흐린 그림 2장은 뺐습니다.",
    );
    expect(
      videoText({
        duration_ms: 5040,
        width: 1280,
        height: 720,
        fps: 24,
        color: null,
      }),
    ).toBe("5초, 1280 × 720");
  });
});
