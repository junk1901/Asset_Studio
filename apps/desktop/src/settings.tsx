import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import type { Screen } from "./app";
import type { ModelFile } from "./bindings/ModelFile";
import type { ResourceLimits } from "./bindings/ResourceLimits";
import type { ServiceInfo } from "./bindings/ServiceInfo";
import type { SettingsView } from "./bindings/SettingsView";
import type { ToolInfo } from "./bindings/ToolInfo";
import type { ToolKind } from "./bindings/ToolKind";
import { useAction } from "./data";
import { ipc } from "./ipc";
import { fileSize, SERVICE } from "./logic";
import { Dialog, ErrorBox, TextField } from "./ui";

const TOOL: Record<ToolKind, { name: string; use: string }> = {
  aseprite: {
    name: "Aseprite",
    use: "앱이 직접 읽지 못하는 ASE 파일(타일맵 등)을 시트로 펼칩니다. 없어도 다른 기능은 그대로 씁니다.",
  },
  ffmpeg: {
    name: "FFmpeg",
    use: "WAV, MP3, M4A의 길이를 읽고 OGG로 바꿉니다. 앱에 들어 있지 않으므로 따로 설치해야 합니다. 없어도 소리의 원본은 보관합니다.",
  },
  blender: {
    name: "Blender",
    use: "FBX, OBJ, glTF 모델을 GLB로 바꿉니다. 시험한 5.2 LTS만 씁니다. 앱에 들어 있지 않으므로 따로 설치해야 합니다. 없어도 모델을 보고 검사하고 GLB를 맞출 수 있습니다.",
  },
};

export function SettingsScreen({ notify }: Screen) {
  const { data, error } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  });
  return (
    <div className="max-w-2xl space-y-4">
      <h1>설정</h1>
      <ErrorBox error={error} />
      {data?.tools.map((t) => (
        <Tool key={t.kind} tool={t} />
      ))}
      <Services notify={notify} />
      {data && (
        <Model title="배경 제거" files={data.background} notify={notify}>
          그림에서 배경을 지웁니다.
        </Model>
      )}
      {data && (
        <Model title="깊이 뽑기" depth files={data.depth} notify={notify}>
          그림 한 장에서 어디가 가깝고 먼지 짐작합니다.
        </Model>
      )}
      {data && <Limits data={data} notify={notify} />}
    </div>
  );
}

function Tool({ tool }: { tool: ToolInfo }) {
  const { busy, error, run } = useAction();
  const { name, use } = TOOL[tool.kind];
  return (
    <section className="panel space-y-2">
      <h2>{name}</h2>
      <p>{use}</p>
      {tool.version ? (
        <p>쓸 수 있습니다. 버전 {tool.version}</p>
      ) : (
        <p className="text-bad">
          {tool.path ? tool.problem?.message : "이 PC에서 찾지 못했습니다."}
        </p>
      )}
      {tool.path && <p className="select-text text-soft">{tool.path}</p>}
      <ErrorBox error={error} />
      <div className="flex gap-2">
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => run(() => ipc.toolPick(tool.kind))}
        >
          {name} 고르기
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => run(() => ipc.toolReset(tool.kind))}
        >
          {name} 다시 찾기
        </button>
      </div>
    </section>
  );
}

function Services({ notify }: { notify: Screen["notify"] }) {
  const { data, error } = useQuery({
    queryKey: ["services"],
    queryFn: ipc.serviceList,
  });
  return (
    <section className="panel space-y-4">
      <h2>그림 생성 서비스</h2>
      <p>
        키는 Windows 자격 증명 관리자에만 저장합니다. 저장한 키는 화면에 다시
        보여 주지 않습니다.
      </p>
      <ErrorBox error={error} />
      {data?.map((s) => (
        <ServiceKey key={s.service} info={s} notify={notify} />
      ))}
    </section>
  );
}

