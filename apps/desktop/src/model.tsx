// 3D 모델을 표준 좌표의 GLB로 맞추고, 방향마다 그림으로 그린다.
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { Project } from "./bindings/Project";
import type { RenderLook } from "./bindings/RenderLook";
import type { Revision } from "./bindings/Revision";
import { useProgress, useRevisionJob } from "./data";
import { ipc } from "./ipc";
import {
  clipText,
  type Fitting,
  fitted,
  heightOf,
  LOOK_USE,
  LOOKS,
  quickFit,
  sizeText,
} from "./logic";
import { cameraText, PresetDialog, useProjectPreset } from "./preset";
import {
  Back,
  CheckBox,
  Choice,
  Dock,
  ErrorBox,
  More,
  type MoreProps,
  Progress,
  Side,
  TextField,
} from "./ui";

const UNIT: Record<Fitting["unit"], string> = {
  "1": "1m (그대로)",
  "0.01": "1cm",
  "0.001": "1mm",
  "0.0254": "1인치",
  height: "키를 정해서 맞추기",
};
const UP: Record<Fitting["up"], string> = {
  y: "Y축 (그대로)",
  z: "Z축 (누운 모델 세우기)",
};
const TURN: Record<Fitting["turn"], string> = {
  "0": "그대로",
  "180": "뒤로 180도",
  "90": "모델의 왼쪽으로 90도",
  "270": "모델의 오른쪽으로 90도",
};

/** Blender를 쓸 수 있는지. 아직 모르면 undefined다. */
const useBlender = () =>
  useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  }).data?.tools.some((t) => t.kind === "blender" && !t.problem);

export function NormalizePanel(props: {
  project: Project;
  original: Revision;
  model: ModelInfo;
  onSaved: (revisionId: string) => void;
}) {
  const { project, original, model } = props;
  const [to, setTo] = useState<Fitting>({
    unit: "1",
    height: "1.7",
    up: "y",
    turn: "0",
  });
  // 뼈가 있는 캐릭터는 만든 사람이 두 발 사이를 원점으로 잡아 둔 경우가 많다.
  const [center, setCenter] = useState(model.bones === 0);
  const { working, error, start } = useRevisionJob(props.onSaved);
  const through = original.format !== "glb";
  const blender = useBlender();
  const ready = !through || blender;
  const made = model.size && fitted(model.size, to);
  return (
    <section className="panel space-y-3">
      <h2>표준 좌표로 맞추기</h2>
      <p>
        위는 Y축, 앞은 Z축, 바닥은 0인 m 단위의 GLB를 새로 만듭니다. 원본은
        그대로 둡니다.
      </p>
      <Choice
        label="파일의 1이 뜻하는 길이"
        value={to.unit}
        options={UNIT}
        onChange={(unit) => setTo({ ...to, unit })}
      />
      {to.unit === "height" && (
        <TextField
          label="키(m)"
          type="number"
          value={to.height}
          onChange={(height) => setTo({ ...to, height })}
        />
      )}
      <Choice
        label="위를 향한 축"
        value={to.up}
        options={UP}
        onChange={(up) => setTo({ ...to, up })}
      />
      <Choice
        label="돌리기"
        value={to.turn}
        options={TURN}
        onChange={(turn) => setTo({ ...to, turn })}
      />
      <CheckBox checked={center} onChange={setCenter}>
        바닥의 가운데를 원점으로 옮기기
      </CheckBox>
      <p>
        {made
          ? `맞춘 뒤: ${sizeText(made.size, true)}`
          : model.size
            ? "키는 0보다 커야 합니다."
            : "크기를 잴 수 없어 맞출 수 없습니다."}
      </p>
      {ready === false && (
        <p className="text-bad">
          {original.format.toUpperCase()}를 바꾸려면 설정에서 Blender를 먼저
          골라 주세요.
        </p>
      )}
      <ErrorBox error={error} />
      <button
        type="button"
        className="btn btn-go"
        disabled={working || !ready || !made}
        onClick={() =>
          made &&
          start(() =>
            ipc.modelNormalize(project.id, original.id, {
              scale: made.scale,
              up: to.up,
              turn: Number(to.turn),
              center,
              blender: null,
            }),
          )
        }
      >
        {working ? "맞추는 중" : "맞춘 GLB 만들기"}
      </button>
    </section>
  );
}

