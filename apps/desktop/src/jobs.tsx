import { useState } from "react";
import type { Route } from "./app";
import type { Job } from "./bindings/Job";
import type { JobItem } from "./bindings/JobItem";
import { useAction, useItems, useJobs, useProgress } from "./data";
import { ipc } from "./ipc";
import {
  hints,
  ITEM_STATE,
  isActive,
  jobStatus,
  jobTitle,
  retryLabel,
  timeAgo,
} from "./logic";
import { ErrorBox, Progress } from "./ui";

export function Jobs(props: { jobId: string | null; go: (r: Route) => void }) {
  const jobs = useJobs();
  const [picked, pick] = useState(props.jobId);
  const { busy, error, run } = useAction();
  const list = jobs.data ?? [];
  const shown =
    list.find((j) => j.id === picked) ??
    list.find((j) => retryLabel(j)) ??
    list[0];
  return (
    <div className="space-y-4">
      <h1>작업</h1>
      <ErrorBox error={error ?? jobs.error} />
      {list.length === 0 ? (
        <p>
          아직 실행한 작업이 없습니다.{" "}
          <button
            type="button"
            className="link"
            onClick={() => props.go({ at: "import" })}
          >
            파일 가져오기
          </button>
        </p>
      ) : (
        <div className="panel max-h-80 overflow-y-auto p-0">
          <table className="table">
            <thead className="sticky top-0 bg-panel">
              <tr>
                <th>작업</th>
                <th>상태</th>
                <th className="w-48">진행</th>
                <th>시작</th>
                <th aria-label="할 수 있는 일" />
              </tr>
            </thead>
            <tbody>
              {list.map((job) => (
                <JobLine
                  key={job.id}
                  job={job}
                  on={job.id === shown?.id}
                  busy={busy}
                  pick={() => pick(job.id)}
                  run={run}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
      {shown && <Items key={shown.id} job={shown} go={props.go} />}
    </div>
  );
}

function JobLine(props: {
  job: Job;
  on: boolean;
  busy: boolean;
  pick: () => void;
  run: (action: () => Promise<unknown>) => void;
}) {
  const { job } = props;
  const progress = useProgress();
  const active = isActive(job.state);
  const done =
    active && progress?.job_id === job.id
      ? progress.done
      : job.succeeded + job.failed;
  const retry = retryLabel(job);
  return (
    <tr className={props.on ? "bg-key-soft" : ""}>
      <td>
        <button
          type="button"
          className="font-medium underline underline-offset-2"
          aria-pressed={props.on}
          onClick={props.pick}
        >
          {jobTitle(job)}
        </button>
      </td>
      <td>{jobStatus(job)}</td>
      <td>
        {done} / {job.total}
        {active && (
          <Progress done={done} total={job.total} label={jobTitle(job)} />
        )}
      </td>
      <td>{timeAgo(job.created_at)}</td>
      <td className="text-right">
        {active && (
          <button
            type="button"
            className="btn"
            disabled={props.busy}
            onClick={() => props.run(() => ipc.jobCancel(job.id))}
          >
            취소
          </button>
        )}
        {retry && (
          <button
            type="button"
            className="btn"
            disabled={props.busy}
            onClick={() => props.run(() => ipc.jobRetry(job.id))}
          >
            {retry}
          </button>
        )}
      </td>
    </tr>
  );
}

const SHOWN = 200;

function Items({ job, go }: { job: Job; go: (r: Route) => void }) {
  const items = useItems(job.id);
  const [all, setAll] = useState(false);
  const list = items.data ?? [];
  const done = list.filter((i) => i.state === "succeeded");
  const rest = list.filter((i) => i.state !== "succeeded");
  // 손대야 할 항목을 먼저 보여 준다.
  const shown = (all || rest.length === 0 ? [...rest, ...done] : rest).slice(
    0,
    SHOWN,
  );
  return (
    <section className="panel space-y-3">
      <h2>{jobTitle(job)}의 항목</h2>
      <ErrorBox error={items.error} />
      <table className="table">
        <thead>
          <tr>
            <th>항목</th>
            <th>상태</th>
            <th>이유와 할 일</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((item) => (
            <tr key={item.key}>
              <td>{item.label}</td>
              <td className="whitespace-nowrap">
                {ITEM_STATE[item.state]}
                {item.state === "failed" && `, 시도 ${item.attempts}회`}
              </td>
              <td>
                <ItemNote item={item} go={go} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {list.length > SHOWN && (
        <p className="text-soft">
          {list.length}개 가운데 {shown.length}개를 보여 줍니다.
        </p>
      )}
      {rest.length > 0 && done.length > 0 && (
        <button type="button" className="link" onClick={() => setAll(!all)}>
          {all ? "성공한 항목 숨기기" : `성공한 ${done.length}개 보기`}
        </button>
      )}
    </section>
  );
}

function ItemNote({ item, go }: { item: JobItem; go: (r: Route) => void }) {
  if (item.state !== "succeeded" && item.error)
    return `${item.error.message}. ${hints(item.error)}`;
  const made = item.output;
  const id =
    made?.kind === "import" || made?.kind === "revision" ? made.asset_id : null;
  if (!id) return item.reused ? "저장된 결과를 다시 썼습니다." : null;
  return (
    <button
      type="button"
      className="link"
      onClick={() => go({ at: "asset", ids: [id], index: 0, review: false })}
    >
      에셋 열기
    </button>
  );
}
