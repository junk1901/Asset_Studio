// 소리를 듣고 OGG로 바꾼다.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import { useAction, useRevisionJob } from "./data";
import { ipc, soundUrl } from "./ipc";
import { audioText, fileSize } from "./logic";
import { Back, Choice, Dialog, Dock, ErrorBox } from "./ui";

/** Vorbis 품질. 0부터 10까지 가운데 차이를 알 수 있는 것만 고르게 한다. */
const QUALITY = { "2": "작은 용량", "5": "보통", "8": "좋은 음질" };
type Quality = keyof typeof QUALITY;

const LOSS =
  "MP3와 M4A는 이미 압축된 소리라 OGG로 바꾸면 음질이 조금 더 떨어집니다. WAV 원본이 있으면 그것을 쓰세요.";

/** 품질을 고르는 칸. FFmpeg가 없으면 설정으로 안내한다. */
function useQuality(loss: boolean, error: AppError | null) {
  const [quality, setQuality] = useState<Quality>("5");
  const { data } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  });
  const ready = data?.tools.some((t) => t.kind === "ffmpeg" && !t.problem);
  return {
    ready,
    quality: Number(quality),
    fields: (
      <>
        <Choice
          label="품질"
          value={quality}
          options={QUALITY}
          onChange={setQuality}
        />
        {loss && <p className="text-soft">{LOSS}</p>}
        {data && !ready && (
          <p className="text-bad">쓰려면 설정에서 FFmpeg를 먼저 골라 주세요.</p>
        )}
        <ErrorBox error={error} />
      </>
    ),
  };
}

/** 원본이나 결과를 들어 본다. */
export function SoundView({ revision }: { revision: Revision }) {
  const { audio } = revision;
  return (
    <section className="panel space-y-2">
      <h2>{revision.file_name}</h2>
      {/* biome-ignore lint/a11y/useMediaCaption: 게임에 쓸 효과음과 음악이라 자막이 없다 */}
      <audio
        key={revision.id}
        controls
        className="w-full"
        src={soundUrl(revision.id)}
      />
      <p>
        {audio
          ? audioText(audio)
          : "FFmpeg로 읽지 못해 길이와 채널 수를 모릅니다"}
        , {fileSize(revision.size)}
      </p>
    </section>
  );
}

export function OggPanel(props: {
  project: Project;
  original: Revision;
  onSaved: (revisionId: string) => void;
  back: (() => void) | undefined;
}) {
  const { project, original, onSaved } = props;
  const { working, error, start } = useRevisionJob(onSaved);
  const { ready, quality, fields } = useQuality(
    original.format !== "wav",
    error,
  );
  return (
    <Dock
      title="게임에 쓸 OGG로 바꿀까요?"
      about="원본은 그대로 두고 새 결과를 만듭니다."
      actions={
        <>
          <button
            type="button"
            className="btn btn-go btn-big"
            disabled={working || !ready}
            onClick={() =>
              start(() => ipc.soundOgg(project.id, [original.id], quality))
            }
          >
            {working ? "바꾸는 중" : "OGG로 바꾸기"}
          </button>
          <Back back={props.back} />
        </>
      }
    >
      <div className="max-w-md space-y-2">{fields}</div>
    </Dock>
  );
}

/** 고른 소리를 한꺼번에 바꾼다. 이미 바꾼 것도 원본에서 다시 만든다. */
export function OggDialog(props: {
  project: Project;
  rows: AssetRow[];
  onClose: () => void;
  onStarted: () => void;
}) {
  const { project, rows } = props;
  const { busy, error, run } = useAction();
  const { ready, quality, fields } = useQuality(
    rows.some((r) => r.format !== "wav"),
    error,
  );
  return (
    <Dialog title="OGG로 바꾸기" onClose={props.onClose}>
      <div className="space-y-4">
        <p>소리 {rows.length}개의 원본에서 새 결과를 만듭니다.</p>
        {fields}
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || !ready}
          onClick={() =>
            run(async () => {
              const ids = rows.map((r) => r.base_id);
              await ipc.soundOgg(project.id, ids, quality);
              props.onStarted();
            })
          }
        >
          OGG로 바꾸기
        </button>
      </div>
    </Dialog>
  );
}
