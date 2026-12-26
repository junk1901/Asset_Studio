// 같은 대상을 여러 방향에서 본 그림을 묶는다.
import { useState } from "react";
import type { Screen } from "./app";
import type { AssetRow } from "./bindings/AssetRow";
import type { Direction } from "./bindings/Direction";
import type { Project } from "./bindings/Project";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import { useAction, useRevisionJob, useSetCheck, useSets } from "./data";
import { ipc } from "./ipc";
import {
  azimuthOf,
  type Placed,
  placeAll,
  placeNote,
  SIDE,
  setNotes,
  sideAt,
} from "./logic";
import { Choice, Dialog, ErrorBox, TextField, Thumb } from "./ui";

/** 흔히 쓰는 네 방향이 먼저다. */
const SIDES = ["S", "W", "N", "E", "SW", "SE", "NW", "NE"] as Direction[];

/** 그림마다 방향을 정한다. `set`을 주면 그 묶음을 고치고, 아니면 어디에 넣을지 고른다. */
export function SetDialog(props: {
  project: Project;
  rows: AssetRow[];
  set?: ReferenceSet;
  onClose: () => void;
  onSaved: (text: string) => void;
}) {
  const { project, rows } = props;
  const sets = useSets(project.id).data ?? [];
  const [set, setSet] = useState(props.set);
  const [name, setName] = useState(props.set?.name ?? rows[0]?.name ?? "");
  const [placed, setPlaced] = useState(() =>
    placeAll(props.set?.views ?? [], rows),
  );
  const { busy, error, run } = useAction();
  const note = placeNote(placed);
  const move = (id: string, side: Placed["side"]) =>
    setPlaced(placed.map((p) => (p.asset_id === id ? { ...p, side } : p)));
  const save = () =>
    run(async () => {
      const places = placed.flatMap(({ side, revision_id }) =>
        side && side !== "-"
          ? [{ azimuth_deg: azimuthOf(side), revision_id }]
          : [],
      );
      await ipc.referenceSave(set?.id ?? null, project.id, name, places);
      props.onSaved(`"${name.trim()}"에 그림 ${places.length}개를 묶었습니다`);
    });
  return (
    <Dialog
      title={props.set ? "묶음 고치기" : "방향별로 묶기"}
      onClose={props.onClose}
    >
      <div className="space-y-4">
        {!props.set && sets.length > 0 && (
          <Choice
            label="어디에 넣을까요?"
            value={set?.id ?? ""}
            options={{
              "": "새 묶음",
              ...Object.fromEntries(sets.map((s) => [s.id, s.name])),
            }}
            onChange={(id) => {
              const next = sets.find((s) => s.id === id);
              setSet(next);
              setName(next?.name ?? rows[0]?.name ?? "");
              setPlaced(placeAll(next?.views ?? [], rows));
            }}
          />
        )}
        <TextField label="묶음 이름" value={name} onChange={setName} />
        <p className="text-soft">
          어느 쪽에서 본 그림인지 고르세요. 옆모습은 얼굴이 화면 왼쪽을 향하면
          왼쪽, 오른쪽을 향하면 오른쪽입니다.
        </p>
        <ul className="space-y-3">
          {placed.map((p) => (
            <li key={p.asset_id} className="flex items-center gap-3">
              <span className="w-20 shrink-0 overflow-hidden rounded-md">
                <Thumb revisionId={p.revision_id} file={p} size={128} />
              </span>
              <span className="min-w-0 flex-1">
                <Choice
                  label={p.name}
                  value={p.side}
                  options={
                    Object.fromEntries([
                      ...(p.side ? [] : [["", "방향 고르기"]]),
                      ...SIDES.map((s) => [s, SIDE[s]]),
                      ["-", "넣지 않기"],
                    ]) as Record<Placed["side"], string>
                  }
                  onChange={(side) => move(p.asset_id, side)}
                />
              </span>
            </li>
          ))}
        </ul>
        {note && <p className="text-warn">{note}</p>}
        <ErrorBox error={error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || note !== null || !name.trim()}
          onClick={save}
        >
          {set ? "묶음 저장" : "묶음 만들기"}
        </button>
      </div>
    </Dialog>
  );
}

export function SetsScreen({ project, go, notify }: Screen) {
  const sets = useSets(project.id);
  const [editing, setEditing] = useState<ReferenceSet | null>(null);
  const { busy, error, run } = useAction();
  const remove = (set: ReferenceSet) =>
    run(async () => {
      await ipc.referenceDelete(set.id, true);
      notify(`"${set.name}" 묶음을 지웠습니다. 그림은 그대로 있습니다`, () =>
        ipc.referenceDelete(set.id, false),
      );
    });
  const choose = (
    <button
      type="button"
      className="btn"
      onClick={() => go({ at: "library", only: {} })}
    >
      그림 고르러 가기
    </button>
  );
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h1>방향별 묶음</h1>
        <p className="flex-1 text-soft">
          같은 캐릭터나 물건을 앞, 옆, 뒤에서 본 그림을 모아 둡니다. 나중에 3D
          모델을 만들 때 씁니다.
        </p>
        {sets.data?.length ? choose : null}
      </div>
      <ErrorBox error={error ?? sets.error} />
      {sets.data?.length === 0 && (
        <div className="grid place-items-center gap-3 py-20 text-center">
          <p>
            아직 묶음이 없습니다. 모든 에셋에서 그림을 고르고 "방향별로 묶기"를
            누르세요.
          </p>
          {choose}
        </div>
      )}
      {sets.data?.map((set) => (
        <section key={set.id} className="panel space-y-3" aria-label={set.name}>
          <div className="flex items-center gap-2">
            <h2 className="min-w-0 flex-1 truncate text-base">{set.name}</h2>
            <button
              type="button"
              className="btn"
              onClick={() => setEditing(set)}
            >
              고치기
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => remove(set)}
            >
              지우기
            </button>
          </div>
          <Align set={set} />
          {ready(set) ? (
            <Checked set={set} go={go} />
          ) : (
            <Views set={set} go={go} />
          )}
        </section>
      ))}
      {editing && (
        <SetDialog
          project={project}
          rows={[]}
          set={editing}
          onClose={() => setEditing(null)}
          onSaved={(text) => {
            setEditing(null);
            notify(text);
          }}
        />
      )}
    </div>
  );
}

