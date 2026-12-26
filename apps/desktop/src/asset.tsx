import { useQuery } from "@tanstack/react-query";
import { Fragment, lazy, Suspense, useState } from "react";
import type { Route, Screen } from "./app";
import type { AppError } from "./bindings/AppError";
import type { AssetDetail } from "./bindings/AssetDetail";
import type { Category } from "./bindings/Category";
import type { Decision } from "./bindings/Decision";
import type { Finding } from "./bindings/Finding";
import type { Fit } from "./bindings/Fit";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { PreviewInfo } from "./bindings/PreviewInfo";
import type { Project } from "./bindings/Project";
import type { Recipe } from "./bindings/Recipe";
import type { Revision } from "./bindings/Revision";
import { Compare, type Shown, type Spot } from "./compare";
import { useAction, usePresets, useRevisionJob } from "./data";
import { ipc, previewUrl, thumbUrl } from "./ipc";
import {
  approvalProblem,
  baseOf,
  CATEGORY,
  deletedText,
  drawable,
  fileSize,
  findingSummary,
  isAse,
  isImage,
  isModel,
  isPalette,
  isSound,
  keepsSize,
  measuredText,
  missingText,
  modelFacts,
  money,
  ORIGIN,
  openErrors,
  type Place,
  placesOf,
  RIGHTS,
  rowStatus,
  SEVERITY,
  STATE,
  suggestDot,
  wholeOf,
  wholeSize,
  withOutline,
  withSnap,
  withStep,
  withWhole,
} from "./logic";
import { NormalizePanel, RenderPanel } from "./model";
import { ALPHA, PresetDialog, SCALE } from "./preset";
import {
  AsepritePanel,
  BackgroundPanel,
  Motion,
  SheetPanel,
  VectorPanel,
} from "./sheet";
import { OggPanel, SoundView } from "./sound";
import { SourceDialog } from "./source";
import { TagDialog } from "./tags";
import {
  CheckBox,
  Choice,
  ErrorBox,
  Labeled,
  Status,
  TextField,
  Thumb,
} from "./ui";

type At = Extract<Route, { at: "asset" }>;

export function AssetScreen(
  props: Screen & {
    route: At;
    /** 라이브러리에서 고른 것에서 뺀다. */
    unselect: (id: string) => void;
  },
) {
  const { route, go } = props;
  const id = route.ids[route.index] ?? "";
  const detail = useQuery({
    queryKey: ["asset", id],
    queryFn: () => ipc.assetGet(id),
  });
  const step = (by: number) => go({ ...route, index: route.index + by });
  const { busy, error, run } = useAction();
  const deleted = detail.data?.deleted ?? false;
  const remove = () =>
    run(async () => {
      await ipc.assetDelete([id], !deleted);
      props.unselect(id);
      if (deleted) return props.notify("에셋을 되살렸습니다");
      // 검토하던 중이면 다음 것으로 넘어간다. 지운 것은 "이전"에도 나오지 않는다.
      const ids = route.ids.filter((other) => other !== id);
      if (route.review && ids.length)
        go({ ...route, ids, index: Math.min(route.index, ids.length - 1) });
      else go({ at: route.review ? "home" : "library" });
      props.notify(deletedText(1), () => ipc.assetDelete([id], false));
    });
  const row = detail.data?.row;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          className="btn"
          onClick={() => go({ at: "library" })}
        >
          목록
        </button>
        {row && (
          <>
            <h1>{row.name}</h1>
            <span className="text-soft">
              {CATEGORY[row.category]}, {rowStatus(row)}
            </span>
          </>
        )}
        {row && (
          <button
            type="button"
            className={`btn ml-auto ${deleted ? "btn-go" : ""}`}
            disabled={busy}
            onClick={remove}
          >
            {deleted ? "되살리기" : "에셋 지우기"}
          </button>
        )}
        {route.ids.length > 1 && (
          <div className="flex items-center gap-2">
            <span className="text-soft">
              {route.review ? "검토 " : ""}
              {route.index + 1} / {route.ids.length}
            </span>
            <button
              type="button"
              className="btn"
              disabled={route.index === 0}
              onClick={() => step(-1)}
            >
              이전
            </button>
            <button
              type="button"
              className="btn"
              disabled={route.index + 1 >= route.ids.length}
              onClick={() => step(1)}
            >
              다음
            </button>
          </div>
        )}
      </div>
      <ErrorBox error={error ?? detail.error} />
      {deleted && <p className="panel">지운 에셋입니다.</p>}
      {detail.data && (
        <Detail
          {...props}
          detail={detail.data}
          onDecided={(text) => {
            if (!route.review) return;
            if (route.index + 1 < route.ids.length) step(1);
            else go({ at: "home" });
            props.notify(text);
          }}
        />
      )}
    </div>
  );
}

