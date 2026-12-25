import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { Screen } from "./app";
import type { ExportUsage } from "./bindings/ExportUsage";
import type { Picked } from "./bindings/Picked";
import type { Rights } from "./bindings/Rights";
import { client, NO_FILTER, useAction, useAssets, useItems } from "./data";
import { ipc } from "./ipc";
import { errorAt, missingText } from "./logic";
import { CheckBox, Choice, ErrorBox } from "./ui";

const USAGE: Record<ExportUsage, string> = {
  commercial: "상업용",
  non_commercial: "비상업용",
};

export function ExportScreen(props: Screen & { revisionIds: string[] }) {
  const { project, go } = props;
  const approved = useAssets({
    ...NO_FILTER,
    project_id: project.id,
    state: "approved",
  });
  const [folder, setFolder] = useState<Picked | null>(null);
  const [usage, setUsage] = useState<ExportUsage>("commercial");
  const [off, setOff] = useState<Set<string>>(new Set());
  const [names, setNames] = useState<Record<string, string>>({});
  // 확인한 목록의 해시. 목록이 달라지면 저절로 풀린다.
  const [agreed, setAgreed] = useState("");
  const [jobId, setJobId] = useState<string | null>(null);
  const { busy, error, run } = useAction();

  const planOf = (items: { revision_id: string; path: string | null }[]) => ({
    queryKey: ["export", project.id, folder?.token, usage, items],
    queryFn: () =>
      ipc.exportPlan({
        projectId: project.id,
        folder: folder?.token ?? "",
        usage,
        items,
      }),
    placeholderData: keepPreviousData,
    // 대상 폴더는 앱 밖에서도 바뀌므로 볼 때마다 다시 확인한다.
    staleTime: 0,
  });
  const base = useQuery({
    ...planOf(props.revisionIds.map((id) => ({ revision_id: id, path: null }))),
    enabled: folder !== null,
  });
  const rows = base.data?.items ?? [];
  const chosen = rows.filter((r) => !off.has(r.revision_id));
  const items = chosen.map((r) => ({
    revision_id: r.revision_id,
    path: names[r.revision_id] ?? null,
  }));
  const planned = useQuery({
    ...planOf(items),
    enabled: folder !== null && items.length > 0,
  });
  const plan = planned.isPlaceholderData || planned.error ? null : planned.data;
  const item = useItems(jobId).data?.[0];
  const running =
    jobId !== null && item?.error == null && item?.state !== "succeeded";
  const nameError =
    planned.error &&
    rows.some((r) => errorAt(planned.error, names[r.revision_id] ?? null));
  const conflicts = plan?.conflicts ?? [];
  const ready =
    plan &&
    chosen.length > 0 &&
    !plan.blocked &&
    (conflicts.length === 0 || agreed === plan.plan_hash);

  const pick = () =>
    run(async () => {
      const picked = await ipc.exportPick();
      if (picked) {
        setFolder(picked);
        setJobId(null);
      }
    });
  const start = () =>
    run(async () => {
      if (!plan || !folder) return;
      setJobId(
        await ipc.exportRun({
          projectId: project.id,
          folder: folder.token,
          usage,
          items,
          planHash: plan.plan_hash,
          overwrite: conflicts.length > 0,
        }),
      );
    });
  const forget = () => {
    setJobId(null);
    client.invalidateQueries({ queryKey: ["export"] });
  };

  if (approved.data?.total === 0 && props.revisionIds.length === 0)
    return (
      <div className="space-y-4">
        <h1>승인된 에셋 내보내기</h1>
        <p>
          승인된 에셋이 없습니다.{" "}
          <button
            type="button"
            className="link"
            onClick={() => go({ at: "library" })}
          >
            라이브러리에서 검토하기
          </button>
        </p>
      </div>
    );
  return (
    <div className="space-y-4">
      <h1>승인된 에셋 내보내기</h1>
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className={folder ? "btn" : "btn btn-go"}
          disabled={busy || running}
          onClick={pick}
        >
          {folder ? "폴더 바꾸기" : "내보낼 폴더 고르기"}
        </button>
        {folder && <span className="select-text">{folder.names[0]}</span>}
        <span className="ml-auto" />
        <Choice
          inline
          label="용도"
          value={usage}
          options={USAGE}
          onChange={setUsage}
        />
      </div>
      <p className="text-soft">
        {usage === "commercial"
          ? "모든 에셋의 권리가 확인되어야 내보낼 수 있습니다."
          : "권리가 확인되지 않은 에셋도 내보낼 수 있고, 그 사실이 manifest에 남습니다."}
      </p>
      <ErrorBox
        error={error ?? base.error ?? (nameError ? null : planned.error)}
      />
      {item?.state === "succeeded" && (
        <p role="status" className="rounded-sm bg-key-soft px-3 py-2">
          {folder?.names[0]} 폴더로 내보냈습니다.
        </p>
      )}
      {item?.error && (
        <div className="space-y-2">
          <ErrorBox error={item.error} />
          <button type="button" className="btn" onClick={forget}>
            다시 확인하기
          </button>
        </div>
      )}
      {plan?.blocked && (
        <section className="panel border-bad">
          <h2>지금은 내보낼 수 없습니다</h2>
          <p>
            권리가 확인되지 않은 에셋이{" "}
            {chosen.filter((r) => r.rights.state !== "cleared").length}개
            있습니다. 출처를 채우거나 목록에서 빼세요.
          </p>
        </section>
      )}
      {rows.length > 0 && (
        <table className="table">
          <thead>
            <tr>
              <th aria-label="내보내기" />
              <th>에셋</th>
              <th className="w-2/5">파일 이름</th>
              <th>권리</th>
              <th>기존 파일</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const id = r.revision_id;
              const on = !off.has(id);
              const own = names[id] ?? null;
              const path =
                own ??
                plan?.items.find((i) => i.revision_id === id)?.path ??
                r.path;
              return (
                <tr key={id}>
                  <td>
                    <input
                      type="checkbox"
                      className="size-4 accent-key"
                      aria-label={`${r.asset_name} 내보내기`}
                      checked={on}
                      onChange={() => {
                        const next = new Set(off);
                        if (on) next.add(id);
                        else next.delete(id);
                        setOff(next);
                      }}
                    />
                  </td>
                  <td>{r.asset_name}</td>
                  <td>
                    <PathField
                      key={path}
                      name={r.asset_name}
                      path={path}
                      wrong={
                        planned.error !== null && errorAt(planned.error, own)
                      }
                      onChange={(value) => {
                        const { [id]: _, ...rest } = names;
                        setNames(value ? { ...rest, [id]: value } : rest);
                      }}
                    />
                  </td>
                  <td>
                    <RightsText
                      rights={r.rights}
                      onFix={() =>
                        go({
                          at: "asset",
                          ids: [r.asset_id],
                          index: 0,
                          review: false,
                        })
                      }
                    />
                  </td>
                  <td>{on && conflicts.includes(path) ? "바뀜" : ""}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {folder && rows.length > 0 && (
        <div className="flex items-start justify-between gap-4">
          {plan && conflicts.length > 0 ? (
            <CheckBox
              checked={agreed === plan.plan_hash}
              onChange={(on) => setAgreed(on ? plan.plan_hash : "")}
            >
              기존 파일 {conflicts.length}개를 바꿉니다: {conflicts.join(", ")}
            </CheckBox>
          ) : (
            <span />
          )}
          <button
            type="button"
            className="btn btn-go"
            disabled={busy || running || !ready}
            onClick={start}
          >
            {chosen.length
              ? `${chosen.length}개 내보내기`
              : "하나 이상 고르세요"}
          </button>
        </div>
      )}
    </div>
  );
}

function PathField(props: {
  name: string;
  path: string;
  wrong: boolean;
  onChange: (path: string) => void;
}) {
  const [text, setText] = useState(props.path);
  const save = () => {
    if (text !== props.path) props.onChange(text.trim());
  };
  return (
    <>
      <input
        className={`field ${props.wrong ? "border-bad" : ""}`}
        aria-label={`${props.name} 파일 이름`}
        aria-invalid={props.wrong}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => e.key === "Enter" && save()}
      />
      {props.wrong && (
        <span role="alert" className="text-bad">
          쓸 수 없는 이름입니다. 그림은 .png, 소리는 .ogg로 끝나야 하고, 폴더
          밖을 가리키거나 Windows가 금지한 글자를 쓰거나 다른 줄과 겹칠 수
          없습니다.
        </span>
      )}
    </>
  );
}

function RightsText({ rights, onFix }: { rights: Rights; onFix: () => void }) {
  if (rights.state === "cleared") return "확인됨";
  return (
    <>
      {rights.problems.map((p) => (
        <span key={p.asset_id} className="block text-bad">
          {p.asset_name}:{" "}
          {p.missing.length
            ? `${missingText(p.missing)} 없음`
            : "라이선스가 금지함"}
        </span>
      ))}
      <button type="button" className="link" onClick={onFix}>
        고치기
      </button>
    </>
  );
}
