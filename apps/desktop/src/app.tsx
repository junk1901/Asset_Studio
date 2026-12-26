import { Images, ListChecks, Plus, Settings, X } from "lucide-react";
import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { AssetScreen } from "./asset";
import type { AppError } from "./bindings/AppError";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { AssetRow } from "./bindings/AssetRow";
import type { LibraryInfo } from "./bindings/LibraryInfo";
import type { Picked } from "./bindings/Picked";
import type { Project } from "./bindings/Project";
import type { RevisionState } from "./bindings/RevisionState";
import {
  listenToJobs,
  NO_FILTER,
  refresh,
  useAction,
  useJobs,
  useLibrary,
  useProgress,
  useProjects,
} from "./data";
import { ExportScreen } from "./export";
import { GenerateScreen } from "./generate";
import { Home } from "./home";
import { type Batch, ImportScreen } from "./import";
import { ipc, onFilesDropped } from "./ipc";
import { Jobs } from "./jobs";
import { LibraryScreen } from "./library";
import {
  type Ask,
  isActive,
  jobProgress,
  jobTitle,
  type Step,
  stepAt,
} from "./logic";
import { SetsScreen } from "./sets";
import { SettingsScreen } from "./settings";
import { Dialog, ErrorBox, Progress, TextField } from "./ui";

export type Route =
  | { at: "home" }
  | { at: "import" }
  | { at: "generate" }
  /** 같은 대상을 여러 방향에서 본 그림의 묶음. */
  | { at: "sets" }
  /** `only`를 주면 그 조건으로 새로 거른 목록을, 아니면 보던 목록을 연다. */
  | { at: "library"; only?: Partial<AssetFilter> }
  /** `review`면 결정할 때마다 다음 에셋으로 넘어간다. */
  | { at: "asset"; ids: string[]; index: number; review: boolean }
  /** 비우면 쓰기로 한 에셋을 모두 내보낸다. */
  | { at: "export"; revisionIds: string[] }
  | { at: "jobs"; jobId: string | null }
  | { at: "settings" };

/** 파일이나 폴더를 골라 가져오기 화면을 연다. */
export type PickFiles = (folder: boolean) => Promise<void>;

/** 모든 화면이 받는 값. */
export type Screen = {
  project: Project;
  go: (route: Route) => void;
  /** 화면 위에 결과를 한 줄로 알린다. `undo`를 주면 "되돌리기"가 함께 나온다. */
  notify: (text: string, undo?: () => Promise<unknown>) => void;
};

type Notice = { text: string; undo?: () => Promise<unknown> };

const STEPS: [Step, string, Route][] = [
  ["import", "가져오기", { at: "import" }],
  ["make", "만들기", { at: "library", only: { state: "draft" } }],
  ["check", "확인하기", { at: "library", only: { state: "in_review" } }],
  ["export", "내보내기", { at: "export", revisionIds: [] }],
];
const MENU: [Route["at"], string, typeof Images, Route][] = [
  ["library", "모든 에셋", Images, { at: "library", only: {} }],
  ["jobs", "작업", ListChecks, { at: "jobs", jobId: null }],
  ["settings", "설정", Settings, { at: "settings" }],
];

export function App() {
  const library = useLibrary();
  const open = Boolean(library.data?.root);
  const projects = useProjects(open);
  if (library.error) return <ErrorBox error={library.error} />;
  if (!library.data || (open && !projects.data)) return null;
  if (!open) return <FirstRun info={library.data} />;
  return (
    <Shell
      key={library.data.root}
      root={library.data.root ?? ""}
      projects={(projects.data ?? []).filter((p) => p.archived_at === null)}
    />
  );
}

function FirstRun({ info }: { info: LibraryInfo }) {
  const { busy, error, run } = useAction();
  const pick = () =>
    run(async () => {
      const folder = await ipc.libraryPick();
      if (folder) await ipc.libraryCreate(folder.token);
    });
  return (
    <main className="grid h-full place-items-center p-6">
      <div className="panel max-w-xl space-y-4 p-8">
        <img src="/logo.png" alt="ATLAS STUDIO" className="h-24" />
        <h1>에셋을 보관할 폴더를 정하세요</h1>
        <p>
          가져온 원본은 이 폴더에 그대로 보관하고, 변환한 결과는 따로 쌓습니다.
          이미 만든 라이브러리 폴더를 고르면 그대로 엽니다.
        </p>
        <ErrorBox error={error ?? info.problem} />
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="btn btn-go"
            disabled={busy}
            onClick={() => run(() => ipc.libraryCreate(null))}
          >
            기본 위치에 만들기
          </button>
          <button type="button" className="btn" disabled={busy} onClick={pick}>
            다른 폴더 선택
          </button>
        </div>
        <p className="text-soft">기본 위치: {info.default_root}</p>
      </div>
    </main>
  );
}

