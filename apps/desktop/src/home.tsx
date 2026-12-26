import { FolderInput, Sparkles } from "lucide-react";
import { type ReactNode, useState } from "react";
import type { PickFiles, Screen } from "./app";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { AssetRow } from "./bindings/AssetRow";
import type { RevisionState } from "./bindings/RevisionState";
import { allIds, NO_FILTER, useAction, useAssets, useJobs } from "./data";
import {
  isActive,
  jobStatus,
  jobTitle,
  makeable,
  RIGHTS,
  retryLabel,
} from "./logic";
import { PresetDialog, presetText, useProjectPreset } from "./preset";
import { CardBody, ErrorBox } from "./ui";

const WEEK = 7 * 86_400_000;
/** 한 줄에 보여 주는 에셋. 더 있으면 목록으로 간다. */
const SHOWN = 6;

/** 확인할 것을 처음부터 하나씩 연다. */
export async function checkAll(project: Screen["project"], go: Screen["go"]) {
  const ids = await allIds({
    ...NO_FILTER,
    project_id: project.id,
    state: "in_review",
  });
  if (ids.length) go({ at: "asset", ids, index: 0, review: true });
}

export function Home({ project, go, pick }: Screen & { pick: PickFiles }) {
  const of = (f: Partial<AssetFilter>) => ({
    ...NO_FILTER,
    project_id: project.id,
    ...f,
  });
  const all = useAssets(of({}));
  const drafts = useAssets(of({ state: "draft" }));
  const review = useAssets(of({ state: "in_review" }));
  const approved = useAssets(of({ state: "approved" }));
  const unknown = useAssets(of({ rights: "unknown" }));
  const proof = useAssets(of({ rights: "review_required" }));
  const restricted = useAssets(of({ rights: "restricted" }));
  const jobs = useJobs();
  const preset = useProjectPreset(project);
  const [editing, setEditing] = useState(false);
  const { busy, error, run } = useAction();

  // 취미라고 답한 프로젝트에는 권리를 채우라고 하지 않는다.
  const hobby =
    localStorage.getItem(`usage:${project.id}`) === "non_commercial";
  const doubtful = (
    [
      ["unknown", unknown.data?.total ?? 0],
      ["review_required", proof.data?.total ?? 0],
      ["restricted", restricted.data?.total ?? 0],
    ] as const
  ).filter(([, count]) => count > 0 && !hobby);
  const failed = (jobs.data ?? []).filter(
    (j) =>
      j.project_id === project.id &&
      retryLabel(j) &&
      !isActive(j.state) &&
      Date.now() - j.created_at < WEEK,
  );
  // ponytail: 첫 쪽에서만 고른다. 팔레트만 한 쪽 가득하면 만들 것이 안 보인다.
  const raw = drafts.data?.rows.filter(makeable) ?? [];
  const waiting = review.data?.total ?? 0;
  const ready = approved.data?.total ?? 0;

  return (
    <div className="space-y-6">
      <h1 className="sr-only">지금 할 일</h1>
      <div className="flex flex-wrap gap-3">
        <button
          type="button"
          className="flex min-h-14 flex-1 items-center gap-3 rounded-lg border border-dashed border-[#525866] px-5 text-left text-mid hover:border-ink hover:text-ink"
          disabled={busy}
          aria-label="파일 가져오기"
          onClick={() => run(() => pick(false))}
        >
          <FolderInput size={20} aria-hidden className="shrink-0" />
          그림, 3D 모델, 소리 파일을 여기에 끌어다 놓거나 눌러서 고르세요
        </button>
        <button
          type="button"
          className="btn min-h-14 px-5"
          onClick={() => go({ at: "generate" })}
        >
          <Sparkles size={18} aria-hidden />
          AI로 그림 만들기
        </button>
      </div>
      <ErrorBox error={error ?? all.error ?? jobs.error} />
      {all.data?.total === 0 && (
        <section className="grid place-items-center gap-2 py-16 text-center">
          <h2 className="text-lg">아직 에셋이 없습니다</h2>
          <p className="text-soft">
            파일을 하나 가져오면 무엇을 만들 수 있는지 여기에서 알려 드립니다.
            원본 파일은 바꾸지 않습니다.
          </p>
        </section>
      )}
      {failed[0] && (
        <section className="panel flex flex-wrap items-center gap-3">
          <h2>끝나지 않은 작업 {failed.length}개</h2>
          <span className="text-soft">
            {failed
              .slice(0, 3)
              .map((j) => `${jobTitle(j)}: ${jobStatus(j)}`)
              .join(", ")}
          </span>
          <button
            type="button"
            className="btn ml-auto"
            onClick={() => go({ at: "jobs", jobId: failed[0]?.id ?? null })}
          >
            작업 열기
          </button>
        </section>
      )}
      <Group
        title="게임에 쓸 그림을 만들 수 있어요"
        about="하나를 열면 무엇을 만들지 물어봅니다."
        rows={raw}
        // 만들 수 없는 파일도 섞여 있을 수 있어 개수는 적지 않는다.
        more={raw.length > SHOWN}
        state="draft"
        go={go}
      />
      <Group
        title={`마음에 드는지 봐 주세요, ${waiting.toLocaleString()}개`}
        about="쓸 것을 고르면 내보낼 수 있습니다."
        rows={review.data?.rows ?? []}
        more={waiting > SHOWN}
        state="in_review"
        go={go}
      >
        <button
          type="button"
          className="btn btn-go"
          disabled={busy}
          onClick={() => run(() => checkAll(project, go))}
        >
          하나씩 확인하기
        </button>
      </Group>
      <Group
        title={`게임으로 보낼 준비가 됐어요, ${ready.toLocaleString()}개`}
        about="고른 폴더에 한 번에 저장합니다."
        rows={approved.data?.rows ?? []}
        more={ready > SHOWN}
        state="approved"
        go={go}
      >
        <button
          type="button"
          className={waiting ? "btn" : "btn btn-go"}
          onClick={() => go({ at: "export", revisionIds: [] })}
        >
          폴더로 내보내기
        </button>
      </Group>
      <div className="divide-y divide-line border-y border-line">
        {doubtful.length > 0 && (
          <section className="flex flex-wrap items-center gap-x-4 gap-y-1 py-3">
            <h2>출처를 확인할 에셋</h2>
            <span className="text-soft">
              파는 게임에 넣으려면 채워야 합니다. 취미라면 그냥 두어도 됩니다.
            </span>
            <span className="ml-auto flex flex-wrap gap-4">
              {doubtful.map(([rights, count]) => (
                <button
                  key={rights}
                  type="button"
                  className="link"
                  onClick={() => go({ at: "library", only: { rights } })}
                >
                  {RIGHTS[rights]} {count.toLocaleString()}개 보기
                </button>
              ))}
            </span>
          </section>
        )}
        <section className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3">
          <h2>프로젝트 규격</h2>
          <span className="text-soft">
            {preset
              ? `${preset.name}: ${presetText(preset.spec)}`
              : "만들 그림의 크기와 보는 방향입니다. 도트로 바꾸려면 먼저 정해야 합니다."}
          </span>
          <button
            type="button"
            className={`btn ml-auto ${preset ? "" : "btn-go"}`}
            onClick={() => setEditing(true)}
          >
            {preset ? "규격 바꾸기" : "규격 정하기"}
          </button>
        </section>
      </div>
      {editing && (
        <PresetDialog project={project} onClose={() => setEditing(false)} />
      )}
    </div>
  );
}