/** 3D 화면에 보이는 동작을 프로젝트 규격의 방향마다 그려 시트 에셋을 만든다. */
export function RenderPanel(props: {
  project: Project;
  revision: Revision;
  model: ModelInfo;
  /** 그릴 동작의 차례. 없으면 멈춘 자세다. */
  clip: number | null;
  onMade: (assetId: string) => void;
  /** Blender를 고르러 설정으로 간다. */
  onSettings: () => void;
  more: MoreProps;
  back: (() => void) | undefined;
  /** 자세한 설정에 함께 두는 칸. */
  children: ReactNode;
}) {
  const { project, revision, model, onMade } = props;
  const [choosing, setChoosing] = useState(false);
  const [looped, setLooped] = useState(true);
  const [look, setLook] = useState<RenderLook>("color");
  const game = look === "color";
  // 고치지 않았으면 null이다.
  const [height, setHeight] = useState<string | null>(null);
  const preset = useProjectPreset(project);
  const ready = useBlender();
  const { jobId, working, error, start } = useRevisionJob((_, asset) => {
    if (asset) onMade(asset);
  });
  const glb = revision.format === "glb";
  const { clips } = model;
  const how = quickFit(model, revision.format, height);
  const motion = props.clip === null || !game ? undefined : clips[props.clip];
  const clip =
    props.clip === null || !motion ? null : { clip: props.clip, looped };
  const problem = !model.size
    ? "크기를 잴 수 없어 그릴 수 없습니다."
    : how
      ? null
      : "높이는 0보다 커야 합니다.";
  return (
    <>
      <Dock
        title="무엇을 만들까요?"
        about={LOOK_USE[look]}
        actions={
          <>
            {!preset ? (
              <button
                type="button"
                className="btn btn-go btn-big"
                onClick={() => setChoosing(true)}
              >
                규격 정하기
              </button>
            ) : ready === false ? (
              <button
                type="button"
                className="btn btn-go btn-big"
                onClick={props.onSettings}
              >
                설정 열기
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-go btn-big"
                disabled={working || !ready || !how}
                onClick={() =>
                  how &&
                  start(() =>
                    ipc.modelRender(project.id, revision.id, {
                      clip,
                      fit: how.fit,
                      look,
                    }),
                  )
                }
              >
                {working
                  ? "그리는 중"
                  : game
                    ? "도트 그림 만들기"
                    : "참고 그림 만들기"}
              </button>
            )}
            <div className="flex justify-center">
              <More {...props.more} />
              <Back back={props.back} />
            </div>
          </>
        }
      >
        <div className="grid grid-cols-4 gap-2">
          {Object.entries(LOOKS).map(([key, name]) => (
            <button
              key={key}
              type="button"
              aria-pressed={look === key}
              className="tile flex min-h-14 items-center gap-3 px-3 text-left"
              disabled={working}
              onClick={() => setLook(key as RenderLook)}
            >
              {key === "color" ? (
                <Dots />
              ) : (
                <span className="ball shrink-0" data-look={key} />
              )}
              {name}
            </button>
          ))}
        </div>
        {working ? (
          <Drawing jobId={jobId} />
        ) : (
          <p className={problem ? "text-bad" : "text-soft"}>
            {!preset
              ? "먼저 만들 그림의 크기와 보는 방향을 정합니다. 한 번만 정하면 됩니다."
              : ready === false
                ? "그리려면 설정에서 Blender를 먼저 골라 주세요."
                : (problem ??
                  (motion
                    ? `지금 보이는 동작(${clipText(motion)})을 ${preset.spec.directions.length}방향으로 그립니다.`
                    : !game
                      ? "참고 그림은 멈춘 자세만 그립니다."
                      : clips.length
                        ? "멈춘 자세를 그립니다. 다른 동작은 위에서 고릅니다."
                        : "파일에 동작이 없어 멈춘 자세만 그릴 수 있습니다."))}
          </p>
        )}
        <ErrorBox error={error} />
      </Dock>
      {props.more.open && (
        <Side title="자세한 설정" onClose={props.more.toggle}>
          <section className="panel space-y-3">
            <h2>그리는 방법</h2>
            <p>
              {preset
                ? `${cameraText(preset.spec)}${game ? `, 한 장 ${preset.spec.canvas.width} × ${preset.spec.canvas.height}` : ". 규격과 같은 자리를 크게 그립니다."}`
                : "그리려면 프로젝트 규격을 먼저 정해야 합니다."}
            </p>
            <button
              type="button"
              className="btn"
              onClick={() => setChoosing(true)}
            >
              {preset ? "규격 바꾸기" : "규격 정하기"}
            </button>
            {motion && preset && (
              <p>
                동작은 초당 {preset.spec.animation.fps}장으로 나누어 한 줄에
                차례로 놓습니다.
              </p>
            )}
            {clip && (
              <CheckBox checked={looped} onChange={setLooped}>
                걷기처럼 끝과 처음이 이어지는 동작입니다. 앞으로 나아가면
                제자리에서 걷게 그립니다.
              </CheckBox>
            )}
            {model.size && (
              <TextField
                label="모델의 높이(m)"
                type="number"
                value={height ?? heightOf(model)}
                onChange={setHeight}
              />
            )}
            {!glb && (
              <p>
                그리기 전에 GLB로 맞추고, 맞춘 모델도 이 에셋에 남깁니다. 모델이
                누워 있거나 뒤를 보고 있으면 아래에서 먼저 고쳐 주세요.
              </p>
            )}
          </section>
          {props.children}
        </Side>
      )}
      {choosing && (
        <PresetDialog project={project} onClose={() => setChoosing(false)} />
      )}
    </>
  );
}

