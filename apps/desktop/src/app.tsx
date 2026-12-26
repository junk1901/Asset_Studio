import {
  Download,
  FolderInput,
  House,
  Images,
  ListChecks,
  Plus,
  Settings,
  Sparkles,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { AssetScreen } from "./asset";
import type { AppError } from "./bindings/AppError";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { AssetRow } from "./bindings/AssetRow";
import type { LibraryInfo } from "./bindings/LibraryInfo";
import type { Project } from "./bindings/Project";
import type { RightsState } from "./bindings/RightsState";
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
import { isActive, jobProgress, jobTitle } from "./logic";
import { SettingsScreen } from "./settings";
import { Dialog, ErrorBox, Progress, TextField } from "./ui";

export type Route =
  | { at: "home" }
  | { at: "import" }
  | { at: "generate" }
  /** `rights`를 주면 그 권리 상태만 거른 목록으로 연다. */
  | { at: "library"; rights?: RightsState }
  /** `review`면 결정할 때마다 다음 에셋으로 넘어간다. */
  | { at: "asset"; ids: string[]; index: number; review: boolean }
  /** 비우면 승인된 에셋을 모두 내보낸다. */
  | { at: "export"; revisionIds: string[] }
  | { at: "jobs"; jobId: string | null }
  | { at: "settings" };

/** 모든 화면이 받는 값. */
export type Screen = {
  project: Project;
  go: (route: Route) => void;
  /** 화면 위에 결과를 한 줄로 알린다. `undo`를 주면 "되돌리기"가 함께 나온다. */
  notify: (text: string, undo?: () => Promise<unknown>) => void;
};

type Notice = { text: string; undo?: () => Promise<unknown> };

const MENU = [
  ["home", "홈", House, { at: "home" }],
  ["import", "가져오기", FolderInput, { at: "import" }],
  ["generate", "그림 생성", Sparkles, { at: "generate" }],
  ["library", "라이브러리", Images, { at: "library" }],
  ["export", "내보내기", Download, { at: "export", revisionIds: [] }],
  ["jobs", "작업", ListChecks, { at: "jobs", jobId: null }],
  ["settings", "설정", Settings, { at: "settings" }],
] as const;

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
  const place = useRef({ scroll: 0, focus: 0 });
  const project = projects.find((p) => p.id === projectId) ?? projects[0];

  const go = useCallback(
    (next: Route) => {
      notify("");
      if (next.at === "library" && next.rights) {
        setFilter({ ...NO_FILTER, rights: next.rights });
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
  const active = route.at === "asset" ? "library" : route.at;
  return (
    <div className="grid h-full grid-cols-[12rem_1fr]">
      <nav className="flex min-h-0 flex-col border-r border-line py-3">
        <div className="mb-3 flex gap-1 px-3">
          <select
            className="field"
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
            className="btn px-1.5"
            aria-label="새 프로젝트"
            title="새 프로젝트"
            onClick={() => setCreating(true)}
          >
            <Plus size={16} aria-hidden />
          </button>
        </div>
        {MENU.map(([key, name, Icon, to]) => (
          <button
            key={key}
            type="button"
            aria-current={active === key ? "page" : undefined}
            className="flex items-center gap-2 border-l-3 border-transparent px-4 py-2 text-left hover:bg-panel aria-[current]:border-key aria-[current]:bg-panel aria-[current]:font-semibold"
            onClick={() =>
              go(to.at === "export" ? { ...to, revisionIds: [] } : to)
            }
          >
            <Icon size={17} aria-hidden />
            {name}
          </button>
        ))}
        <RunningJob go={go} />
      </nav>
      <main className="flex min-h-0 min-w-0 flex-col">
        <div aria-live="polite">
          {notice.text && (
            <p className="mx-5 mt-4 flex items-center gap-3 rounded-sm bg-key-soft px-3 py-2">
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
        <div className="min-h-0 flex-1 overflow-y-auto p-5">
          {route.at === "home" && <Home key={project.id} {...screen} />}
          {route.at === "import" && (
            <ImportScreen
              {...screen}
              batches={batches}
              setBatches={setBatches}
            />
          )}
          {route.at === "generate" && (
            <GenerateScreen key={project.id} {...screen} />
          )}
          {route.at === "library" && (
            <LibraryScreen
              key={project.id}
              {...screen}
              filter={{ ...filter, project_id: project.id }}
              setFilter={setFilter}
              selected={selected}
              setSelected={setSelected}
              place={place.current}
            />
          )}
          {route.at === "asset" && (
            <AssetScreen
              key={route.ids[route.index]}
              {...screen}
              route={route}
              unselect={(id) =>
                setSelected(
                  (old) => new Map([...old].filter(([other]) => other !== id)),
                )
              }
            />
          )}
          {route.at === "export" && (
            <ExportScreen {...screen} revisionIds={route.revisionIds} />
          )}
          {route.at === "settings" && <SettingsScreen {...screen} />}
          {route.at === "jobs" && <Jobs go={go} jobId={route.jobId} />}
        </div>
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

function RunningJob({ go }: { go: (r: Route) => void }) {
  const jobs = useJobs();
  const progress = useProgress();
  const job = jobs.data?.findLast((j) => isActive(j.state));
  if (!job) return null;
  const { done, total } = jobProgress(job, progress);
  return (
    <button
      type="button"
      className="mx-3 mt-auto space-y-1 rounded-sm border border-line bg-panel p-2 text-left"
      onClick={() => go({ at: "jobs", jobId: job.id })}
    >
      <span className="block">
        {jobTitle(job)}: {done} / {total}
      </span>
      <Progress done={done} total={total} label={jobTitle(job)} />
    </button>
  );
}
