// 3D 모델을 표준 좌표의 GLB로 맞춘다.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import { useRevisionJob } from "./data";
import { ipc } from "./ipc";
import { type Fitting, fitted, sizeText } from "./logic";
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
  const { data } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
    enabled: through,
  });
  const ready =
    !through || data?.tools.some((t) => t.kind === "blender" && !t.problem);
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
      {through && data && !ready && (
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
