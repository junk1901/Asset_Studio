import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { Screen } from "./app";
import type { ResourceLimits } from "./bindings/ResourceLimits";
import type { SettingsView } from "./bindings/SettingsView";
import type { ToolInfo } from "./bindings/ToolInfo";
import type { ToolKind } from "./bindings/ToolKind";
import { useAction } from "./data";
import { ipc } from "./ipc";
import { ErrorBox, TextField } from "./ui";

const TOOL: Record<ToolKind, { name: string; use: string }> = {
  aseprite: {
    name: "Aseprite",
    use: "앱이 직접 읽지 못하는 ASE 파일(타일맵 등)을 시트로 펼칩니다. 없어도 다른 기능은 그대로 씁니다.",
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
          프로그램 고르기
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => run(() => ipc.toolReset(tool.kind))}
        >
          다시 찾기
        </button>
      </div>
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
