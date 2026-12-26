// 스프라이트 시트 묶기와 나누기.
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { AssetRow } from "./bindings/AssetRow";
import type { Project } from "./bindings/Project";
import type { RenderLook } from "./bindings/RenderLook";
import type { Revision } from "./bindings/Revision";
import type { SheetMeta } from "./bindings/SheetMeta";
import { useAction, useRevisionJob } from "./data";
import { ipc, thumbUrl } from "./ipc";
import {
  cellGuess,
  enlarge,
  gridSize,
  parseRows,
  sequenceNotes,
  squareColumns,
  tagNames,
} from "./logic";
import {
  Choice,
  Dialog,
  ErrorBox,
  Labeled,
  StageChips,
  TextField,
  useSize,
} from "./ui";

const count = (s: string) => Math.max(0, Math.trunc(Number(s)) || 0);

/** 고른 그림을 시트 한 장으로 묶는다. */
export function PackDialog(props: {
  project: Project;
  rows: AssetRow[];
  onClose: () => void;
  onStarted: () => void;
}) {
  const { project, rows } = props;
  const [name, setName] = useState("");
  const [layout, setLayout] = useState<"grid" | "tight">("grid");
  const [columns, setColumns] = useState(squareColumns(rows.length));
  const [margin, setMargin] = useState(0);
  const [spacing, setSpacing] = useState(0);
  const [extrude, setExtrude] = useState(0);
  const [side, setSide] = useState("2048");
  const [duration, setDuration] = useState(100);
  const { busy, error, run } = useAction();
  const number = (label: string, value: number, set: (n: number) => void) => (
    <TextField
      label={label}
      type="number"
      value={String(value)}
      onChange={(s) => set(count(s))}
    />
  );
  const notes = sequenceNotes(rows);
  const start = () =>
    run(async () => {
      await ipc.sheetPack(
        project.id,
        // 목록은 최신순이므로 고른 순서가 아니라 이름순으로 놓는다.
        rows
          .toSorted((a, b) =>
            a.name.localeCompare(b.name, "ko", { numeric: true }),
          )
          .map((r) => r.revision_id),
        name,
        {
          columns: layout === "grid" ? columns : null,
          margin,
          spacing,
          extrude,
          max_side: Number(side),
          duration_ms: duration,
        },
      );
      props.onStarted();
    });
  return (
    <Dialog title="시트로 묶기" onClose={props.onClose}>
      <div className="space-y-4">
        <p>
          그림 {rows.length}개의 최신 결과를 이름순으로 놓아 새 에셋을 만듭니다.
        </p>
        {notes.map((n) => (
          <p key={n} className="text-bad">
            {n}
          </p>
        ))}
        <TextField label="새 에셋 이름" value={name} onChange={setName} />
        <Choice
          label="놓는 방법"
          value={layout}
          options={{
            grid: "같은 크기의 칸 (애니메이션)",
            tight: "투명한 곳을 자르고 빈틈없이 (아이콘·소품)",
          }}
          onChange={setLayout}
        />
        <div className="grid grid-cols-2 gap-3">
          {layout === "grid" && number("한 줄의 칸 수", columns, setColumns)}
          <Choice
            label="시트 한 변의 최대 크기"
            value={side}
            options={Object.fromEntries(
              [512, 1024, 2048, 4096, 8192].map((n) => [n, `${n}픽셀`]),
            )}
            onChange={setSide}
          />
          {number("한 장을 보여 줄 시간(밀리초)", duration, setDuration)}
          {number("둘레 여백", margin, setMargin)}
          {number("그림 사이 간격", spacing, setSpacing)}
          {number("가장자리 색 늘리기", extrude, setExtrude)}
        </div>
        <p className="text-soft">
          게임에서 옆 그림의 색이 비치면 가장자리 색을 1픽셀 늘려 보세요.
        </p>
        <ErrorBox error={error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || !name.trim()}
          onClick={start}
        >
          시트 만들기
        </button>
      </div>
    </Dialog>
  );
}

export const useSheet = (revisionId: string | null) =>
  useQuery({
    queryKey: ["sheet", revisionId],
    queryFn: () => ipc.sheetInfo(revisionId ?? ""),
    enabled: revisionId !== null,
  });