function Shell({ root, projects }: { root: string; projects: Project[] }) {
  const memory = `project:${root}`;
  const [projectId, setProjectId] = useState(localStorage.getItem(memory));
  const [route, setRoute] = useState<Route>({ at: "home" });
  const [creating, setCreating] = useState(false);
  const [notice, setNotice] = useState<Notice>({ text: "" });
  const notify = useCallback<Screen["notify"]>(
    (text, undo) => setNotice({ text, undo }),
    [],
  );
  const [batches, setBatches] = useState<Batch[]>([]);
  // 상세를 보고 돌아왔을 때 목록이 그대로 있도록 여기에 둔다.
  const [filter, setFilter] = useState<AssetFilter>(NO_FILTER);
  const [selected, setSelected] = useState<Map<string, AssetRow>>(new Map());
  /** 내보낼 폴더. 화면을 옮겨도 앱을 끌 때까지 기억한다. */
  const [ask, setAsk] = useState<Ask>("make");
  const [info, setInfo] = useState(false);
  const [folder, setFolder] = useState<Picked | null>(null);
  const place = useRef({ scroll: 0, focus: 0 });
  const project = projects.find((p) => p.id === projectId) ?? projects[0];

  const go = useCallback(
    (next: Route) => {
      notify("");
      if (next.at === "library" && next.only) {
        setFilter({ ...NO_FILTER, ...next.only });
        setSelected(new Map());
        place.current = { scroll: 0, focus: 0 };
      }
      setRoute(next);
    },
    [notify],
  );
  const choose = (id: string) => {
    localStorage.setItem(memory, id);
    setProjectId(id);
    setSelected(new Map());
    setBatches([]);
    setFolder(null);
    place.current = { scroll: 0, focus: 0 };
    go({ at: "home" });
  };

  useEffect(() => {
    listenToJobs();
    const stop = onFilesDropped((picked) => {
      setBatches((old) => addBatch(old, picked));
      go({ at: "import" });
    });
    return () => {
      stop.then((f) => f());
    };
  }, [go]);

  if (!project)
    return (
      <main className="grid h-full place-items-center p-6">
        <div className="panel w-[28rem] space-y-4 p-8">
          <h1>첫 프로젝트를 만드세요</h1>
          <p>게임 하나를 프로젝트 하나로 만들면 그림 규격이 섞이지 않습니다.</p>
          <NewProject onDone={choose} />
        </div>
      </main>
    );

  const screen: Screen = { project, go, notify };
  const pick = async (folder: boolean) => {
    const picked = await ipc.pickImport(folder);
    if (!picked) return;
    setBatches((old) => addBatch(old, picked));
    go({ at: "import" });
  };
  const asset = route.at === "asset" ? (route.ids[route.index] ?? null) : null;
  return (
    <div className="flex h-full flex-col">
      <header className="grid h-15 shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-3 border-b border-line bg-panel px-4">
        <div className="flex min-w-0 items-center gap-2">
          <button
            type="button"
            className="shrink-0 rounded-md px-1"
            aria-label="처음으로"
            title="처음으로"
            onClick={() => go({ at: "home" })}
          >
            <img src="/logo.png" alt="" className="h-10" />
          </button>
          <select
            className="field w-40 shrink"
            aria-label="프로젝트"
            value={project.id}
            onChange={(e) => choose(e.target.value)}
          >
            {projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="btn btn-bare px-2"
            aria-label="새 프로젝트"
            title="새 프로젝트"
            onClick={() => setCreating(true)}
          >
            <Plus size={18} aria-hidden />
          </button>
        </div>
        <Steps
          at={route.at}
          state={
            route.at === "asset"
              ? ask === "make"
                ? "draft"
                : "in_review"
              : filter.deleted
                ? null
                : filter.state
          }
          go={go}
        />
        <nav aria-label="그 밖의 화면" className="flex justify-end">
          {MENU.map(([key, name, Icon, to]) => (
            <button
              key={key}
              type="button"
              aria-label={name}
              title={name}
              aria-current={route.at === key ? "page" : undefined}
              className="relative flex h-9 items-center gap-2 rounded-md px-2.5 text-mid hover:bg-raised hover:text-ink aria-[current]:text-ink"
              onClick={() => go(to)}
            >
              <Icon size={18} aria-hidden />
              <span className="hidden whitespace-nowrap min-[1200px]:inline">
                {name}
              </span>
              {key === "jobs" && <RunningJob />}
            </button>
          ))}
        </nav>
      </header>
      <main className="flex min-h-0 flex-1 flex-col">
        <div aria-live="polite">
          {notice.text && (
            <p className="flex items-center gap-3 border-b border-line bg-raised px-5 py-2">
              <span className="flex-1">{notice.text}</span>
              {notice.undo && (
                <button
                  type="button"
                  className="btn"
                  onClick={() =>
                    notice
                      .undo?.()
                      .then(() => notify("되돌렸습니다"))
                      .catch((e: AppError) => notify(e.message))
                      .finally(refresh)
                  }
                >
                  되돌리기
                </button>
              )}
              <button
                type="button"
                aria-label="알림 닫기"
                onClick={() => notify("")}
              >
                <X size={16} aria-hidden />
              </button>
            </p>
          )}
        </div>
        {route.at === "asset" ? (
          <AssetScreen
            key={asset}
            {...screen}
            onAsk={setAsk}
            info={info}
            setInfo={setInfo}
            route={route}
            unselect={(id) =>
              setSelected(
                (old) => new Map([...old].filter(([other]) => other !== id)),
              )
            }
          />
        ) : (
          <div className="min-h-0 flex-1 overflow-y-auto">
            <div
              className={`mx-auto max-w-[100rem] px-7 py-5 ${route.at === "library" ? "h-full" : ""}`}
            >
              {route.at === "home" && (
                <Home key={project.id} {...screen} pick={pick} />
              )}
              {route.at === "import" && (
                <ImportScreen
                  {...screen}
                  pick={pick}
                  batches={batches}
                  setBatches={setBatches}
                />
              )}
              {route.at === "generate" && (
                <GenerateScreen key={project.id} {...screen} />
              )}
              {route.at === "sets" && (
                <SetsScreen key={project.id} {...screen} />
              )}
              {route.at === "library" && (
                <LibraryScreen
                  key={project.id}
                  {...screen}
                  pick={pick}
                  filter={{ ...filter, project_id: project.id }}
                  setFilter={setFilter}
                  selected={selected}
                  setSelected={setSelected}
                  place={place.current}
                />
              )}
              {route.at === "export" && (
                <ExportScreen
                  {...screen}
                  revisionIds={route.revisionIds}
                  folder={folder}
                  setFolder={setFolder}
                />
              )}
              {route.at === "settings" && <SettingsScreen {...screen} />}
              {route.at === "jobs" && <Jobs go={go} jobId={route.jobId} />}
            </div>
          </div>
        )}
      </main>
      {creating && (
        <Dialog title="새 프로젝트" onClose={() => setCreating(false)}>
          <NewProject
            onDone={(id) => {
              setCreating(false);
              choose(id);
            }}
          />
        </Dialog>
      )}
    </div>
  );
}

/** 아직 시작하지 않은 목록에는 더하고, 이미 가져온 목록은 새로 시작한다. */
export const addBatch = (
  old: Batch[],
  picked: { token: string; names: string[] },
): Batch[] => [
  ...(old.some((b) => b.jobId === null) ? old : []),
  { ...picked, jobId: null },
];

function NewProject({ onDone }: { onDone: (id: string) => void }) {
  const [name, setName] = useState("");
  const { busy, error, run } = useAction();
  return (
    <form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault();
        run(async () => onDone((await ipc.projectCreate(name, "")).id));
      }}
    >
      <TextField label="프로젝트 이름" value={name} onChange={setName} />
      <ErrorBox error={error} />
      <button
        type="submit"
        className="btn btn-go"
        disabled={busy || !name.trim()}
      >
        프로젝트 만들기
      </button>
    </form>
  );
}