const shown = (r: Revision): Shown => ({
  url: thumbUrl(r.id, "full"),
  label: `${revisionName(r)} ${r.width} × ${r.height}`,
  width: r.width ?? 1,
  height: r.height ?? 1,
  converted: r.origin !== "original",
});
const revisionName = (r: Revision) =>
  r.origin === "original" ? "원본" : `${r.seq}번 결과`;

function Detail(
  props: Screen & {
    detail: AssetDetail;
    onDecided: (text: string) => void;
  },
) {
  const { detail, project } = props;
  const revisions = detail.revisions;
  const original = revisions.at(-1);
  const [leftId, setLeft] = useState(original?.id);
  const [rightId, setRight] = useState(revisions[0]?.id);
  const [preview, setPreview] = useState<PreviewInfo | null>(null);
  const [spot, setSpot] = useState<Spot | null>(null);
  /** 3D 화면에서 짚어 보는 검사 규칙. */
  const [marked, setMarked] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [tagging, setTagging] = useState(false);
  const right = revisions.find((r) => r.id === rightId) ?? revisions[0];
  const left = revisions.find(
    (r) => r.id === leftId && r.id !== right?.id && isImage(r),
  );
  const presets = usePresets().data;
  // 기준점은 지금 프로젝트 규격이 아니라 그 그림을 만든 규격에서 찾는다.
  const madeWith = preview
    ? project.preset_revision_id
    : right?.recipe?.preset_revision_id;
  const spec = presets?.find((p) => p.id === madeWith)?.spec;
  const findings = useQuery({
    // 모델은 저장해 둔 결과 대신 지금 프로젝트의 규격으로 새로 검사한다.
    queryKey: ["findings", right?.id, right?.model && project],
    queryFn: () =>
      right?.model
        ? ipc.modelCheck(right.id, project.id)
        : ipc.revisionFindings(right?.id ?? ""),
    enabled: right !== undefined,
  });
  const rights = useQuery({
    queryKey: ["rights", right?.id],
    queryFn: () => ipc.rightsGet(right?.id ?? ""),
    enabled: right !== undefined,
  });
  const diff = useQuery({
    queryKey: ["compare", left?.id, right?.id],
    queryFn: () => ipc.revisionCompare(left?.id ?? "", right?.id ?? ""),
    enabled: Boolean(left && right && isImage(right)),
    // 차이 그림은 Rust가 몇 개만 기억하므로 다시 볼 때 새로 만든다.
    staleTime: 0,
    gcTime: 0,
  });
  if (!right || !original) return null;

  const image = isImage(right);
  const sound = isSound(original.format);
  const FilePanel = right.format === "svg" ? VectorPanel : SheetPanel;
  const base = baseOf(revisions, right);
  const rightShown = preview
    ? {
        url: previewUrl(preview.id),
        label: `미리보기(저장 안 됨) ${preview.width} × ${preview.height}`,
        width: preview.width,
        height: preview.height,
        converted: true,
      }
    : shown(right);
  const fits =
    spec &&
    rightShown.width === spec.canvas.width &&
    rightShown.height === spec.canvas.height;
  const pick = (id: string) => {
    setPreview(null);
    setSpot(null);
    setMarked(null);
    setRight(id);
  };
  const measured = measuredText(right.recipe);
  const whole = !preview && right.recipe ? wholeOf(right.recipe) : null;
  const found = preview?.findings ?? findings.data ?? [];
  const marks = placesOf(found.find((f) => f.rule_id === marked));

  return (
    <div className="grid grid-cols-[minmax(0,1fr)_18rem] items-start gap-4">
      <div className="space-y-4">
        {measured && <p className="panel">{measured}</p>}
        {image && !preview && (
          <Motion key={`motion ${right.id}`} revisionId={right.id} />
        )}
        {image ? (
          <Compare
            left={preview ? shown(base) : left ? shown(left) : null}
            right={rightShown}
            diff={preview ? undefined : diff.data}
            anchor={fits ? spec.anchor : null}
            dot={whole?.dot ?? (fits ? spec.pixel_size : 1)}
            spot={spot}
          />
        ) : sound ? (
          <SoundView revision={right} />
        ) : right.model ? (
          <ModelView
            key={right.id}
            project={project}
            revision={right}
            model={right.model}
            places={marks}
            onMade={(id) =>
              props.go({ at: "asset", ids: [id], index: 0, review: false })
            }
          />
        ) : (
          <p className="panel">
            {isPalette(right.format)
              ? "팔레트입니다. 프로젝트 규격에서 골라 쓸 수 있습니다."
              : isModel(right.format)
                ? "읽은 정보가 없습니다. 원본을 다시 가져오면 정보를 읽거나 읽지 못한 까닭을 알려 줍니다."
                : "이 형식은 아직 그림으로 볼 수 없어 원본만 보관합니다."}
          </p>
        )}
        {revisions.length > 1 && (
          <Strip
            revisions={revisions}
            left={left?.id}
            right={preview ? undefined : right.id}
            setLeft={setLeft}
            setRight={pick}
            notify={props.notify}
          />
        )}
        {image && !measured && (
          <Settings
            key={`settings ${right.id}`}
            project={project}
            category={detail.row.category}
            base={base}
            from={right.id === base.id ? null : right.recipe}
            onPreview={(p) => {
              setSpot(null);
              setPreview(p);
            }}
            onSaved={pick}
          />
        )}
      </div>
      <div className="space-y-4">
        {(image || right.model || found.length > 0) && (
          <Findings
            findings={found}
            busy={right.model !== null && findings.isPending}
            error={findings.error}
            original={image && !preview && right.origin === "original"}
            onSpot={setSpot}
            marked={marked}
            onMark={setMarked}
          />
        )}
        <section className="panel space-y-2">
          <h2>출처와 권리</h2>
          <p>
            얻은 방법: {ORIGIN[detail.source.origin]}
            {detail.source.creator && `, 제작자 ${detail.source.creator}`}
          </p>
          {detail.source.tool && (
            <p className="select-text">
              만든 도구: {detail.source.tool}
              {detail.source.tool_version && `, ${detail.source.tool_version}`}
            </p>
          )}
          {detail.generated && (
            <>
              <p className="select-text">
                설명: {detail.generated.request.prompt}
              </p>
              <p>
                비용:{" "}
                {detail.generated.spent_micros === null
                  ? `서비스가 알려 주지 않음 (승인 ${money(detail.generated.approved_micros)})`
                  : money(detail.generated.spent_micros)}
                {detail.generated.spent_micros === 0 &&
                  " (무료나 구독 횟수를 씀)"}
              </p>
            </>
          )}
          {detail.source.url && (
            <p className="select-text">{detail.source.url}</p>
          )}
          {detail.licenses.map((l) => (
            <p key={l.id}>
              {l.terms.name}
              {l.proof_hash ? " (증빙 있음)" : " (증빙 없음)"}
            </p>
          ))}
          {rights.data && (
            <>
              <p className="font-medium">
                {RIGHTS[rights.data.state]}.{" "}
                {rights.data.state === "cleared"
                  ? "상업용으로 쓸 수 있음"
                  : "상업용으로 내보낼 수 없음"}
              </p>
              <ul className="text-bad">
                {rights.data.problems.map((p) => (
                  <li key={p.asset_id}>
                    {p.asset_id === detail.row.id ? (
                      p.asset_name
                    ) : (
                      <button
                        type="button"
                        className="link"
                        onClick={() =>
                          props.go({
                            at: "asset",
                            ids: [p.asset_id],
                            index: 0,
                            review: false,
                          })
                        }
                      >
                        {p.asset_name}
                      </button>
                    )}
                    :{" "}
                    {p.missing.length
                      ? `${missingText(p.missing)} 없음`
                      : "라이선스가 금지함"}
                  </li>
                ))}
              </ul>
            </>
          )}
          <ErrorBox error={rights.error} />
          <button
            type="button"
            className="btn"
            onClick={() => setEditing(true)}
          >
            고치기
          </button>
        </section>
        {(image ||
          (sound && right.format === "ogg") ||
          (right.model && findings.data)) &&
          !preview && (
            <Decide
              key={`${right.id}${right.state}`}
              project={project}
              revision={right}
              findings={findings.data ?? []}
              onDecided={props.onDecided}
            />
          )}
        {original.model && (
          <NormalizePanel
            key={`fit${original.id}`}
            project={project}
            original={original}
            model={original.model}
            onSaved={pick}
          />
        )}
        {sound && (
          <OggPanel
            key={`ogg${original.id}`}
            project={project}
            original={original}
            onSaved={pick}
          />
        )}
        {isAse(right.format) && !preview && (
          <AsepritePanel
            key={`ase${right.id}`}
            project={project}
            revision={right}
            onSaved={pick}
          />
        )}
        {image && right.format !== "svg" && !preview && (
          <BackgroundPanel
            key={`matte${right.id}`}
            project={project}
            revision={right}
            onSaved={pick}
          />
        )}
        {image && !preview && (
          <FilePanel
            key={`sheet${right.id}`}
            project={project}
            revision={right}
            onSaved={pick}
          />
        )}
        <section className="panel space-y-2">
          <h2>태그</h2>
          <p>{detail.row.tags.join(", ") || "붙인 태그가 없습니다."}</p>
          <button
            type="button"
            className="btn"
            onClick={() => setTagging(true)}
          >
            태그 바꾸기
          </button>
        </section>
        <section className="panel space-y-1">
          <h2>원본 파일</h2>
          <p>
            {original.file_name}, {fileSize(original.size)}
          </p>
          <p className="select-text text-soft">해시 {original.hash}</p>
          {detail.original_path && (
            <p className="select-text text-soft">
              가져온 곳 {detail.original_path}
            </p>
          )}
          {detail.files.length > 0 && (
            <details>
              <summary>함께 보관한 파일 {detail.files.length}개</summary>
              <ul className="select-text break-all text-soft">
                {detail.files.map((name) => (
                  <li key={name}>{name}</li>
                ))}
              </ul>
            </details>
          )}
          {detail.missing_files.length > 0 && (
            <div className="text-bad">
              <p>빠진 파일이 있습니다. 폴더째 다시 가져오면 함께 들어옵니다.</p>
              <ul className="select-text break-all">
                {detail.missing_files.map((name) => (
                  <li key={name}>{name}</li>
                ))}
              </ul>
            </div>
          )}
        </section>
      </div>
      {tagging && (
        <TagDialog
          rows={[detail.row]}
          onClose={() => setTagging(false)}
          onSaved={() => setTagging(false)}
        />
      )}
      {editing && (
        <SourceDialog
          assetIds={[detail.row.id]}
          onClose={() => setEditing(false)}
          onSaved={(text) => {
            setEditing(false);
            props.notify(text);
          }}
        />
      )}
    </div>
  );
}

