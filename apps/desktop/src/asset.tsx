import { useQuery } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import {
  Fragment,
  lazy,
  type ReactNode,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { Route, Screen } from "./app";
import type { AppError } from "./bindings/AppError";
import type { AssetDetail } from "./bindings/AssetDetail";
import type { Category } from "./bindings/Category";
import type { Decision } from "./bindings/Decision";
import type { Finding } from "./bindings/Finding";
import type { Fit } from "./bindings/Fit";
import type { PreviewInfo } from "./bindings/PreviewInfo";
import type { Project } from "./bindings/Project";
import type { Recipe } from "./bindings/Recipe";
import type { Revision } from "./bindings/Revision";
import type { SheetMeta } from "./bindings/SheetMeta";
import { Compare, type Shown, type Spot } from "./compare";
import { useAction, useAsset, usePresets, useRevisionJob } from "./data";
import { ipc, previewUrl, thumbUrl } from "./ipc";
import {
  type Ask,
  approvalProblem,
  baseOf,
  CATEGORY,
  deletedText,
  drawable,
  fileSize,
  findingSummary,
  firstAsk,
  isAse,
  isImage,
  isModel,
  isPalette,
  isSound,
  isVideo,
  keepsSize,
  measuredText,
  missingText,
  modelFacts,
  money,
  ORIGIN,
  openErrors,
  placesOf,
  RIGHTS,
  rowStatus,
  SEVERITY,
  STATE,
  suggestDot,
  tagNames,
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
  DepthPanel,
  Player,
  SheetPanel,
  useSheet,
  VectorPanel,
} from "./sheet";
import { OggPanel, SoundView } from "./sound";
import { SourceDialog } from "./source";
import { TagDialog } from "./tags";
import {
  Back,
  Badge,
  CheckBox,
  Choice,
  Dock,
  ErrorBox,
  Labeled,
  More,
  type MoreProps,
  Side,
  Status,
  TextField,
  Thumb,
} from "./ui";
import { TurnPanel, VideoView } from "./video";

const Viewer = lazy(() => import("./viewer"));

type At = Extract<Route, { at: "asset" }>;

export function AssetScreen(
  props: Screen & {
    route: At;
    /** 아래 칸에서 묻는 것이 바뀌었다. 위쪽 순서가 따라간다. */
    onAsk: (ask: Ask) => void;
    /** "정보와 출처"를 열어 두었는가. 다음 에셋에서도 그대로다. */
    info: boolean;
    setInfo: (open: boolean) => void;
    /** 모든 에셋에서 고른 것에서 뺀다. */
    unselect: (id: string) => void;
  },
) {
  const { route, go } = props;
  const id = route.ids[route.index] ?? "";
  const detail = useAsset(id);
  const step = (by: number) => go({ ...route, index: route.index + by });
  const { busy, error, run } = useAction();
  const deleted = detail.data?.deleted ?? false;
  const remove = () =>
    run(async () => {
      await ipc.assetDelete([id], !deleted);
      props.unselect(id);
      if (deleted) return props.notify("에셋을 되살렸습니다");
      // 확인하던 중이면 다음 것으로 넘어간다. 지운 것은 "이전"에도 나오지 않는다.
      const ids = route.ids.filter((other) => other !== id);
      if (route.review && ids.length)
        go({ ...route, ids, index: Math.min(route.index, ids.length - 1) });
      else go({ at: route.review ? "home" : "library" });
      props.notify(deletedText(1), () => ipc.assetDelete([id], false));
    });
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ErrorBox error={error ?? detail.error} />
      {detail.data && (
        <Detail
          {...props}
          detail={detail.data}
          review={route.review}
          busy={busy}
          remove={remove}
          steps={
            route.ids.length > 1 && (
              <div className="flex items-center gap-2">
                <span className="float">
                  {route.review ? "확인 " : ""}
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
            )
          }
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
  r.origin === "original"
    ? "원본"
    : r.recipe?.nodes[0]?.type === "reference_align"
      ? `${r.seq}번 맞춘 그림`
      : `${r.seq}번 결과`;
/** 자세한 설정에서 먼저 할 일이 있는 원본. 펼쳐 두지 않으면 모르고 지나친다. */
const needsMore = (r: Revision | undefined) =>
  r?.origin === "original" &&
  (r.animated || r.format === "svg" || (isAse(r.format) && !isImage(r)));

function Detail(
  props: Screen & {
    detail: AssetDetail;
    onAsk: (ask: Ask) => void;
    info: boolean;
    setInfo: (open: boolean) => void;
    review: boolean;
    busy: boolean;
    /** 에셋을 지우거나, 지운 에셋을 되살린다. */
    remove: () => void;
    steps: ReactNode;
    onDecided: (text: string) => void;
  },
) {
  const { detail, project, go } = props;
  const { row, revisions } = detail;
  const original = revisions.at(-1);
  const [leftId, setLeft] = useState(original?.id);
  const [rightId, setRight] = useState(row.revision_id);
  const [preview, setPreview] = useState<PreviewInfo | null>(null);
  const [spot, setSpot] = useState<Spot | null>(null);
  /** 3D 화면에서 짚어 보는 검사 규칙. */
  const [marked, setMarked] = useState<string | null>(null);
  const [dialog, setDialog] = useState<"source" | "tags" | null>(null);
  const [moreOpen, setMoreOpen] = useState(
    needsMore(revisions.find((r) => r.id === row.revision_id)),
  );
  const { info, setInfo } = props;
  const side = moreOpen ? "more" : info ? "info" : null;
  const setSide = (which: "info" | "more" | null) => {
    setMoreOpen(which === "more");
    setInfo(which === "info");
  };
  /** 아래 칸에서 묻는 것을 사람이 바꿨을 때. */
  const [asked, setAsked] = useState<Ask | null>(null);
  /** 시트를 움직이는 대신 통째로 본다. */
  const [flat, setFlat] = useState(false);
  const right = revisions.find((r) => r.id === rightId) ?? revisions[0];
  const ask = asked ?? (right ? firstAsk(right, props.review) : "make");
  const showPreview = useCallback((next: PreviewInfo | null) => {
    setSpot(null);
    setPreview(next);
  }, []);
  const { onAsk } = props;
  useEffect(() => onAsk(ask), [onAsk, ask]);
  const left = revisions.find(
    (r) => r.id === leftId && r.id !== right?.id && isImage(r),
  );
  const [clip, setClip] = useState(right?.model?.clips.length ? 0 : null);
  const image = right !== undefined && isImage(right);
  const sheet = useSheet(image ? right.id : null).data;
  const [tag, setTag] = useState<string | null>(null);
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
  const diff = useQuery({
    queryKey: ["compare", left?.id, right?.id],
    queryFn: () => ipc.revisionCompare(left?.id ?? "", right?.id ?? ""),
    enabled: Boolean(left && image),
    // 차이 그림은 Rust가 몇 개만 기억하므로 다시 볼 때 새로 만든다.
    staleTime: 0,
    gcTime: 0,
  });
  if (!right || !original) return null;

  const sound = isSound(original.format);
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
    setAsked(null);
    setFlat(false);
    setTag(null);
    setRight(id);
    const model = revisions.find((r) => r.id === id)?.model;
    if (model) setClip(model.clips.length ? 0 : null);
  };
  const measured = measuredText(right.recipe);
  const whole = !preview && right.recipe ? wholeOf(right.recipe) : null;
  const found = preview?.findings ?? findings.data ?? [];
  const moving = image && !preview && sheet && sheet.frames.length > 1;
  // 방향이 여럿이면 하나씩 보여 준다.
  const part = tag ?? (sheet?.tags.length ? "0" : "all");
  const decidable =
    image ||
    (sound && right.format === "ogg") ||
    (right.model !== null && findings.data !== undefined);
  const makeable = (image && !measured) || right.model !== null || sound;
  const FilePanel = right.format === "svg" ? VectorPanel : SheetPanel;
  const toggle = (which: "info" | "more") =>
    setSide(side === which ? null : which);
  const closeSide = () => setSide(null);
  const more = { open: side === "more", toggle: () => toggle("more") };
  const back =
    firstAsk(right, false) === "decide" ? () => setAsked("decide") : undefined;

  const panels = !preview && (
    <>
      {original.model && (
        <NormalizePanel
          key={`fit${original.id}`}
          project={project}
          original={original}
          model={original.model}
          onSaved={pick}
        />
      )}
      {isAse(right.format) && (
        <AsepritePanel
          key={`ase${right.id}`}
          project={project}
          revision={right}
          onSaved={pick}
        />
      )}
      {image && right.format !== "svg" && (
        <BackgroundPanel
          key={`matte${right.id}`}
          project={project}
          revision={right}
          onSaved={pick}
        />
      )}
      {image && right.format !== "svg" && (
        <DepthPanel
          key={`depth${right.id}`}
          project={project}
          revision={right}
          onMade={(id) =>
            go({ at: "asset", ids: [id], index: 0, review: false })
          }
        />
      )}
      {image && (
        <FilePanel
          key={`sheet${right.id}`}
          project={project}
          revision={right}
          onSaved={pick}
        />
      )}
      {decidable && ask === "make" && !back && (
        <section className="panel space-y-2">
          <h2>바꾸지 않고 쓰기</h2>
          <p>이 파일을 그대로 게임에 넣을 때만 고르세요.</p>
          <button
            type="button"
            className="btn"
            onClick={() => {
              setAsked("decide");
              closeSide();
            }}
          >
            그대로 쓸지 정하기
          </button>
        </section>
      )}
    </>
  );
  const view = moving && (
    <button type="button" className="btn" onClick={() => setFlat(!flat)}>
      {flat ? "움직임 보기" : "시트 전체 보기"}
    </button>
  );

  return (
    <div className="work">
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
      <div className="view stage">
        {moving && !flat ? (
          <Player
            key={right.id}
            revisionId={right.id}
            meta={sheet}
            part={part}
            onPart={setTag}
          >
            {view}
          </Player>
        ) : image ? (
          <Compare
            left={preview ? shown(base) : left ? shown(left) : null}
            right={rightShown}
            diff={preview ? undefined : diff.data}
            anchor={fits ? spec.anchor : null}
            dot={whole?.dot ?? (fits ? spec.pixel_size : 1)}
            spot={spot}
          >
            {view}
          </Compare>
        ) : right.model && drawable(right) ? (
          <Suspense>
            <Viewer
              key={right.id}
              revision={right}
              places={placesOf(found.find((f) => f.rule_id === marked))}
              clip={clip}
              onClip={setClip}
            />
          </Suspense>
        ) : (
          <div className="m-auto w-full max-w-xl p-6 pb-20">
            {sound ? (
              <SoundView revision={right} />
            ) : isVideo(right.format) ? (
              <VideoView revision={right} />
            ) : (
              <p className="text-center">
                {right.model
                  ? "OBJ와 FBX는 100MB까지만 모양을 보여 줍니다. 정보와 검사 결과는 “정보와 출처”에 있습니다."
                  : isPalette(right.format)
                    ? "팔레트입니다. 프로젝트 규격에서 골라 쓸 수 있습니다."
                    : isModel(right.format)
                      ? "읽은 정보가 없습니다. 원본을 다시 가져오면 정보를 읽거나 읽지 못한 까닭을 알려 줍니다."
                      : "이 형식은 아직 그림으로 볼 수 없어 원본만 보관합니다."}
              </p>
            )}
          </div>
        )}
        <div className="pointer-events-none absolute inset-x-3 bottom-3 flex items-end justify-between gap-3 text-ink *:pointer-events-auto">
          <div className="float flex min-w-0 items-center gap-3">
            <button
              type="button"
              className="flex items-center gap-1 hover:text-ink"
              onClick={() => go({ at: "library" })}
            >
              <ArrowLeft size={16} aria-hidden />
              목록
            </button>
            <h1 className="truncate text-base text-ink">{row.name}</h1>
            <Badge row={row} />
            <button
              type="button"
              className="link shrink-0"
              aria-expanded={side === "info"}
              onClick={() => toggle("info")}
            >
              정보와 출처
            </button>
          </div>
          {props.steps}
        </div>
      </div>
      {side === "info" && (
        <Side title="정보와 출처" onClose={closeSide}>
          <Info
            {...props}
            revision={right}
            original={original}
            edit={setDialog}
          >
            {measured && <p className="py-4">{measured}</p>}
            {(image || right.model || found.length > 0) && (
              <Findings
                findings={found}
                busy={right.model !== null && findings.isPending}
                error={findings.error}
                original={image && !preview && right.origin === "original"}
                onSpot={(at) => {
                  setFlat(true);
                  setSpot(at);
                }}
                marked={marked}
                onMark={setMarked}
              />
            )}
          </Info>
        </Side>
      )}
      {detail.deleted ? (
        <Dock
          title="지운 에셋입니다."
          about="되살리면 목록에 다시 나옵니다."
          actions={
            <button
              type="button"
              className="btn btn-go btn-big"
              disabled={props.busy}
              onClick={props.remove}
            >
              되살리기
            </button>
          }
        />
      ) : decidable && findings.isPending ? (
        <Dock title="검사하고 있습니다" />
      ) : decidable && ask === "decide" ? (
        <Decide
          key={`${right.id}${right.state}`}
          project={project}
          revision={right}
          findings={findings.data ?? []}
          unchecked={image && right.origin === "original"}
          noun={image ? "그림" : sound ? "소리" : "모델"}
          onDecided={props.onDecided}
          onInfo={() => setSide("info")}
          onExport={() => go({ at: "export", revisionIds: [right.id] })}
          onMake={
            makeable && original.format !== "ogg"
              ? () => setAsked("make")
              : undefined
          }
          more={image && !makeable ? more : undefined}
        >
          {moving && sheet.tags.length > 1 && (
            <Parts
              revision={right}
              meta={sheet}
              part={flat ? null : part}
              onPart={(next) => {
                setFlat(false);
                setTag(next);
              }}
            />
          )}
        </Decide>
      ) : image && makeable ? (
        <Settings
          key={`settings ${right.id}`}
          project={project}
          category={row.category}
          base={base}
          from={right.id === base.id ? null : right.recipe}
          previewing={preview !== null}
          onPreview={showPreview}
          onSaved={pick}
          more={more}
          back={back}
        >
          {panels}
        </Settings>
      ) : right.model ? (
        <RenderPanel
          key={right.id}
          project={project}
          revision={right}
          model={right.model}
          clip={clip}
          onMade={(id) =>
            go({ at: "asset", ids: [id], index: 0, review: false })
          }
          onSettings={() => go({ at: "settings" })}
          more={more}
          back={back}
        >
          {panels}
        </RenderPanel>
      ) : sound && original.format !== "ogg" ? (
        <OggPanel
          key={`ogg${original.id}`}
          project={project}
          original={original}
          onSaved={pick}
          back={back}
        />
      ) : isVideo(right.format) ? (
        <TurnPanel
          key={right.id}
          project={project}
          revision={right}
          onMade={() => {
            go({ at: "sets" });
            props.notify("고른 그림을 방향별로 묶었습니다");
          }}
        />
      ) : (
        <Dock
          title="보관만 하는 파일입니다"
          about="원본 파일은 언제든 그대로 남아 있습니다."
          actions={isAse(right.format) && <More {...more} />}
        />
      )}
      {side === "more" &&
        (ask === "decide" || !(image || right.model)) &&
        !detail.deleted && (
          <Side title="자세한 설정" onClose={closeSide}>
            {panels}
          </Side>
        )}
      {dialog === "tags" && (
        <TagDialog
          rows={[row]}
          onClose={() => setDialog(null)}
          onSaved={() => setDialog(null)}
        />
      )}
      {dialog === "source" && (
        <SourceDialog
          assetIds={[row.id]}
          onClose={() => setDialog(null)}
          onSaved={(text) => {
            setDialog(null);
            props.notify(text);
          }}
        />
      )}
    </div>
  );
}

/** 이 에셋이 무엇이고 어디에서 왔는지. */
function Info(
  props: Pick<Screen, "go"> & {
    detail: AssetDetail;
    revision: Revision;
    original: Revision;
    busy: boolean;
    remove: () => void;
    edit: (what: "source" | "tags") => void;
    children: ReactNode;
  },
) {
  const { detail, revision, original } = props;
  const rights = useQuery({
    queryKey: ["rights", revision.id],
    queryFn: () => ipc.rightsGet(revision.id),
  });
  return (
    <>
      <p className="border-b border-line py-3 text-soft">
        {CATEGORY[detail.row.category]}, {rowStatus(detail.row)}
      </p>
      {props.children}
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
                ? `서비스가 알려 주지 않음 (허락한 금액 ${money(detail.generated.approved_micros)})`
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
            <ul className="text-warn">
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
          onClick={() => props.edit("source")}
        >
          출처 고치기
        </button>
      </section>
      {revision.model && (
        <section className="panel space-y-2">
          <h2>모델 정보</h2>
          <dl className="grid grid-cols-[5.5rem_minmax(0,1fr)] gap-y-1 select-text">
            {modelFacts(revision.model).map(([name, value]) => (
              <Fragment key={name}>
                <dt className="text-soft">{name}</dt>
                <dd className="break-words">{value}</dd>
              </Fragment>
            ))}
          </dl>
          <p className="text-soft">
            {revision.format.toUpperCase()}, {fileSize(revision.size)}
          </p>
        </section>
      )}
      <section className="panel space-y-2">
        <h2>태그</h2>
        <p>{detail.row.tags.join(", ") || "붙인 태그가 없습니다."}</p>
        <button
          type="button"
          className="btn"
          onClick={() => props.edit("tags")}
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
          <div className="text-warn">
            <p>빠진 파일이 있습니다. 폴더째 다시 가져오면 함께 들어옵니다.</p>
            <ul className="select-text break-all">
              {detail.missing_files.map((name) => (
                <li key={name}>{name}</li>
              ))}
            </ul>
          </div>
        )}
      </section>
      {!detail.deleted && (
        <section className="panel">
          <button
            type="button"
            className="btn"
            disabled={props.busy}
            onClick={props.remove}
          >
            에셋 지우기
          </button>
        </section>
      )}
    </>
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
    <section
      aria-label="만든 결과"
      className="flex w-38 flex-col gap-2 overflow-y-auto border-r border-line bg-panel p-3 [grid-area:strip]"
    >
      {oldestFirst.map((r) => (
        <button
          key={r.id}
          type="button"
          aria-pressed={r.id === props.right}
          className="tile shrink-0 overflow-hidden text-left"
          onClick={() => props.setRight(r.id)}
        >
          <Thumb revisionId={r.id} file={r} size={128} wide />
          <span className="block px-2 pt-1">{revisionName(r)}</span>
          <span className="block px-2 pb-1.5 text-xs text-soft">
            {(r.origin !== "original" || r.state !== "draft") && (
              <Status state={r.state}>{STATE[r.state]}</Status>
            )}
          </span>
        </button>
      ))}
      {oldestFirst.some(isImage) && (
        <Choice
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
          className="btn px-2"
          disabled={busy || used}
          onClick={() => remove(target)}
        >
          {revisionName(target)} 지우기
        </button>
      )}
      {target && used && (
        <p className="text-xs text-soft">
          이것으로 만든 결과를 먼저 지워야 지울 수 있습니다.
        </p>
      )}
      <ErrorBox error={error} />
    </section>
  );
}

/** 시트의 방향이나 동작을 작은 그림으로 고른다. */
function Parts(props: {
  revision: Revision;
  meta: SheetMeta;
  part: string | null;
  onPart: (part: string) => void;
}) {
  const { revision, meta } = props;
  const names = tagNames(meta.tags.map((t) => t.name));
  return (
    <div className="flex gap-2 overflow-x-auto">
      {meta.tags.map((t, i) => {
        const rect = meta.frames[t.from]?.rect;
        return (
          <button
            key={`${t.name}${t.from}`}
            type="button"
            title={t.name}
            aria-pressed={props.part === String(i)}
            className="tile grid min-w-20 flex-1 justify-items-center gap-1 px-2 py-1.5 text-soft aria-pressed:text-ink"
            onClick={() => props.onPart(String(i))}
          >
            {rect && (
              <svg
                viewBox={`${rect.x} ${rect.y} ${rect.w} ${rect.h}`}
                className="pixels size-12"
                aria-hidden
              >
                <image
                  href={thumbUrl(revision.id, "full")}
                  width={revision.width ?? 1}
                  height={revision.height ?? 1}
                />
              </svg>
            )}
            <span className="text-xs whitespace-nowrap">{names[i]}</span>
          </button>
        );
      })}
    </div>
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
  /** 원본 그림은 쓰기로 할 때 처음 검사한다. */
  unchecked: boolean;
  noun: "그림" | "소리" | "모델";
  onDecided: (text: string) => void;
  onInfo: () => void;
  onExport: () => void;
  /** 만드는 칸으로 간다. 더 만들 것이 없으면 없다. */
  onMake: (() => void) | undefined;
  more: MoreProps | undefined;
  children?: ReactNode;
}) {
  const { revision, findings, noun } = props;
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
  const object = `${noun}${noun === "소리" ? "를" : "을"}`;
  const reason = (
    <Labeled label={errors.length ? "사유" : "메모"}>
      <textarea
        className="field"
        rows={1}
        value={note}
        onChange={(e) => setNote(e.target.value)}
      />
    </Labeled>
  );
  return (
    <Dock
      title={
        approved
          ? `이 ${object} 쓰기로 했습니다`
          : revision.state === "rejected"
            ? `쓰지 않기로 한 ${noun}입니다`
            : revision.state === "superseded"
              ? `전에 쓰던 ${noun}입니다`
              : `이 ${object} 쓸까요?`
      }
      about={
        <>
          <p
            className={
              errors.length
                ? "text-bad"
                : props.unchecked && !approved
                  ? "text-soft"
                  : "text-good"
            }
          >
            {findings.length
              ? findingSummary(findings)
              : approved
                ? "이제 내보낼 수 있습니다."
                : props.unchecked
                  ? "규격에 맞는지는 “이 그림 쓰기”를 누르면 검사합니다."
                  : "바로 쓸 수 있습니다. 걸린 것이 없습니다."}
          </p>
          {findings.length > 0 && (
            <button type="button" className="link" onClick={props.onInfo}>
              자세히 보기
            </button>
          )}
        </>
      }
      actions={
        <>
          {approved ? (
            <button
              type="button"
              className="btn btn-go btn-big"
              onClick={props.onExport}
            >
              폴더로 내보내기
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-go btn-big"
              disabled={busy || problem !== null}
              onClick={() => decide("approved", "쓰기로 했습니다")}
            >
              이 {noun} 쓰기
            </button>
          )}
          <div className="flex justify-center">
            {approved && (
              <button
                type="button"
                className="btn btn-bare"
                disabled={busy}
                onClick={() => decide("revoked", "쓰기로 한 것을 취소했습니다")}
              >
                쓰기 취소
              </button>
            )}
            {(revision.state === "in_review" || revision.state === "draft") && (
              <button
                type="button"
                className="btn btn-bare"
                disabled={busy}
                onClick={() => decide("rejected", "쓰지 않기로 했습니다")}
              >
                쓰지 않기
              </button>
            )}
            {props.onMake && (
              <button
                type="button"
                className="btn btn-bare"
                onClick={props.onMake}
              >
                {noun === "모델" ? "그림 만들기" : "고치기"}
              </button>
            )}
            {props.more && <More {...props.more} />}
          </div>
        </>
      }
    >
      <ErrorBox error={error} />
      {props.children}
      {!approved && errors.length > 0 && (
        <div className="grid grid-cols-2 items-start gap-4">
          <div className="space-y-1">
            {errors.map((f) => (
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
            {problem && <p className="text-soft">{problem}.</p>}
          </div>
          {reason}
        </div>
      )}
      {!approved && errors.length === 0 && (
        <details>
          <summary className="text-soft">메모 남기기</summary>
          {reason}
        </details>
      )}
    </Dock>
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
  previewing: boolean;
  onPreview: (preview: PreviewInfo | null) => void;
  onSaved: (revisionId: string) => void;
  more: MoreProps;
  back: (() => void) | undefined;
  /** 자세한 설정에 함께 두는 칸. */
  children: ReactNode;
}) {
  const { project, base, onSaved, onPreview } = props;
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
  const { error, run } = useAction();
  const job = useRevisionJob(onSaved);
  const turn = useRef(0);
  /** 미리보기를 만든다. 그사이 설정을 또 바꿨으면 늦게 온 것은 버린다. */
  const look = (r: Recipe) => {
    const mine = ++turn.current;
    run(async () => {
      const made = await ipc.pipelinePreview(base.id, r);
      if (mine === turn.current) onPreview(made);
    });
  };
  // 저장하지 않은 미리보기를 보면서 저장된 그림을 승인하지 않게, 이 칸을 떠나면 늦게 오는 것까지 버린다.
  // 승인 칸이 한 순간도 미리보기와 함께 보이지 않게, 화면을 그리기 전에 버린다.
  useLayoutEffect(
    () => () => {
      turn.current++;
      onPreview(null);
    },
    [onPreview],
  );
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
      <>
        <Dock
          title="도트 그림으로 바꿀까요?"
          about="먼저 만들 그림의 크기와 보는 방향을 정합니다. 한 번만 정하면 됩니다."
          actions={
            <button
              type="button"
              className="btn btn-go btn-big"
              onClick={() => setChoosing(true)}
            >
              규격 정하기
            </button>
          }
        />
        {choosing && (
          <PresetDialog project={project} onClose={() => setChoosing(false)} />
        )}
      </>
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
    setEdited(next);
    if (props.previewing) look(next);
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
  const kept = wholeOf(recipe);
  const { canvas } = spec;
  return (
    <>
      <Dock
        title={
          props.previewing ? "이대로 만들까요?" : "도트 그림으로 바꿀까요?"
        }
        about={
          base.recipe
            ? `${base.recipe.nodes[0]?.type === "svg_raster" ? "SVG를 그린 그림" : base.recipe.nodes[0]?.type === "background_remove" ? "배경을 지운 그림" : "프레임으로 나눈 시트"}에서 바꿉니다.`
            : "원본은 그대로 두고 새 결과를 만듭니다."
        }
        actions={
          <>
            <button
              type="button"
              className="btn btn-go btn-big"
              disabled={job.working}
              onClick={() =>
                job.start(() => ipc.pipelineRun(project.id, [base.id], recipe))
              }
            >
              {job.working ? "만드는 중" : "도트 그림 만들기"}
            </button>
            <div className="flex justify-center">
              <More {...props.more} />
              <Back back={props.back} />
            </div>
          </>
        }
      >
        <div className="flex flex-wrap items-start gap-x-3 gap-y-2 *:min-w-34 *:flex-1">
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
                start.data &&
                update(to === "whole" ? whole(recipe) : start.data)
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
          <button
            type="button"
            className="btn mt-6 max-w-32 min-w-28! px-2"
            aria-pressed={props.previewing}
            disabled={job.working}
            onClick={() => (props.previewing ? onPreview(null) : look(recipe))}
          >
            {props.previewing ? "미리보기 끄기" : "미리보기"}
          </button>
        </div>
        <ErrorBox error={error ?? job.error} />
      </Dock>
      {props.more.open && (
        <Side title="자세한 설정" onClose={props.more.toggle}>
          <section className="panel space-y-3">
            <h2>도트로 바꾸는 방법</h2>
            <div className="space-y-3">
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
                      setSnap({
                        cell: s.trim() === "" ? null : Number(s) || 0,
                      });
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
                onChange={(s) =>
                  change("palette", { dither: within(s, 1, 100) })
                }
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
                    update(
                      withOutline(recipe, { color: on ? null : [0, 0, 0] }),
                    )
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
                          withOutline(recipe, {
                            color: fromHex(e.target.value),
                          }),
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
                      on
                        ? { type: "stabilize", params: { tolerance: 4 } }
                        : null,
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
          </section>
          {props.children}
        </Side>
      )}
    </>
  );
}