const nothing = () => {};
const ready = (set: ReferenceSet) =>
  set.views.length > 0 && set.views.every((v) => v.aligned);

/** 맞춘 그림에서 살펴볼 곳을 알려 주고, 그림마다 점수를 붙인다. */
function Checked({ set, go }: { set: ReferenceSet; go: Screen["go"] }) {
  const { data, error } = useSetCheck(set);
  const notes = setNotes(data?.findings ?? []);
  const sides = set.views.some((v) => v.azimuth_deg % 180 !== 0);
  return (
    <>
      <div aria-live="polite" className="space-y-1">
        {!data && !error && <p>어긋난 곳이 있는지 보고 있습니다.</p>}
        <ErrorBox error={error} />
        {notes.length > 0 && (
          <>
            <h3 className="font-semibold text-warn">
              살펴볼 곳 {notes.length}가지
            </h3>
            <ul className="list-disc space-y-1 pl-5">
              {notes.map((n) => (
                <li key={n.sides.join() + n.message}>
                  <b>{n.sides.join(", ")}</b>: {n.message}
                </li>
              ))}
            </ul>
          </>
        )}
        {data && notes.length === 0 && (
          <p className="text-good">
            {set.views.length > 1
              ? "어긋난 곳을 찾지 못했습니다."
              : "그림에 문제가 없습니다. 다른 방향을 더하면 서로 맞는지도 봅니다."}
          </p>
        )}
        {data && sides && (
          <p className="text-soft">
            왼쪽과 오른쪽이 뒤바뀐 것은 앱이 알 수 없습니다. "왼쪽"은 얼굴이
            화면 왼쪽을 향한 그림인지 보세요.
          </p>
        )}
      </div>
      <Views set={set} go={go} scores={data?.scores} />
    </>
  );
}

/** 그림을 모두 같은 키와 발 위치로 맞춘다. 끝나면 묶음의 그림이 저절로 바뀐다. */
function Align({ set }: { set: ReferenceSet }) {
  const { working, error, start } = useRevisionJob(nothing);
  if (!set.views.length) return null;
  const done = ready(set);
  return (
    <>
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          className={`btn ${done ? "" : "btn-go"}`}
          disabled={working}
          onClick={() => start(() => ipc.referenceAlign(set.id))}
        >
          {working
            ? "맞추는 중"
            : done
              ? "다시 맞추기"
              : "크기와 발 위치 맞추기"}
        </button>
        <p className="flex-1 text-soft">
          {done
            ? "모두 키가 같고 발이 같은 줄에 있습니다. 배경이 덜 지워졌으면 그림을 눌러 배경을 지우고 다시 맞추세요."
            : "키를 같게 하고 발을 같은 줄에 놓습니다. 흰색 같은 단색 배경도 지웁니다. 원본은 그대로 남습니다."}
        </p>
      </div>
      <ErrorBox error={error} />
    </>
  );
}

/** 네 방향은 비어 있어도 자리를 보여 주고, 비스듬한 방향은 있을 때만 보여 준다. */
function Views({
  set,
  go,
  scores,
}: {
  set: ReferenceSet;
  go: Screen["go"];
  scores?: number[];
}) {
  const bySide = new Map(set.views.map((v) => [sideAt(v.azimuth_deg), v]));
  const ids = set.views.map((v) => v.asset_id);
  return (
    <ul className="grid grid-cols-[repeat(auto-fill,9rem)] gap-3">
      {SIDES.filter((s, i) => i < 4 || bySide.has(s)).map((side) => {
        const view = bySide.get(side);
        const score = view && scores?.[set.views.indexOf(view)];
        return (
          <li key={side}>
            {view ? (
              <button
                type="button"
                className="card w-full"
                onClick={() =>
                  go({
                    at: "asset",
                    ids,
                    index: ids.indexOf(view.asset_id),
                    review: false,
                  })
                }
              >
                <Thumb
                  key={view.revision_id}
                  revisionId={view.revision_id}
                  file={view}
                />
                <span className="block px-3 pt-2 pb-3">
                  <span className="block font-semibold">{SIDE[side]}</span>
                  <span className="block truncate text-soft">{view.name}</span>
                  {score !== undefined && (
                    <span className={score < 100 ? "text-warn" : "text-soft"}>
                      그림 점수 {score}
                    </span>
                  )}
                </span>
              </button>
            ) : (
              <div className="grid h-full min-h-48 place-items-center rounded-lg border border-edge border-dashed text-soft">
                {SIDE[side]} 없음
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
}
