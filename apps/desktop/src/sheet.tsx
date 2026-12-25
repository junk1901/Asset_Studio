// 스프라이트 시트 묶기와 나누기.
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import type { AssetRow } from "./bindings/AssetRow";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import { useAction, useItems } from "./data";
import { ipc } from "./ipc";
import { cellGuess, gridSize, parseRows, squareColumns } from "./logic";
import { Choice, Dialog, ErrorBox, Labeled, TextField } from "./ui";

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

/** 시트에 든 프레임과 구간. 시트가 아니면 나누는 버튼만 보인다. */
export function SheetPanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision, onSaved } = props;
  const [cutting, setCutting] = useState(false);
  const sheet = useQuery({
    queryKey: ["sheet", revision.id],
    queryFn: () => ipc.sheetInfo(revision.id),
  });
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
      ) : (
        <p>그림 한 장입니다. 시트라면 프레임으로 나눌 수 있습니다.</p>
      )}
      <ErrorBox error={sheet.error} />
      <button type="button" className="btn" onClick={() => setCutting(true)}>
        {meta ? "다시 나누기" : "프레임으로 나누기"}
      </button>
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
  const [jobId, setJobId] = useState<string | null>(null);
  const { busy, error, run } = useAction();
  const item = useItems(jobId).data?.[0];
  const saved =
    item?.state === "succeeded" && item.output?.kind === "revision"
      ? item.output.revision_id
      : null;
  useEffect(() => {
    if (saved) onSaved(saved);
  }, [saved, onSaved]);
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
  const working =
    busy || (jobId !== null && !saved && item?.state !== "failed");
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
        <ErrorBox
          error={error ?? (item?.state === "failed" ? item.error : null)}
        />
        <button
          type="button"
          className="btn btn-go"
          disabled={working || problem !== null}
          onClick={() =>
            run(async () => {
              if (typeof rows === "string") return;
              setJobId(
                await ipc.sheetSplit(props.project.id, revision.id, {
                  ...spec,
                  rows,
                }),
              );
            })
          }
        >
          나누기
        </button>
      </div>
    </Dialog>
  );
}