/** 시트에 든 프레임과 구간. 시트가 아니면 나누는 버튼만 보인다. */
export function SheetPanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision, onSaved } = props;
  const [cutting, setCutting] = useState(false);
  const sheet = useSheet(revision.id);
  const unfold = useRevisionJob(onSaved);
  const meta = sheet.data;
  const first = meta?.frames[0];
  return (
    <section className="panel space-y-2">
      <h2>프레임</h2>
      {meta && first ? (
        <>
          <p>
            {meta.frames.length}개
            {meta.frames.every(
              (f) => f.width === first.width && f.height === first.height,
            ) && `, 한 프레임 ${first.width} × ${first.height}`}
          </p>
          <ul>
            {meta.tags.map((t) => (
              <li key={`${t.name}${t.from}`}>
                {t.name}: {t.from + 1}~{t.to + 1}번
              </li>
            ))}
          </ul>
        </>
      ) : revision.animated ? (
        <>
          <p>움직이는 그림입니다. 펼치지 않으면 첫 장면만 씁니다.</p>
          <ErrorBox error={unfold.error} />
          <button
            type="button"
            className="btn btn-go"
            disabled={unfold.working}
            onClick={() =>
              unfold.start(() => ipc.sheetUnfold(project.id, revision.id))
            }
          >
            모든 프레임 펼치기
          </button>
        </>
      ) : (
        <p>그림 한 장입니다. 시트라면 프레임으로 나눌 수 있습니다.</p>
      )}
      <ErrorBox error={sheet.error} />
      {!revision.animated && (
        <button type="button" className="btn" onClick={() => setCutting(true)}>
          {meta ? "다시 나누기" : "프레임으로 나누기"}
        </button>
      )}
      {cutting && (
        <SplitDialog
          project={project}
          revision={revision}
          onClose={() => setCutting(false)}
          onSaved={(id) => {
            setCutting(false);
            onSaved(id);
          }}
        />
      )}
    </section>
  );
}

/** 앱이 그리지 못하는 ASE 파일을 PC에 깔린 Aseprite로 펼친다. */
export function AsepritePanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision, onSaved } = props;
  const { working, error, start } = useRevisionJob(onSaved);
  return (
    <section className="panel space-y-2">
      <h2>Aseprite</h2>
      <p>타일맵처럼 앱이 읽지 못하는 내용도 Aseprite가 그린 그대로 펼칩니다.</p>
      <ErrorBox error={error} />
      <button
        type="button"
        className="btn"
        disabled={working}
        onClick={() => start(() => ipc.sheetAseprite(project.id, revision.id))}
      >
        Aseprite로 펼치기
      </button>
    </section>
  );
}

/** 모델로 배경을 투명하게 한다. 모델을 받지 않았으면 설정으로 안내한다. */
export function BackgroundPanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision, onSaved } = props;
  const { working, error, start } = useRevisionJob(onSaved);
  const { data } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  });
  const sheet = useSheet(revision.id);
  const ready = data?.background.every((f) => f.ready) ?? false;
  // 시트는 나누기 전의 그림에서 지운다.
  if (sheet.data !== null) return null;
  return (
    <section className="panel space-y-2">
      <h2>배경 제거</h2>
      <p>
        {ready
          ? "배경을 투명하게 한 새 결과를 만듭니다. 변환은 그 결과에서 시작합니다."
          : "쓰려면 설정에서 모델을 먼저 받아 주세요."}
      </p>
      <ErrorBox error={error} />
      <button
        type="button"
        className="btn"
        disabled={working || !ready}
        onClick={() =>
          start(() => ipc.backgroundRemove(project.id, [revision.id]))
        }
      >
        배경 지우기
      </button>
    </section>
  );
}

/** 그림 한 장에서 앞뒤를 짐작한 참고 그림을 새 에셋으로 만든다. */
export function DepthPanel(props: {
  project: Project;
  revision: Revision;
  /** 새 에셋을 연다. */
  onMade: (assetId: string) => void;
}) {
  const { project, revision, onMade } = props;
  const { working, error, start } = useRevisionJob((_, asset) => {
    if (asset) onMade(asset);
  });
  const { data } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  });
  const sheet = useSheet(revision.id);
  const ready = data?.depth.every((f) => f.ready) ?? false;
  if (sheet.data !== null) return null;
  const make = (look: RenderLook, name: string) => (
    <button
      type="button"
      className="btn"
      disabled={working || !ready}
      onClick={() =>
        start(() => ipc.depthEstimate(project.id, revision.id, look))
      }
    >
      {name}
    </button>
  );
  return (
    <section className="panel space-y-2">
      <h2>깊이 뽑기</h2>
      <p>
        {!ready
          ? "쓰려면 설정에서 깊이 뽑기에 쓸 AI 모델을 먼저 받아 주세요."
          : working
            ? "AI가 앞뒤를 짐작하고 있습니다. 몇 초 걸립니다."
            : "AI가 가깝고 먼 곳을 짐작해 참고 그림을 새로 만듭니다. 배경을 먼저 지우면 더 잘 나옵니다."}
      </p>
      <ErrorBox error={error} />
      <div className="flex flex-wrap gap-2">
        {make("depth", "깊이 그림 만들기")}
        {make("normal", "표면 방향 그림 만들기")}
      </div>
    </section>
  );
}

