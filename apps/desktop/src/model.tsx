// 3D 모델을 표준 좌표의 GLB로 맞추고, 방향마다 그림으로 그린다.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import { useRevisionJob } from "./data";
import { ipc } from "./ipc";
import { clipText, type Fitting, fitted, sizeText } from "./logic";
import { cameraText, PresetDialog, useProjectPreset } from "./preset";
import { CheckBox, Choice, ErrorBox, TextField } from "./ui";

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

/** 표준 좌표의 GLB를 프로젝트 규격의 방향마다 그려 시트 에셋을 만든다. */
export function RenderPanel(props: {
  project: Project;
  revision: Revision;
  onMade: (assetId: string) => void;
}) {
  const { project, revision, onMade } = props;
  const [choosing, setChoosing] = useState(false);
  const [motion, setMotion] = useState("still");
  const [looped, setLooped] = useState(true);
  const preset = useProjectPreset(project);
  const ready = useBlender();
  const { working, error, start } = useRevisionJob((_, asset) => {
    if (asset) onMade(asset);
  });
  const glb = revision.format === "glb";
  const clips = revision.model?.clips ?? [];
  const clip =
    motion === "still" ? null : { clip: Number(motion.slice(1)), looped };
  return (
    <section className="panel space-y-3">
      <h2>방향별 그림 만들기</h2>
      <p>
        {glb
          ? "모델을 돌려 가며 그려 도트로 줄이고, 한 줄에 한 방향씩 놓은 시트를 새 에셋으로 만듭니다."
          : "먼저 표준 좌표로 맞춘 GLB를 만들면 방향별 그림을 만들 수 있습니다."}
      </p>
      {glb && (
        <>
          <p>
            {preset
              ? `${cameraText(preset.spec)}, 한 장 ${preset.spec.canvas.width} × ${preset.spec.canvas.height}`
              : "그리려면 프로젝트 규격을 먼저 정해야 합니다."}
          </p>
          {ready === false && (
            <p className="text-bad">
              그리려면 설정에서 Blender를 먼저 골라 주세요.
            </p>
          )}
          {clips.length ? (
            <Choice
              label="그릴 동작"
              value={motion}
              options={{
                still: "멈춘 자세",
                ...Object.fromEntries(
                  clips.map((c, i) => [`c${i}`, clipText(c)]),
                ),
              }}
              onChange={setMotion}
              hint={
                clip && preset
                  ? `초당 ${preset.spec.animation.fps}장으로 나누어 한 줄에 차례로 놓습니다.`
                  : undefined
              }
            />
          ) : (
            <p>파일에 동작이 없어 멈춘 자세만 그릴 수 있습니다.</p>
          )}
          {clip && (
            <CheckBox checked={looped} onChange={setLooped}>
              걷기처럼 끝과 처음이 이어지는 동작입니다. 앞으로 나아가면
              제자리에서 걷게 그립니다.
            </CheckBox>
          )}
          <ErrorBox error={error} />
          <div className="flex gap-2">
            <button
              type="button"
              className="btn btn-go"
              disabled={working || !ready || !preset}
              onClick={() =>
                start(() => ipc.modelRender(project.id, revision.id, clip))
              }
            >
              {working ? "그리는 중" : "방향별 그림 만들기"}
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => setChoosing(true)}
            >
              {preset ? "규격 바꾸기" : "규격 정하기"}
            </button>
          </div>
        </>
      )}
      {choosing && (
        <PresetDialog project={project} onClose={() => setChoosing(false)} />
      )}
    </section>
  );
}
