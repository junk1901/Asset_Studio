import { type Dispatch, type SetStateAction, useEffect, useState } from "react";
import { addBatch, type Screen } from "./app";
import type { Category } from "./bindings/Category";
import type { ImportReport } from "./bindings/ImportReport";
import type { JobItem } from "./bindings/JobItem";
import type { SourceInfo } from "./bindings/SourceInfo";
import { refresh, useAction, useItems, useJobs } from "./data";
import { ipc } from "./ipc";
import {
  CATEGORY,
  hints,
  ITEM_STATE,
  isActive,
  isPalette,
  mostUseful,
  notice,
  OUTCOME,
  onlyMade,
} from "./logic";
import { EMPTY_SOURCE, SourceFields } from "./source";
import { CheckBox, Choice, ErrorBox } from "./ui";

/** 한 번에 그리는 줄. 폴더에는 파일이 수천 개 있을 수 있다. */
const ROWS = 200;

/** 한 번에 고른 파일. 가져오기를 시작하면 작업 하나가 된다. */
export type Batch = { token: string; names: string[]; jobId: string | null };

export function ImportScreen(
  props: Screen & {
    batches: Batch[];
    setBatches: Dispatch<SetStateAction<Batch[]>>;
  },
) {
  const { project, go, batches, setBatches } = props;
  const [category, setCategory] = useState<Category>("character");
  const [source, setSource] = useState<SourceInfo>(EMPTY_SOURCE);
  const [keep, setKeep] = useState(false);
  const { busy, error, run } = useAction();
  const jobs = useJobs();
  /** 파일 하나만 가져오는 작업. 이 화면에서 시작한 것만 끝나면 바로 연다. */
  const [single, setSingle] = useState<string | null>(null);
  const made = onlyMade(useItems(single).data);
  useEffect(() => {
    if (made) go({ at: "asset", ids: [made], index: 0, review: false });
  }, [made, go]);

  const waiting = batches.filter((b) => b.jobId === null);
  const count = (list: Batch[]) =>
    list.reduce((sum, b) => sum + b.names.length, 0);
  const mine = (jobs.data ?? []).filter((j) =>
    batches.some((b) => b.jobId === j.id),
  );
  const failed = mine.filter((j) => j.state === "failed");
  const finished = mine.length > 0 && !mine.some((j) => isActive(j.state));

  const pick = (folder: boolean) =>
    run(async () => {
      const picked = await ipc.pickImport(folder);
      if (picked) setBatches((old) => addBatch(old, picked));
    });
  const start = () =>
    run(async () => {
      for (const batch of waiting) {
        const jobId = await ipc.importStart(batch.token, {
          project_id: project.id,
          category,
          source,
          keep_unreadable: keep,
        });
        if (count(waiting) === 1) setSingle(jobId);
        setBatches((old) =>
          old.map((b) => (b.token === batch.token ? { ...b, jobId } : b)),
        );
      }
    });
  const retry = () =>
    run(async () => {
      for (const job of failed) await ipc.jobRetry(job.id);
      await refresh();
    });

  return (
    <div className="space-y-4">
      <div className="flex items-center gap-3">
        <h1>{batches.length ? `파일 ${count(batches)}개` : "가져오기"}</h1>
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => pick(false)}
        >
          {waiting.length ? "파일 더 고르기" : "파일 고르기"}
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => pick(true)}
        >
          폴더 고르기
        </button>
      </div>
      <ErrorBox error={error} />
      <div className="grid grid-cols-[minmax(0,1fr)_18rem] items-start gap-4">
        <div className="space-y-4">
          <p className="rounded-sm border border-dashed border-soft p-4 text-soft">
            창 어디에나 파일, 폴더, ZIP을 끌어다 놓을 수 있습니다. 지도와 타일
            그림처럼 함께 쓰는 파일은 한 에셋으로 묶습니다. 원본 파일은 바꾸지
            않습니다.
          </p>
          {batches.length > 0 && (
            <table className="table">
              <thead>
                <tr>
                  <th>파일</th>
                  <th>결과</th>
                  <th>알릴 내용</th>
                </tr>
              </thead>
              <tbody>
                {batches.map((b) => (
                  <BatchRows key={b.token} batch={b} go={go} />
                ))}
              </tbody>
            </table>
          )}
          {finished && (
            <div className="flex gap-2">
              {failed.length > 0 && (
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={retry}
                >
                  실패한 항목 다시 시도
                </button>
              )}
              <button
                type="button"
                className="btn"
                onClick={() => go({ at: "library" })}
              >
                라이브러리에서 보기
              </button>
            </div>
          )}
        </div>
        <section className="panel space-y-4">
          <h2>공통 정보</h2>
          <Choice
            label="분류"
            value={category}
            options={CATEGORY}
            onChange={setCategory}
          />
          <SourceFields value={source} onChange={setSource} />
          <CheckBox checked={keep} onChange={setKeep}>
            읽지 못한 파일도 보관하기
          </CheckBox>
          <button
            type="button"
            className="btn btn-go w-full justify-center"
            disabled={busy || waiting.length === 0}
            onClick={start}
          >
            {waiting.length
              ? `${count(waiting)}개 가져오기`
              : "먼저 파일을 고르세요"}
          </button>
        </section>
      </div>
    </div>
  );
}

function BatchRows({ batch, go }: { batch: Batch; go: Screen["go"] }) {
  const items = useItems(batch.jobId);
  const lines = mostUseful(batch.names.length, ROWS, (i) => {
    const item = items.data?.[i];
    return Boolean(item?.error || (item && report(item)?.warnings.length));
  });
  const hidden = batch.names.length - lines.length;
  const rows = lines.map((i) => {
    const name = batch.names[i];
    const item = items.data?.[i];
    return (
      <tr key={i}>
        <td>{name}</td>
        <td className="whitespace-nowrap">{item && <Result item={item} />}</td>
        <td>{item && <Note item={item} go={go} />}</td>
      </tr>
    );
  });
  return (
    <>
      {rows}
      {hidden > 0 && (
        <tr>
          <td colSpan={3} className="text-soft">
            그 밖에 {hidden.toLocaleString()}개. 실패했거나 알릴 것이 있는
            줄부터 보여 줍니다.
          </td>
        </tr>
      )}
    </>
  );
}

const report = (item: JobItem): ImportReport | null =>
  item.output?.kind === "import" ? item.output : null;

function Result({ item }: { item: JobItem }) {
  const r = report(item);
  if (!r) return ITEM_STATE[item.state];
  if (r.outcome !== "imported" || r.grade !== "transform")
    return OUTCOME[r.outcome];
  return `${OUTCOME.imported}. ${isPalette(r.format) ? "규격에서 쓸 수 있음" : "변환 가능"}`;
}

function Note({ item, go }: { item: JobItem; go: Screen["go"] }) {
  const r = report(item);
  if (!r) return item.error && `${notice(item.error)}. ${hints(item.error)}`;
  const id = r.asset_id;
  const said =
    r.outcome === "duplicate"
      ? "내용이 같은 에셋이 이미 있습니다."
      : [...r.warnings, ...(r.error ? [r.error] : [])].map(notice).join(". ");
  return (
    <>
      {said}{" "}
      {id && (
        <button
          type="button"
          className="link"
          onClick={() =>
            go({ at: "asset", ids: [id], index: 0, review: false })
          }
        >
          열기
        </button>
      )}
    </>
  );
}