/** SVG는 크기가 없는 그림이라, 쓸 크기를 정해 새로 그린다. */
export function VectorPanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision, onSaved } = props;
  const [side, setSide] = useState(1024);
  const draw = useRevisionJob(onSaved);
  return (
    <section className="panel space-y-2">
      <h2>그릴 크기</h2>
      <p>SVG는 키워도 흐려지지 않습니다. 변환하기 전에 크기를 정해 그리세요.</p>
      <TextField
        label="긴 변(픽셀)"
        type="number"
        value={String(side)}
        onChange={(s) => setSide(count(s))}
      />
      <ErrorBox error={draw.error} />
      <button
        type="button"
        className="btn btn-go"
        disabled={draw.working || side < 1}
        onClick={() =>
          draw.start(() => ipc.svgRaster(project.id, revision.id, side))
        }
      >
        이 크기로 그리기
      </button>
    </section>
  );
}

/** 프레임을 정해진 시간대로 보여 준다. 구간을 고르면 그 부분만 되풀이한다. */
export function Player(props: {
  revisionId: string;
  meta: SheetMeta;
  /** 보여 줄 구간의 차례. "all"이면 처음부터 끝까지다. */
  part: string;
  onPart: (part: string) => void;
  /** 위쪽에 함께 두는 단추. */
  children: ReactNode;
}) {
  const { revisionId, meta, part } = props;
  const canvas = useRef<HTMLCanvasElement>(null);
  const whole = useRef<HTMLElement>(null);
  const [pane, room] = useSize<HTMLDivElement>();
  const [full, setFull] = useState(false);
  const [playing, setPlaying] = useState(
    () => !matchMedia("(prefers-reduced-motion: reduce)").matches,
  );
  const [at, setAt] = useState(0);
  const [image, setImage] = useState<HTMLImageElement | null>(null);
  const tag = meta.tags[Number(part)];
  const [from, to] = tag ? [tag.from, tag.to] : [0, meta.frames.length - 1];
  const now = at < from || at > to ? from : at;
  const frame = meta.frames[now];
  useEffect(() => {
    // Esc로 나와도 단추의 글이 맞아야 한다.
    const read = () => setFull(document.fullscreenElement !== null);
    document.addEventListener("fullscreenchange", read);
    return () => document.removeEventListener("fullscreenchange", read);
  }, []);
  useEffect(() => {
    const img = new Image();
    img.onload = () => setImage(img);
    img.src = thumbUrl(revisionId, "full");
  }, [revisionId]);
  useEffect(() => {
    if (!playing || !frame) return;
    const next = () => setAt(now === to ? from : now + 1);
    const timer = setTimeout(next, Math.max(frame.duration_ms, 16));
    return () => clearTimeout(timer);
  }, [playing, frame, now, from, to]);
  useEffect(() => {
    const c = canvas.current?.getContext("2d");
    if (!c || !image || !frame) return;
    const { rect, source } = frame;
    c.clearRect(0, 0, c.canvas.width, c.canvas.height);
    c.drawImage(
      image,
      ...([rect.x, rect.y, rect.w, rect.h] as const),
      ...([source.x, source.y, rect.w, rect.h] as const),
    );
  }, [image, frame]);
  if (!frame) return null;
  const width = Math.max(...meta.frames.map((f) => f.width));
  const height = Math.max(...meta.frames.map((f) => f.height));
  const zoom = enlarge(
    [width, height],
    [room.width, room.height],
    devicePixelRatio,
  );
  return (
    <section
      ref={whole}
      aria-label="움직이는 모습"
      className={`checker flex min-h-0 flex-1 flex-col ${full ? "fixed inset-0 z-50" : "pb-14"}`}
      onKeyDown={(e) => e.key === "Escape" && setFull(false)}
    >
      <div className="flex flex-wrap items-center gap-2 p-3 text-ink">
        <button
          type="button"
          className="btn"
          onClick={() => setPlaying(!playing)}
        >
          {playing ? "멈춤" : "재생"}
        </button>
        {!playing && (
          <button
            type="button"
            className="btn"
            onClick={() => setAt(now === to ? from : now + 1)}
          >
            다음 프레임
          </button>
        )}
        {!playing && (
          <span className="float">
            {now + 1}번, {frame.duration_ms}밀리초
          </span>
        )}
        <div className="ml-auto flex flex-wrap items-center gap-2">
          {meta.tags.length > 0 && (
            <Choice
              inline
              label="구간"
              value={part}
              options={{
                all: "전체",
                ...Object.fromEntries(
                  tagNames(meta.tags.map((t) => t.name)).map((n, i) => [i, n]),
                ),
              }}
              onChange={props.onPart}
            />
          )}
          {!full && props.children}
          <button
            type="button"
            className="btn"
            onClick={() => {
              // WebView2가 전체 화면을 거절할 때가 있다. 그때는 창 안을 채운다.
              setFull(!full);
              if (!full) whole.current?.requestFullscreen().catch(() => {});
              else if (document.fullscreenElement) document.exitFullscreen();
            }}
          >
            {full ? "작게 보기" : "화면 가득 보기"}
          </button>
          <StageChips />
        </div>
      </div>
      <div
        ref={pane}
        className="grid min-h-0 flex-1 place-items-center overflow-hidden"
      >
        <canvas
          ref={canvas}
          width={width}
          height={height}
          className="pixels"
          style={{ width: width * zoom, height: height * zoom }}
          aria-label={`${now + 1}번 프레임`}
        />
      </div>
    </section>
  );
}