function ServiceKey(props: { info: ServiceInfo; notify: Screen["notify"] }) {
  const { service, has_key } = props.info;
  const [key, setKey] = useState("");
  const { busy, error, run } = useAction();
  const name = SERVICE[service];
  if (has_key)
    return (
      <div className="flex items-center gap-3">
        <p>{name}: 키를 저장했습니다.</p>
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => run(() => ipc.serviceKeyRemove(service))}
        >
          {name} 키 지우기
        </button>
        <ErrorBox error={error} />
      </div>
    );
  return (
    <form
      className="space-y-2"
      onSubmit={(e) => {
        e.preventDefault();
        run(async () => {
          await ipc.serviceKeySave(service, key);
          setKey("");
          props.notify(`${name} 키를 저장했습니다`);
        });
      }}
    >
      <TextField
        label={`${name} API 키`}
        type="password"
        value={key}
        onChange={setKey}
      />
      <ErrorBox error={error} />
      <button type="submit" className="btn" disabled={busy || !key.trim()}>
        {name} 키 저장
      </button>
    </form>
  );
}

/** 모델은 사용자가 무엇을 어디서 받는지 보고 승인해야 받는다. */
function Model(props: {
  title: string;
  /** 깊이에 쓸 파일이다. */
  depth?: boolean;
  files: ModelFile[];
  notify: Screen["notify"];
  /** 무엇을 하는지. */
  children: ReactNode;
}) {
  const [asking, setAsking] = useState(false);
  const { busy, error, run } = useAction();
  const missing = props.files.filter((f) => !f.ready);
  const size = fileSize(missing.reduce((sum, f) => sum + f.size, 0));
  const download = () =>
    run(async () => {
      const wanted = props.files.map((f) => f.sha256);
      await ipc.modelDownload(wanted, props.depth ?? false);
      setAsking(false);
      props.notify("내려받기를 시작했습니다. 작업 화면에서 볼 수 있습니다");
    });
  return (
    <section className="panel space-y-2">
      <h2>{props.title}</h2>
      <p>{props.children} 이 PC에서 계산하고, 그림을 밖으로 보내지 않습니다.</p>
      {missing.length === 0 ? (
        <p>쓸 수 있습니다.</p>
      ) : (
        <>
          <p>처음 한 번 AI 모델을 받아야 합니다({size}).</p>
          <button type="button" className="btn" onClick={() => setAsking(true)}>
            {props.title}에 쓸 AI 모델 보기
          </button>
        </>
      )}
      {asking && (
        <Dialog title="받을 파일" onClose={() => setAsking(false)}>
          <div className="space-y-4">
            <ul className="space-y-3">
              {missing.map((f) => (
                <li key={f.sha256}>
                  <strong>{f.name}</strong>, {fileSize(f.size)}, 라이선스{" "}
                  {f.license}
                  <p className="select-text break-all text-soft">{f.source}</p>
                </li>
              ))}
            </ul>
            <p>받은 뒤 등록된 해시와 다르면 쓰지 않고 지웁니다.</p>
            <ErrorBox error={error} />
            <button
              type="button"
              className="btn btn-go"
              disabled={busy}
              onClick={download}
            >
              {size} 받기
            </button>
          </div>
        </Dialog>
      )}
    </section>
  );
}

function Limits(props: { data: SettingsView; notify: Screen["notify"] }) {
  const { limits, usual, max } = props.data;
  const [text, setText] = useState({
    threads: limits.threads?.toString() ?? "",
    memory_gb: limits.memory_gb?.toString() ?? "",
  });
  const { busy, error, run } = useAction();
  const field = (label: string, key: keyof ResourceLimits) => (
    <TextField
      label={label}
      type="number"
      value={text[key]}
      placeholder={String(usual[key])}
      hint={`비우면 ${usual[key]}. 1부터 ${max[key]}까지 적을 수 있습니다.`}
      onChange={(value) => setText({ ...text, [key]: value })}
    />
  );
  const number = (s: string) =>
    s.trim() ? Math.max(0, Math.trunc(Number(s)) || 0) : null;
  const save = () =>
    run(async () => {
      await ipc.settingsLimits({
        threads: number(text.threads),
        memory_gb: number(text.memory_gb),
      });
      props.notify("설정을 저장했습니다. 앱을 다시 켜면 적용됩니다");
    });
  return (
    <section className="panel space-y-3">
      <h2>작업에 쓸 자원</h2>
      <p>변환하는 동안 PC가 느려지면 줄여 보세요.</p>
      {field("동시에 쓸 코어 수", "threads")}
      {field("메모리 상한(GB)", "memory_gb")}
      <ErrorBox error={error} />
      <button
        type="button"
        className="btn btn-go"
        disabled={busy}
        onClick={save}
      >
        저장
      </button>
    </section>
  );
}
