// 영상을 보고, 빙 돌려 찍은 것이면 방향별 그림을 골라 묶는다.
import { useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useState } from "react";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import type { Turntable } from "./bindings/Turntable";
import { useAction, useRevisionJob } from "./data";
import { ipc, previewUrl, soundUrl } from "./ipc";
import {
  azimuthOf,
  fileSize,
  frontChoices,
  nextFrame,
  SIDE,
  sideFrame,
  turnSummary,
  turnViews,
  videoText,
} from "./logic";
import { Choice, Dialog, Dock, ErrorBox } from "./ui";

export function VideoView({ revision }: { revision: Revision }) {
  const { video } = revision;
  return (
    <section className="panel space-y-2">
      <h2>{revision.file_name}</h2>
      {/* biome-ignore lint/a11y/useMediaCaption: 대상을 돌려 찍은 영상이라 자막이 없다 */}
      <video
        key={revision.id}
        controls
        loop
        className="max-h-[52vh] w-full rounded-md"
        src={soundUrl(revision.id)}
      />
      <p>
        {video ? videoText(video) : "FFmpeg로 읽지 못해 길이와 크기를 모릅니다"}
        , {fileSize(revision.size)}
      </p>
    </section>
  );
}

export function TurnPanel(props: {
  project: Project;
  revision: Revision;
  onMade: () => void;
}) {
  const [open, setOpen] = useState(false);
  const { data } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  });
  const ready = data?.tools.some((t) => t.kind === "ffmpeg" && !t.problem);
  return (
    <Dock
      title="방향별 그림을 꺼낼까요?"
      about="캐릭터나 물건을 빙 돌려 찍은 영상에서 앞, 옆, 뒤 그림을 골라 묶습니다."
      actions={
        <button
          type="button"
          className="btn btn-go btn-big"
          disabled={!ready}
          onClick={() => setOpen(true)}
        >
          방향별 그림 고르기
        </button>
      }
    >
      {data && !ready && (
        <p className="text-bad">쓰려면 설정에서 FFmpeg를 먼저 골라 주세요.</p>
      )}
      {open && <TurnDialog {...props} onClose={() => setOpen(false)} />}
    </Dock>
  );
}

const SPAN = { "360": "한 바퀴", "270": "4분의 3바퀴", "180": "반 바퀴" };
const COUNT = { "4": "네 방향", "8": "여덟 방향" };

function TurnDialog(props: {
  project: Project;
  revision: Revision;
  onClose: () => void;
  onMade: () => void;
}) {
  const { project, revision } = props;
  const [turn, setTurn] = useState<Turntable | null>(null);
  const { error, run } = useAction();
  useEffect(() => {
    run(async () => setTurn(await ipc.turntableRead(revision.id)));
  }, [run, revision.id]);
  return (
    <Dialog title="방향별 그림 고르기" onClose={props.onClose}>
      <ErrorBox error={error} />
      {turn ? (
        <Picker {...props} project={project} turn={turn} />
      ) : (
        !error && <p aria-live="polite">영상을 살펴보고 있습니다.</p>
      )}
    </Dialog>
  );
}