function SplitDialog(props: {
  project: Project;
  revision: Revision;
  onClose: () => void;
  onSaved: (revisionId: string) => void;
}) {
  const { revision, onSaved } = props;
  const [w, h] = [revision.width ?? 1, revision.height ?? 1];
  const [spec, setSpec] = useState({
    ...cellGuess(w, h),
    margin: 0,
    spacing: 0,
    duration_ms: 100,
  });
  const [names, setNames] = useState("");
  const { working, error, start } = useRevisionJob(onSaved);
  const grid = gridSize(w, h, spec);
  const rows = parseRows(names);
  const number = (label: string, key: keyof typeof spec) => (
    <TextField
      label={label}
      type="number"
      value={String(spec[key])}
      onChange={(s) => setSpec({ ...spec, [key]: count(s) })}
    />
  );
  const problem =
    grid === null
      ? `${w} × ${h} 그림이 이 칸으로 나누어떨어지지 않습니다.`
      : typeof rows === "string"
        ? rows
        : rows.length > 0 && rows.length !== grid.lines
          ? `시트는 ${grid.lines}줄인데 이름은 ${rows.length}개입니다.`
          : null;
  return (
    <Dialog title="프레임으로 나누기" onClose={props.onClose}>
      <div className="space-y-4">
        <p>
          그림은 그대로 두고 프레임의 자리만 정합니다. 새 결과로 저장됩니다.
        </p>
        <div className="grid grid-cols-2 gap-3">
          {number("칸 너비", "width")}
          {number("칸 높이", "height")}
          {number("둘레 여백", "margin")}
          {number("칸 사이 간격", "spacing")}
          {number("한 프레임을 보여 줄 시간(밀리초)", "duration_ms")}
        </div>
        <Labeled
          label="줄마다 붙일 이름 (선택)"
          hint="한 줄에 하나씩 동작, 방향, 프레임 수를 적습니다. 예: walk S 8. 방향과 프레임 수는 빼도 됩니다."
        >
          <textarea
            className="field"
            rows={4}
            value={names}
            onChange={(e) => setNames(e.target.value)}
          />
        </Labeled>
        <p className={problem ? "text-bad" : ""}>
          {problem ?? `${grid?.columns}칸씩 ${grid?.lines}줄로 나눕니다.`}
        </p>
        <ErrorBox error={error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={working || problem !== null}
          onClick={() => {
            if (typeof rows === "string") return;
            start(() =>
              ipc.sheetSplit(props.project.id, revision.id, { ...spec, rows }),
            );
          }}
        >
          나누기
        </button>
      </div>
    </Dialog>
  );
}