function Strip(props: {
  revisions: Revision[];
  left: string | undefined;
  right: string | undefined;
  setLeft: (id: string) => void;
  setRight: (id: string) => void;
  notify: Screen["notify"];
}) {
  const oldestFirst = props.revisions.toReversed();
  const { busy, error, run } = useAction();
  // 첫 리비전은 에셋을 지울 때 함께 지운다.
  const target = oldestFirst.find((r, i) => i > 0 && r.id === props.right);
  const used = oldestFirst.some((r) => r.parent_id === target?.id);
  const remove = (r: Revision) =>
    run(async () => {
      await ipc.revisionDelete(r.id, true);
      props.notify(`${revisionName(r)}를 지웠습니다.`, () =>
        ipc.revisionDelete(r.id, false),
      );
    });
  return (
    <section aria-label="리비전" className="space-y-2">
      <div className="flex items-start gap-2 overflow-x-auto p-1">
        {oldestFirst.map((r) => (
          <button
            key={r.id}
            type="button"
            aria-pressed={r.id === props.right}
            className={`relative w-28 shrink-0 border p-1.5 text-left ${
              r.id === props.right
                ? "border-transparent bg-key-soft"
                : "border-line bg-panel"
            }`}
            onClick={() => props.setRight(r.id)}
          >
            {r.id === props.right && (
              <span className="marquee absolute inset-0 z-1" />
            )}
            <Thumb revisionId={r.id} file={r} size={128} />
            <span className="mt-1 block">{revisionName(r)}</span>
            {r.origin !== "original" || r.state !== "draft" ? (
              <Status state={r.state}>{STATE[r.state]}</Status>
            ) : null}
          </button>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {oldestFirst.some(isImage) && (
          <Choice
            inline
            label="왼쪽에 비교할 그림"
            value={props.left ?? ""}
            options={Object.fromEntries([
              ["", "없음"],
              ...oldestFirst
                .filter((r) => r.id !== props.right && isImage(r))
                .map((r) => [r.id, revisionName(r)]),
            ])}
            onChange={props.setLeft}
          />
        )}
        {target && (
          <button
            type="button"
            className="btn ml-auto"
            disabled={busy || used}
            onClick={() => remove(target)}
          >
            {revisionName(target)} 지우기
          </button>
        )}
      </div>
      {target && used && (
        <p className="text-right text-soft">
          이것으로 만든 결과를 먼저 지워야 지울 수 있습니다.
        </p>
      )}
      <ErrorBox error={error} />
    </section>
  );
}

function Findings(props: {
  findings: Finding[];
  busy: boolean;
  error: AppError | null;
  original: boolean;
  onSpot: (spot: Spot) => void;
  marked: string | null;
  onMark: (rule: string | null) => void;
}) {
  return (
    <section className="panel space-y-2">
      <h2>검사</h2>
      <ErrorBox error={props.error} />
      {props.findings.length === 0 && !props.error && (
        <p>
          {props.busy
            ? "검사하고 있습니다."
            : props.original
              ? "원본은 그대로 쓸 때만 검사합니다."
              : "문제가 없습니다."}
        </p>
      )}
      {props.findings.length > 0 && (
        <details open={openErrors(props.findings).length > 0}>
          <summary>{findingSummary(props.findings)}</summary>
          <ul className="mt-2 space-y-2">
            {props.findings.map((f) => {
              const first = f.evidence.first as [number, number] | undefined;
              const count = f.evidence.count as number | undefined;
              const places = placesOf(f).length;
              const on = props.marked === f.rule_id;
              return (
                <li key={f.rule_id}>
                  <span className={f.severity === "error" ? "text-bad" : ""}>
                    {SEVERITY[f.severity]}: {f.message}
                  </span>
                  {first && (
                    <button
                      type="button"
                      className="link block"
                      onClick={() => props.onSpot({ x: first[0], y: first[1] })}
                    >
                      {count?.toLocaleString()}픽셀, 첫 위치 ({first.join(", ")}
                      )
                    </button>
                  )}
                  {places > 0 && (
                    <button
                      type="button"
                      className="link block"
                      aria-pressed={on}
                      onClick={() => props.onMark(on ? null : f.rule_id)}
                    >
                      {on ? "표시 지우기" : "모양에서 보기"}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        </details>
      )}
    </section>
  );
}

function Decide(props: {
  project: Project;
  revision: Revision;
  findings: Finding[];
  onDecided: (text: string) => void;
}) {
  const { revision, findings } = props;
  const [waived, setWaived] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const { busy, error, run } = useAction();
  const errors = openErrors(findings);
  const problem = approvalProblem(findings, waived, note);
  const decide = (decision: Decision, text: string) =>
    run(async () => {
      await ipc.revisionDecide({
        revision_id: revision.id,
        project_id: props.project.id,
        decision,
        note,
        waived_rules: decision === "approved" ? waived : [],
      });
      props.onDecided(`${revision.file_name}: ${text}`);
    });
  const approved = revision.state === "approved";
  // 방금 가져온 그림과 모델은 도트로 바꾸는 것이 먼저다. 승인은 접어 둔다. 소리 원본은 OGG일 때만
  // 여기에 오고, 바꿀 것이 없다.
  const raw =
    revision.origin === "original" &&
    revision.state === "draft" &&
    !isSound(revision.format);
  const body = (
    <>
      <p>
        {raw
          ? "도트로 바꾸지 않고 이 파일을 그대로 게임에 쓸 때만 승인하세요. 승인한 것만 내보낼 수 있습니다."
          : `지금 상태: ${STATE[revision.state]}`}
      </p>
      {!approved &&
        errors.map((f) => (
          <CheckBox
            key={f.rule_id}
            checked={waived.includes(f.rule_id)}
            onChange={(on) =>
              setWaived(
                on
                  ? [...waived, f.rule_id]
                  : waived.filter((w) => w !== f.rule_id),
              )
            }
          >
            "{f.message}"를 예외로 허용
          </CheckBox>
        ))}
      <Labeled label={errors.length && !approved ? "사유" : "사유 (선택)"}>
        <textarea
          className="field"
          rows={2}
          value={note}
          onChange={(e) => setNote(e.target.value)}
        />
      </Labeled>
      {!approved && problem && <p className="text-soft">{problem}.</p>}
      <ErrorBox error={error} />
      <div className="flex gap-2">
        {approved ? (
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => decide("revoked", "승인을 취소했습니다")}
          >
            승인 취소
          </button>
        ) : (
          <button
            type="button"
            className="btn btn-go"
            disabled={busy || problem !== null}
            onClick={() => decide("approved", "승인했습니다")}
          >
            승인
          </button>
        )}
        {revision.state !== "rejected" && revision.state !== "superseded" && (
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => decide("rejected", "반려했습니다")}
          >
            반려
          </button>
        )}
      </div>
    </>
  );
  if (raw)
    return (
      <details className="panel">
        <summary>원본을 그대로 쓰기</summary>
        <div className="mt-3 space-y-3">{body}</div>
      </details>
    );
  return (
    <section className="panel space-y-3">
      <h2>결정</h2>
      {body}
    </section>
  );
}

const FIT: Record<Fit, string> = {
  contain: "비율 유지",
  stretch: "꽉 채우기",
  original: "크기 유지",
};

const within = (s: string, low: number, high: number) =>
  Math.min(high, Math.max(low, Math.trunc(Number(s)) || low));
const toHex = (color: [number, number, number]) =>
  `#${color.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
const fromHex = (hex: string): [number, number, number] => {
  const n = Number.parseInt(hex.slice(1), 16);
  return [n >> 16, (n >> 8) & 255, n & 255];
};

/** `base`에서 다시 변환한다. 저장하기 전에는 아무것도 남지 않는다. */
function Settings(props: {
  project: Project;
  category: Category;
  /** 원본이거나, 프레임으로 나눈 시트. */
  base: Revision;
  from: Recipe | null;
  onPreview: (preview: PreviewInfo | null) => void;
  onSaved: (revisionId: string) => void;
}) {
  const { project, base, onSaved } = props;
  const preset = project.preset_revision_id;
  const spec = usePresets().data?.find((p) => p.id === preset)?.spec;
  const start = useQuery({
    queryKey: ["recipe", preset],
    queryFn: () => ipc.pipelineRecipe(preset ?? ""),
    enabled: preset !== null,
  });
  const sheet = useQuery({
    queryKey: ["sheet", base.id],
    queryFn: () => ipc.sheetInfo(base.id),
  });
  const [edited, setEdited] = useState<Recipe | null>(null);
  const [choosing, setChoosing] = useState(false);
  // 소수점을 찍는 도중의 글자도 그대로 보여 준다.
  const [cell, setCell] = useState<string | null>(null);
  const { busy, error, run } = useAction();
  const job = useRevisionJob(onSaved);
  // 규격을 바꾼 뒤에는 지난 설정이 아니라 새 규격에서 시작한다.
  const same = props.from?.preset_revision_id === preset ? props.from : null;
  const size = { width: base.width ?? 1, height: base.height ?? 1 };
  const whole = (r: Recipe) =>
    withWhole(r, wholeSize(size, suggestDot(size, spec?.pixel_size ?? 1)));
  // 프레임으로 나눈 시트는 프레임마다 규격의 칸에 맞춘다.
  const single = sheet.data === null;
  const first =
    start.data &&
    (single && keepsSize(props.category) ? whole(start.data) : start.data);
  const recipe = edited ?? same ?? first;

  if (!preset)
    return (
      <section className="panel space-y-3">
        <h2>도트로 바꾸기</h2>
        <p>도트로 바꾸려면 프로젝트 규격을 먼저 정해야 합니다.</p>
        <button
          type="button"
          className="btn btn-go"
          onClick={() => setChoosing(true)}
        >
          규격 정하기
        </button>
        {choosing && (
          <PresetDialog project={project} onClose={() => setChoosing(false)} />
        )}
      </section>
    );
  if (!recipe || !spec || sheet.isPending)
    return <ErrorBox error={start.error} />;

  const alpha = recipe.nodes.find((n) => n.type === "alpha_clean");
  const scale = recipe.nodes.find((n) => n.key === "scale");
  const snap = recipe.nodes.find((n) => n.type === "pixel_snap");
  const palette = recipe.nodes.find((n) => n.type === "palette_map");
  const outline = recipe.nodes.find((n) => n.type === "outline");
  const stabilize = recipe.nodes.find((n) => n.type === "stabilize");
  const has = (key: string) => recipe.nodes.some((n) => n.key === key);
  const update = (next: Recipe) => {
    props.onPreview(null);
    setEdited(next);
  };
  const setSnap = (value: { cell: number | null } | null) =>
    update(withSnap(recipe, value));
  const change = (key: string, params: object) =>
    update({
      ...recipe,
      nodes: recipe.nodes.map((n) =>
        n.key === key
          ? ({ ...n, params: { ...n.params, ...params } } as typeof n)
          : n,
      ),
    });
  const working = busy || job.working;
  const kept = wholeOf(recipe);
  const { canvas } = spec;
  return (
    <section className="panel space-y-3">
      <h2>도트로 바꾸기</h2>
      <div className="grid grid-cols-3 gap-3">
        {single && (
          <Choice
            label="결과 크기"
            value={kept ? "whole" : "canvas"}
            options={{
              canvas: `규격에 맞추기 (${canvas.width} × ${canvas.height})`,
              whole: `원본 크기 그대로 (${size.width} × ${size.height})`,
            }}
            hint={
              kept
                ? "배경이나 건물에 맞습니다."
                : "캐릭터나 소품에 맞습니다. 배경은 원본 크기를 고르세요."
            }
            onChange={(to) =>
              start.data && update(to === "whole" ? whole(recipe) : start.data)
            }
          />
        )}
        {kept && (
          <Choice
            label="도트 크기"
            value={String(kept.dot)}
            options={Object.fromEntries(
              [...new Set([1, 2, 3, 4, 6, 8, 12, 16, kept.dot])]
                .sort((a, b) => a - b)
                .map((n) => [
                  String(n),
                  n === 1 ? "1픽셀 (이미 도트인 그림)" : `${n}픽셀`,
                ]),
            )}
            hint="클수록 도트가 굵어집니다."
            onChange={(n) =>
              update(withWhole(recipe, wholeSize(size, Number(n))))
            }
          />
        )}
        {scale?.type === "pixel_resize" && (
          <Choice
            label="줄이는 방법"
            value={scale.params.method}
            options={SCALE}
            onChange={(method) => change(scale.key, { method })}
          />
        )}
      </div>
      <ErrorBox error={error ?? job.error} />
      <div className="flex items-center gap-2">
        <button
          type="button"
          className="btn"
          disabled={working}
          onClick={() =>
            run(async () =>
              props.onPreview(await ipc.pipelinePreview(base.id, recipe)),
            )
          }
        >
          미리보기
        </button>
        <button
          type="button"
          className="btn btn-go"
          disabled={working}
          onClick={() =>
            job.start(() => ipc.pipelineRun(project.id, [base.id], recipe))
          }
        >
          도트로 바꾸기
        </button>
        <span className="text-soft">
          {base.recipe
            ? `항상 ${base.recipe.nodes[0]?.type === "svg_raster" ? "SVG를 그린 그림" : "프레임으로 나눈 시트"}에서 다시 변환합니다.`
            : "원본은 그대로 두고 새 결과를 만듭니다."}
        </span>
      </div>
      <details>
        <summary>자세한 설정</summary>
        <div className="mt-3 space-y-3">
          <div className="grid grid-cols-3 gap-3">
            {alpha?.type === "alpha_clean" && (
              <>
                <TextField
                  label="투명도 임계값"
                  type="number"
                  value={String(alpha.params.threshold)}
                  onChange={(s) =>
                    change(alpha.key, {
                      threshold: Math.min(
                        255,
                        Math.max(0, Math.trunc(Number(s))),
                      ),
                    })
                  }
                />
                <Choice
                  label="투명도"
                  value={alpha.params.mode}
                  options={ALPHA}
                  onChange={(mode) => change(alpha.key, { mode })}
                />
              </>
            )}
            {scale?.type === "pixel_resize" && !kept && (
              <Choice
                label="맞춤"
                value={scale.params.fit}
                options={FIT}
                onChange={(fit) => change(scale.key, { fit })}
              />
            )}
          </div>
          {!kept && (
            <>
              <CheckBox
                checked={snap !== undefined}
                onChange={(on) => {
                  setCell(null);
                  setSnap(on ? { cell: null } : null);
                }}
              >
                가짜 도트의 격자 맞추기 (AI가 크게 그린 도트를 실제 크기로
                줄입니다)
              </CheckBox>
              {snap?.type === "pixel_snap" && (
                <TextField
                  label="칸 크기 (비우면 자동)"
                  value={cell ?? String(snap.params.cell ?? "")}
                  onChange={(s) => {
                    setCell(s);
                    // 숫자가 아니면 0을 보내 허용 범위를 안내받는다.
                    setSnap({ cell: s.trim() === "" ? null : Number(s) || 0 });
                  }}
                />
              )}
            </>
          )}
          {palette?.type === "palette_map" && (
            <CheckBox
              checked={palette.params.dither > 0}
              onChange={(on) => change("palette", { dither: on ? 50 : 0 })}
            >
              디더링 (팔레트에 없는 색을 두 색의 무늬로 나타냅니다)
            </CheckBox>
          )}
          {palette?.type === "palette_map" && palette.params.dither > 0 && (
            <TextField
              label="디더링 세기 (1~100)"
              type="number"
              value={String(palette.params.dither)}
              onChange={(s) => change("palette", { dither: within(s, 1, 100) })}
            />
          )}
          <CheckBox
            checked={has("despeckle")}
            onChange={(on) =>
              update(
                withStep(
                  recipe,
                  "despeckle",
                  on ? { type: "despeckle", params: {} } : null,
                ),
              )
            }
          >
            혼자 있는 픽셀 없애기 (눈의 빛처럼 한 픽셀짜리 그림도 사라집니다)
          </CheckBox>
          <CheckBox
            checked={outline !== undefined}
            onChange={(on) =>
              update(withOutline(recipe, on ? { color: null } : null))
            }
          >
            외곽선 두르기
          </CheckBox>
          {outline?.type === "outline" && (
            <div className="flex flex-wrap items-center gap-3">
              <CheckBox
                checked={outline.params.color === null}
                onChange={(on) =>
                  update(withOutline(recipe, { color: on ? null : [0, 0, 0] }))
                }
              >
                가장 어두운 색으로
              </CheckBox>
              {outline.params.color && (
                <label className="flex items-center gap-2">
                  외곽선 색
                  <input
                    type="color"
                    value={toHex(outline.params.color)}
                    onChange={(e) =>
                      update(
                        withOutline(recipe, { color: fromHex(e.target.value) }),
                      )
                    }
                  />
                </label>
              )}
            </div>
          )}
          {sheet.data && (
            <CheckBox
              checked={stabilize !== undefined}
              onChange={(on) =>
                update(
                  withStep(
                    recipe,
                    "stabilize",
                    on ? { type: "stabilize", params: { tolerance: 4 } } : null,
                  ),
                )
              }
            >
              프레임 사이의 깜빡임 줄이기
            </CheckBox>
          )}
          {stabilize?.type === "stabilize" && (
            <TextField
              label="깜빡임으로 볼 색 차이 (1~20)"
              type="number"
              value={String(stabilize.params.tolerance)}
              onChange={(s) =>
                change("stabilize", { tolerance: within(s, 1, 20) })
              }
            />
          )}
        </div>
      </details>
    </section>
  );
}

const Viewer = lazy(() => import("./viewer"));

/** 3D 모델의 모양, 보이는 대로 그림으로 만드는 칸, 파일에 적힌 정보. */
function ModelView(props: {
  project: Project;
  revision: Revision;
  model: ModelInfo;
  places: Place[];
  onMade: (assetId: string) => void;
}) {
  const [clip, setClip] = useState(props.model.clips.length ? 0 : null);
  return (
    <>
      {drawable(props.revision) ? (
        <Suspense>
          <Viewer
            revision={props.revision}
            places={props.places}
            clip={clip}
            onClip={setClip}
          />
        </Suspense>
      ) : (
        <p className="panel">
          OBJ와 FBX는 100MB까지만 모양을 보여 줍니다. 정보와 검사 결과는 아래와
          오른쪽에 있습니다.
        </p>
      )}
      <RenderPanel
        project={props.project}
        revision={props.revision}
        model={props.model}
        clip={clip}
        onMade={props.onMade}
      />
      <section className="panel space-y-2">
        <h2>{props.revision.file_name}</h2>
        <dl className="grid grid-cols-[6rem_minmax(0,1fr)] gap-y-1 select-text">
          {modelFacts(props.model).map(([name, value]) => (
            <Fragment key={name}>
              <dt className="text-soft">{name}</dt>
              <dd className="break-words">{value}</dd>
            </Fragment>
          ))}
        </dl>
        <p className="text-soft">
          {props.revision.format.toUpperCase()}, {fileSize(props.revision.size)}
        </p>
      </section>
    </>
  );
}