/** 가져오기부터 내보내기까지의 순서. 지금 하는 일을 밝게 보여 준다. */
function Steps(props: {
  at: Route["at"];
  /** 보고 있는 에셋이나 거른 목록의 상태. */
  state: RevisionState | null;
  go: (r: Route) => void;
}) {
  const now = stepAt(props.at, props.state);
  return (
    <nav aria-label="순서" className="flex items-center">
      {STEPS.map(([key, name, to], i) => (
        <Fragment key={key}>
          {i > 0 && (
            <span className="mx-1 hidden h-px w-6 bg-[#3a414d] min-[1100px]:block" />
          )}
          <button
            type="button"
            aria-label={name}
            aria-current={now === key ? "step" : undefined}
            className="group flex h-10 items-center gap-2.5 rounded-full py-1.5 pr-4 pl-2 whitespace-nowrap text-soft hover:text-ink aria-[current]:bg-raised aria-[current]:font-semibold aria-[current]:text-ink"
            onClick={() => props.go(to)}
          >
            <span className="grid size-6.5 place-items-center rounded-full border border-[#525866] text-[13px] group-aria-[current]:border-key group-aria-[current]:bg-key group-aria-[current]:text-ground">
              {i + 1}
            </span>
            {name}
          </button>
        </Fragment>
      ))}
    </nav>
  );
}

/** 도는 작업이 있으면 "작업" 아래에 얼마나 했는지 보여 준다. */
function RunningJob() {
  const jobs = useJobs();
  const progress = useProgress();
  const job = jobs.data?.findLast((j) => isActive(j.state));
  if (!job) return null;
  const { done, total } = jobProgress(job, progress);
  const label = `${jobTitle(job)}: ${done} / ${total}`;
  return (
    <span className="absolute inset-x-2 bottom-0" title={label}>
      <Progress done={done} total={total} label={label} />
    </span>
  );
}
