// Rust가 가진 데이터를 화면에 보관하고, 바뀌었을 때 다시 읽는다.
import { QueryClient, useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useState } from "react";
import type { AppError } from "./bindings/AppError";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { JobEvent } from "./bindings/JobEvent";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import { ipc } from "./ipc";
import { isActive } from "./logic";

declare module "@tanstack/react-query" {
  interface Register {
    defaultError: AppError;
  }
}

// 데이터는 이 앱만 바꾼다. 시간이 지났다고 다시 읽지 않고, 바꾼 뒤에 `refresh`를 부른다.
// 답은 모두 이 PC 안에서 온다. 기본값대로 두면 인터넷이 끊긴 동안 목록이 말없이 멈춘다.
export const client = new QueryClient({
  defaultOptions: {
    queries: {
      networkMode: "always",
      retry: false,
      staleTime: Number.POSITIVE_INFINITY,
    },
  },
});
export const refresh = () => client.invalidateQueries();

export const NO_FILTER: AssetFilter = {
  project_id: null,
  category: null,
  rights: null,
  state: null,
  text: null,
  deleted: false,
};

export const useLibrary = () =>
  useQuery({ queryKey: ["library"], queryFn: ipc.libraryStatus });
export const useProjects = (enabled = true) =>
  useQuery({ queryKey: ["projects"], queryFn: ipc.projectList, enabled });
export const usePresets = () =>
  useQuery({ queryKey: ["presets"], queryFn: ipc.presetList });
export const useJobs = (enabled = true) =>
  useQuery({ queryKey: ["jobs"], queryFn: ipc.jobList, enabled });
export const useProgress = () =>
  useQuery<JobEvent | null>({
    queryKey: ["progress"],
    queryFn: () => client.getQueryData<JobEvent>(["progress"]) ?? null,
  }).data;
export const useItems = (jobId: string | null) =>
  useQuery({
    queryKey: ["items", jobId],
    queryFn: () => ipc.jobItems(jobId ?? ""),
    enabled: jobId !== null,
  });
export const useAsset = (id: string | null) =>
  useQuery({
    queryKey: ["asset", id],
    queryFn: () => ipc.assetGet(id ?? ""),
    enabled: id !== null,
  });
export const useSets = (projectId: string) =>
  useQuery({
    queryKey: ["sets", projectId],
    queryFn: () => ipc.referenceList(projectId),
  });
/** 묶음의 그림이 바뀌면 다시 본다. */
export const useSetCheck = (set: ReferenceSet) =>
  useQuery({
    queryKey: ["set-check", set.id, set.views.map((v) => v.revision_id)],
    queryFn: () => ipc.referenceCheck(set.id),
  });
/** 조건에 맞는 첫 쪽. 개수만 필요할 때도 쓴다. */
export const useAssets = (filter: AssetFilter) =>
  useQuery({
    queryKey: ["assets", "first", filter],
    queryFn: () => ipc.assetList(filter, null),
  });

/** 조건에 맞는 에셋 ID 전부. */
export async function allIds(filter: AssetFilter): Promise<string[]> {
  const ids: string[] = [];
  let after: string | null = null;
  do {
    const page = await ipc.assetList(filter, after);
    ids.push(...page.rows.map((r) => r.id));
    after = page.next;
  } while (after);
  return ids;
}

/** 작업 진행을 받는다. 실행 중에는 목록을 0.5초에 한 번만 다시 읽는다. */
export function listenToJobs() {
  let waiting = false;
  return ipc.jobSubscribe((event) => {
    client.setQueryData(["progress"], event);
    if (!isActive(event.state)) {
      refresh();
    } else if (!waiting) {
      waiting = true;
      setTimeout(() => {
        waiting = false;
        client.invalidateQueries({ queryKey: ["jobs"] });
        client.invalidateQueries({ queryKey: ["items"] });
      }, 500);
    }
  });
}

/** 데이터를 바꾸는 동작 하나. 실행 중인지와 마지막 오류를 알려 준다. */
export function useAction() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const run = useCallback(async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(e as AppError);
    } finally {
      await refresh();
      setBusy(false);
    }
  }, []);
  return { busy, error, run };
}

/** 결과 하나를 만드는 작업을 시작하고, 저장되면 `onSaved`에 새 리비전을 알린다. */
export function useRevisionJob(
  onSaved: (revisionId: string, assetId: string | null) => void,
) {
  const [jobId, setJobId] = useState<string | null>(null);
  const { busy, error, run } = useAction();
  const item = useItems(jobId).data?.[0];
  const output =
    item?.state === "succeeded" && item.output?.kind === "revision"
      ? item.output
      : null;
  const saved = output?.revision_id;
  const asset = output?.asset_id ?? null;
  useEffect(() => {
    if (saved) onSaved(saved, asset);
  }, [saved, asset, onSaved]);
  const failed = item?.state === "failed";
  return {
    jobId,
    working: busy || (jobId !== null && !saved && !failed),
    error: error ?? (failed ? item.error : null),
    start: (submit: () => Promise<string>) =>
      run(async () => setJobId(await submit())),
  };
}
