// 소리를 듣고 OGG로 바꾼다.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { AssetRow } from "./bindings/AssetRow";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import { useAction, useRevisionJob } from "./data";
import { ipc, soundUrl } from "./ipc";
import { audioText, fileSize } from "./logic";
import { Choice, Dialog, ErrorBox } from "./ui";

/** Vorbis 품질. 0부터 10까지 가운데 차이를 알 수 있는 것만 고르게 한다. */
const QUALITY = { "2": "작은 용량", "5": "보통", "8": "좋은 음질" };
type Quality = keyof typeof QUALITY;

const LOSS =
  "MP3와 M4A는 이미 압축된 소리라 OGG로 바꾸면 음질이 조금 더 떨어집니다. WAV 원본이 있으면 그것을 쓰세요.";

/** 품질과 시작 단추. FFmpeg가 없으면 설정으로 안내한다. */
function Convert(props: {
  working: boolean;
  loss: boolean;
  error: Parameters<typeof ErrorBox>[0]["error"];
  onStart: (quality: number) => void;
}) {
  const [quality, setQuality] = useState<Quality>("5");
  const { data } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  });
  const ready = data?.tools.some((t) => t.kind === "ffmpeg" && !t.problem);
  return (
    <>
      <Choice
        label="품질"
        value={quality}
        options={QUALITY}
        onChange={setQuality}
      />
      {props.loss && <p className="text-soft">{LOSS}</p>}
      {data && !ready && (
        <p className="text-bad">쓰려면 설정에서 FFmpeg를 먼저 골라 주세요.</p>
      )}
      <ErrorBox error={props.error} />
      <button
        type="button"
        className="btn btn-go"
        disabled={props.working || !ready}
        onClick={() => props.onStart(Number(quality))}
      >
        OGG로 바꾸기
      </button>
    </>
  );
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
}) {
  const { project, original, onSaved } = props;
  const { working, error, start } = useRevisionJob(onSaved);
  return (
    <section className="panel space-y-3">
      <h2>OGG로 바꾸기</h2>
      <p>원본은 그대로 두고 새 결과를 만듭니다.</p>
      <Convert
        working={working}
        loss={original.format !== "wav"}
        error={error}
        onStart={(quality) =>
          start(() => ipc.soundOgg(project.id, [original.id], quality))
        }
      />
    </section>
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
  return (
    <Dialog title="OGG로 바꾸기" onClose={props.onClose}>
      <div className="space-y-4">
        <p>소리 {rows.length}개의 원본에서 새 결과를 만듭니다.</p>
        <Convert
          working={busy}
          loss={rows.some((r) => r.format !== "wav")}
          error={error}
          onStart={(quality) =>
            run(async () => {
              const ids = rows.map((r) => r.base_id);
              await ipc.soundOgg(project.id, ids, quality);
              props.onStarted();
            })
          }
        />
      </div>
    </Dialog>
  );
}