const BALL = [
  "  cccc  ",
  " cbbbbc ",
  "cbaabbbc",
  "cbabbbbc",
  "cbbbbbdc",
  "cbbbbddc",
  " cbdddc ",
  "  cccc  ",
];
const INK: Record<string, string> = {
  a: "#f4d9a0",
  b: "#d98a4e",
  c: "#4a2c40",
  d: "#a5524a",
};
/** 도트로 찍은 공. 다른 세 가지의 공과 짝이다. */
const Dots = () => (
  <svg viewBox="0 0 8 8" className="size-10 shrink-0" aria-hidden>
    {BALL.flatMap((line, y) =>
      [...line].map(
        (ink, x) =>
          INK[ink] && (
            <rect
              // biome-ignore lint/suspicious/noArrayIndexKey: 자리가 바뀌지 않는 그림이다
              key={`${x} ${y}`}
              x={x}
              y={y}
              width="1.02"
              height="1.02"
              fill={INK[ink]}
            />
          ),
      ),
    )}
  </svg>
);

/** 몇 장째 그리는지. 차례를 기다리거나 Blender가 켜지고 모델을 읽는 동안에는 아직 소식이 없다. */
function Drawing({ jobId }: { jobId: string | null }) {
  const progress = useProgress();
  const { done, total } =
    progress && progress.job_id === jobId ? progress : { done: 0, total: 1 };
  return (
    <div className="space-y-1">
      <p>
        {done === 0
          ? "그릴 준비를 하고 있습니다. 10초 넘게 걸릴 수 있습니다."
          : done < total
            ? `${total}장 중 ${done}장을 그렸습니다.`
            : "다 그렸습니다. 마무리하고 있습니다."}
      </p>
      <Progress done={done} total={total} label="그리는 중" />
    </div>
  );
}
