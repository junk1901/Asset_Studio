import { type ReactNode, useState } from "react";
import type { Screen } from "./app";
import type { AssetFilter } from "./bindings/AssetFilter";
import { NO_FILTER, useAction, useAssets, useJobs } from "./data";
import { ipc } from "./ipc";
import {
  isActive,
  isImage,
  jobStatus,
  jobTitle,
  RIGHTS,
  retryLabel,
} from "./logic";
import { PresetDialog, presetText, useProjectPreset } from "./preset";
import { ErrorBox, Thumb } from "./ui";

const WEEK = 7 * 86_400_000;

/** 조건에 맞는 에셋 ID 전부. */
async function allIds(filter: AssetFilter): Promise<string[]> {
  const ids: string[] = [];
  let after: string | null = null;
  do {
    const page = await ipc.assetList(filter, after);
    ids.push(...page.rows.map((r) => r.id));
    after = page.next;
  } while (after);
  return ids;
}

export function Home({ project, go }: Screen) {
  const of = (f: Partial<AssetFilter>) => ({
    ...NO_FILTER,
    project_id: project.id,
    ...f,
  });
  const all = useAssets(of({}));
  const review = useAssets(of({ state: "in_review" }));
  const unknown = useAssets(of({ rights: "unknown" }));
  const proof = useAssets(of({ rights: "review_required" }));
  const restricted = useAssets(of({ rights: "restricted" }));
  const jobs = useJobs();
  const preset = useProjectPreset(project);
  const [editing, setEditing] = useState(false);
  const { busy, error, run } = useAction();

  const doubtful = (
    [
      ["unknown", unknown.data?.total ?? 0],
      ["review_required", proof.data?.total ?? 0],
      ["restricted", restricted.data?.total ?? 0],
    ] as const
  ).filter(([, count]) => count > 0);
  const doubts = doubtful.reduce((sum, [, count]) => sum + count, 0);
  const failed = (jobs.data ?? []).filter(
    (j) =>
      j.project_id === project.id &&
      retryLabel(j) &&
      !isActive(j.state) &&
      Date.now() - j.created_at < WEEK,
  );
  const reviewing = review.data?.total ?? 0;
  const startReview = () =>
    run(async () => {
      const ids = await allIds(of({ state: "in_review" }));
      if (ids.length) go({ at: "asset", ids, index: 0, review: true });
    });

  return (
    <div className="space-y-4">
      <h1>지금 할 일</h1>
      <ErrorBox error={error ?? all.error ?? jobs.error} />
      {all.data?.total === 0 && (
        <section className="panel space-y-3">
          <h2>아직 에셋이 없습니다</h2>
          <p>그림 파일을 가져오면 원본을 보관하고 도트로 변환할 수 있습니다.</p>
          <button
            type="button"
            className="btn btn-go"
            onClick={() => go({ at: "import" })}
          >
            파일 가져오기
          </button>
        </section>
      )}
      <div className="grid grid-cols-[repeat(auto-fit,minmax(15rem,1fr))] gap-4 empty:hidden">
        {reviewing > 0 && (
          <Task
            title={`검토 대기 ${reviewing.toLocaleString()}개`}
            action="검토 시작"
            main
            disabled={busy}
            onClick={startReview}
          >
            <div className="grid grid-cols-3 gap-2">
              {review.data?.rows.slice(0, 3).map((r) => (
                <Thumb
                  key={r.id}
                  revisionId={r.revision_id}
                  format={r.format}
                  image={isImage(r)}
                  size={128}
                />
              ))}
            </div>
          </Task>
        )}
        {doubts > 0 && (
          <section className="panel space-y-3">
            <h2>권리 확인 필요 {doubts.toLocaleString()}개</h2>
            <p>출처나 증빙을 채워야 상업용으로 내보낼 수 있습니다.</p>
            <ul className="space-y-1">
              {doubtful.map(([rights, count]) => (
                <li key={rights}>
                  <button
                    type="button"
                    className="link"
                    onClick={() => go({ at: "library", rights })}
                  >
                    {RIGHTS[rights]} {count.toLocaleString()}개 보기
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
        {failed[0] && (
          <Task
            title={`끝나지 않은 작업 ${failed.length}개`}
            action="작업 열기"
            onClick={() => go({ at: "jobs", jobId: failed[0]?.id ?? null })}
          >
            <ul>
              {failed.slice(0, 3).map((j) => (
                <li key={j.id}>
                  {jobTitle(j)}: {jobStatus(j)}
                </li>
              ))}
            </ul>
          </Task>
        )}
      </div>
      {all.data &&
        all.data.total > 0 &&
        reviewing + doubts + failed.length === 0 && (
          <p>검토하거나 고칠 것이 없습니다.</p>
        )}
      <section className="panel space-y-3">
        <h2>프로젝트 규격</h2>
        <p>
          {preset
            ? `${preset.name}: ${presetText(preset.spec)}`
            : "변환하려면 캔버스 크기와 팔레트를 먼저 정해야 합니다."}
        </p>
        <button
          type="button"
          className={preset ? "btn" : "btn btn-go"}
          onClick={() => setEditing(true)}
        >
          {preset ? "규격 바꾸기" : "규격 정하기"}
        </button>
      </section>
      {editing && (
        <PresetDialog project={project} onClose={() => setEditing(false)} />
      )}
    </div>
  );
}

function Task(props: {
  title: string;
  action: string;
  main?: boolean;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <section className="panel flex flex-col items-start gap-3">
      <h2>{props.title}</h2>
      <div className="w-full flex-1">{props.children}</div>
      <button
        type="button"
        className={props.main ? "btn btn-go" : "btn"}
        disabled={props.disabled}
        onClick={props.onClick}
      >
        {props.action}
      </button>
    </section>
  );
}