function Picker(props: {
  project: Project;
  revision: Revision;
  turn: Turntable;
  onMade: () => void;
}) {
  const { turn } = props;
  const { frames } = turn;
  const choices = frontChoices(frames, 12);
  const [front, setFront] = useState(choices[0] ?? 0);
  const [span, setSpan] = useState<keyof typeof SPAN>("360");
  /** 옆모습에서 얼굴이 화면 왼쪽을 본다. 답하기 전에는 null이다. */
  const [left, setLeft] = useState<boolean | null>(null);
  const [count, setCount] = useState<keyof typeof COUNT>("4");
  /** 사람이 바꾼 그림. */
  const [moved, setMoved] = useState<Partial<Record<string, number>>>({});
  const { working, error, start } = useRevisionJob(props.onMade);
  const side = sideFrame(frames, front, Number(span));
  const views = turnViews(
    frames,
    front,
    Number(span),
    left === side?.ahead,
    count === "4" ? 4 : 8,
  ).map((v) => ({ ...v, frame: moved[v.side] ?? v.frame }));
  const picks = views.flatMap(({ side, frame }) =>
    frame === null ? [] : [{ frame, azimuth_deg: azimuthOf(side) }],
  );
  return (
    <div className="space-y-5">
      <p>{turnSummary(frames)}</p>
      {!turn.loops && (
        <Choice
          label="영상이 얼마나 도나요?"
          hint="처음과 같은 모습으로 돌아오는 곳을 찾지 못했습니다."
          value={span}
          options={SPAN}
          onChange={(next) => {
            setSpan(next);
            setMoved({});
          }}
        />
      )}
      <section className="space-y-2">
        <h2>1. 앞모습을 누르세요</h2>
        <ul className="grid grid-cols-6 gap-2">
          {choices.map((i, at) => (
            <li key={i}>
              <button
                type="button"
                className="card w-full"
                aria-label={`${at + 1}번째 그림`}
                aria-pressed={i === front}
                onClick={() => {
                  setFront(i);
                  setMoved({});
                }}
              >
                <Tile turn={turn} frame={i} />
              </button>
            </li>
          ))}
        </ul>
      </section>
      <section className="space-y-2">
        <h2>2. 이 그림은 얼굴이 화면 어느 쪽을 보나요?</h2>
        {side ? (
          <div className="flex items-center gap-4">
            <span className="w-32 shrink-0 overflow-hidden rounded-md">
              <Tile turn={turn} frame={side.frame} />
            </span>
            <div className="space-y-2">
              <div className="flex gap-2">
                {[true, false].map((to) => (
                  <button
                    key={String(to)}
                    type="button"
                    className={`btn ${left === to ? "btn-go" : ""}`}
                    aria-pressed={left === to}
                    onClick={() => {
                      setLeft(to);
                      setMoved({});
                    }}
                  >
                    {to ? "왼쪽을 봅니다" : "오른쪽을 봅니다"}
                  </button>
                ))}
              </div>
              <p className="text-soft">
                얼굴이 없는 물건은 앞이던 면이 어느 쪽으로 갔는지 보세요.
              </p>
            </div>
          </div>
        ) : (
          <p className="text-warn">
            옆모습을 찾지 못했습니다. 다른 앞모습을 골라 보세요.
          </p>
        )}
      </section>
      {side && left !== null && (
        <section className="space-y-3">
          <div className="flex items-center justify-between gap-3">
            <h2>3. 맞는지 보세요</h2>
            <Choice
              inline
              label="나누기"
              value={count}
              options={COUNT}
              onChange={setCount}
            />
          </div>
          <p className="text-soft">
            조금 덜 돌았거나 더 돌았으면 화살표로 바로 옆 그림으로 바꾸세요.
          </p>
          <ul className="grid grid-cols-4 gap-2">
            {views.map(({ side, frame }) => (
              <li key={side} className="space-y-1 text-center">
                <b>{SIDE[side]}</b>
                {frame === null ? (
                  <span className="grid aspect-square place-items-center rounded-lg border border-edge border-dashed text-soft">
                    없음
                  </span>
                ) : (
                  <>
                    <span className="block overflow-hidden rounded-md">
                      <Tile turn={turn} frame={frame} />
                    </span>
                    <span className="flex justify-center gap-1">
                      {([-1, 1] as const).map((by) => (
                        <button
                          key={by}
                          type="button"
                          className="btn px-2"
                          aria-label={`${SIDE[side]}: ${by < 0 ? "앞" : "다음"} 그림으로`}
                          onClick={() =>
                            setMoved({
                              ...moved,
                              [side]: nextFrame(frames, frame, by),
                            })
                          }
                        >
                          {by < 0 ? (
                            <ChevronLeft size={16} aria-hidden />
                          ) : (
                            <ChevronRight size={16} aria-hidden />
                          )}
                        </button>
                      ))}
                    </span>
                  </>
                )}
              </li>
            ))}
          </ul>
          <ErrorBox error={error} />
          <button
            type="button"
            className="btn btn-go btn-big"
            disabled={working}
            onClick={() =>
              start(() =>
                ipc.turntableSplit(props.project.id, props.revision.id, picks),
              )
            }
          >
            {working ? "만드는 중" : `그림 ${picks.length}개로 묶음 만들기`}
          </button>
        </section>
      )}
    </div>
  );
}

/** 미리보기 그림에서 한 장만 보여 준다. */
function Tile({ turn, frame }: { turn: Turntable; frame: number }) {
  const [w, h] = turn.tile;
  const rows = Math.ceil(turn.frames.length / turn.columns);
  const at = (i: number, of: number) => `${of > 1 ? (i / (of - 1)) * 100 : 0}%`;
  const column = frame % turn.columns;
  const row = Math.floor(frame / turn.columns);
  return (
    <span
      className="block w-full"
      style={{
        aspectRatio: `${w} / ${h}`,
        backgroundImage: `url(${previewUrl(turn.sheet)})`,
        backgroundSize: `${turn.columns * 100}% ${rows * 100}%`,
        backgroundPosition: `${at(column, turn.columns)} ${at(row, rows)}`,
      }}
    />
  );
}