/** 다음에 할 일이 같은 에셋 한 줄. 없으면 보이지 않는다. */
function Group(props: {
  title: string;
  about: string;
  rows: AssetRow[];
  more: boolean;
  state: RevisionState;
  go: Screen["go"];
  children?: ReactNode;
}) {
  const { rows, state, go } = props;
  if (!rows.length) return null;
  const ids = rows.map((r) => r.id);
  return (
    <section className="space-y-3" aria-label={props.title}>
      <div className="flex min-h-9 flex-wrap items-center gap-x-3 gap-y-2">
        <h2 className="text-base">{props.title}</h2>
        <span className="text-soft">{props.about}</span>
        <span className="ml-auto flex items-center gap-4">
          {props.more && (
            <button
              type="button"
              className="link"
              onClick={() => go({ at: "library", only: { state } })}
            >
              모두 보기
            </button>
          )}
          {props.children}
        </span>
      </div>
      <div className="grid grid-cols-6 gap-3">
        {rows.slice(0, SHOWN).map((row, index) => (
          <button
            key={row.id}
            type="button"
            className="card"
            onClick={() =>
              go({ at: "asset", ids, index, review: state === "in_review" })
            }
          >
            <CardBody row={row} wide />
          </button>
        ))}
      </div>
    </section>
  );
}
