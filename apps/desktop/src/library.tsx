import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  type Dispatch,
  type KeyboardEvent,
  type SetStateAction,
  useEffect,
  useRef,
  useState,
} from "react";
import type { Screen } from "./app";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { AssetRow } from "./bindings/AssetRow";
import type { Category } from "./bindings/Category";
import type { RevisionState } from "./bindings/RevisionState";
import type { RightsState } from "./bindings/RightsState";
import { NO_FILTER, useAction } from "./data";
import { ipc } from "./ipc";
import {
  CATEGORY,
  deletedText,
  isImage,
  isSoundRow,
  keepsSize,
  moveFocus,
  RIGHTS,
  rowStatus,
  STATE,
} from "./logic";
import { PresetDialog } from "./preset";
import { PackDialog } from "./sheet";
import { OggDialog } from "./sound";
import { SourceDialog } from "./source";
import { TagDialog } from "./tags";
import { Choice, ErrorBox, Status, Thumb, useSize } from "./ui";

const TILE = 150;
const GAP = 10;
const CAPTION = 64;

export function LibraryScreen(
  props: Screen & {
    filter: AssetFilter;
    setFilter: (f: AssetFilter) => void;
    selected: Map<string, AssetRow>;
    setSelected: Dispatch<SetStateAction<Map<string, AssetRow>>>;
    /** 상세에서 돌아왔을 때 이어서 볼 자리. */
    place: { scroll: number; focus: number };
  },
) {
  const { project, go, notify, filter, setFilter, selected, setSelected } =
    props;
  const assets = useInfiniteQuery({
    queryKey: ["assets", "all", filter],
    queryFn: ({ pageParam }) => ipc.assetList(filter, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.next,
    // 글자를 칠 때마다 목록이 비었다 차지 않게 한다.
    placeholderData: keepPreviousData,
  });
  const rows = assets.data?.pages.flatMap((p) => p.rows) ?? [];
  const total = assets.data?.pages[0]?.total ?? 0;
  const [dialog, setDialog] = useState<
    "source" | "preset" | "sheet" | "ogg" | "tags" | null
  >(null);
  const { busy, error, run } = useAction();
  const filtered = Boolean(
    filter.category ||
      filter.rights ||
      filter.state ||
      filter.deleted ||
      filter.text?.trim(),
  );
  const change = (f: Partial<AssetFilter>) => {
    Object.assign(props.place, { scroll: 0, focus: 0 });
    // 지운 것과 아닌 것은 할 수 있는 일이 달라 함께 고르지 않는다.
    if ((f.deleted ?? filter.deleted) !== filter.deleted) clear();
    setFilter({ ...filter, ...f });
  };
  const open = (index: number) =>
    go({ at: "asset", ids: rows.map((r) => r.id), index, review: false });

  const picked = [...selected.values()];
  const images = picked.filter(isImage);
  const sounds = picked.filter(isSoundRow);
  const approved = picked.filter((r) => r.state === "approved");
  const clear = () => setSelected(new Map());
  const remove = (deleted: boolean) =>
    run(async () => {
      const ids = picked.map((r) => r.id);
      await ipc.assetDelete(ids, deleted);
      clear();
      if (deleted)
        notify(deletedText(ids.length), () => ipc.assetDelete(ids, false));
      else notify(`에셋 ${ids.length}개를 되살렸습니다`);
    });
  const convert = () => {
    const preset = project.preset_revision_id;
    if (!preset) return setDialog("preset");
    run(async () => {
      const recipe = await ipc.pipelineRecipe(preset);
      await ipc.pipelineRun(
        project.id,
        images.map((r) => r.base_id),
        recipe,
      );
      clear();
      const large = images.some((r) => keepsSize(r.category));
      notify(
        `${images.length}개를 변환합니다. 끝나면 검토 대기가 됩니다.${
          large
            ? " 모두 규격 크기로 줄입니다. 배경이나 건물의 크기를 지키려면 하나씩 열어서 바꾸세요."
            : ""
        }`,
      );
    });
  };

  return (
    <div className="flex h-full flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <h1 className="mr-2">
          {filter.deleted ? "지운 에셋" : "에셋"} {total.toLocaleString()}개
        </h1>
        <input
          type="search"
          className="field w-56"
          aria-label="이름이나 태그 찾기"
          placeholder="이름이나 태그 찾기"
          value={filter.text ?? ""}
          onChange={(e) => change({ text: e.target.value || null })}
        />
        <Choice
          inline
          label="분류"
          value={filter.category ?? ""}
          options={{ "": "전체", ...CATEGORY }}
          onChange={(v) => change({ category: (v || null) as Category | null })}
        />
        <Choice
          inline
          label="상태"
          value={filter.deleted ? "deleted" : (filter.state ?? "")}
          options={{ "": "전체", ...STATE, deleted: "지운 것" }}
          onChange={(v) =>
            change({
              deleted: v === "deleted",
              state: v in STATE ? (v as RevisionState) : null,
            })
          }
        />
        <Choice
          inline
          label="권리"
          value={filter.rights ?? ""}
          options={{ "": "전체", ...RIGHTS }}
          onChange={(v) =>
            change({ rights: (v || null) as RightsState | null })
          }
        />
        {filtered && (
          <button
            type="button"
            className="link"
            onClick={() => change(NO_FILTER)}
          >
            조건 지우기
          </button>
        )}
      </div>
      <ErrorBox error={error ?? assets.error} />
      {assets.data && total === 0 ? (
        <p>
          {filtered
            ? "조건에 맞는 에셋이 없습니다. "
            : "아직 에셋이 없습니다. "}
          <button
            type="button"
            className="link"
            onClick={() =>
              filtered ? change(NO_FILTER) : go({ at: "import" })
            }
          >
            {filtered ? "조건 지우기" : "파일 가져오기"}
          </button>
        </p>
      ) : (
        <Grid
          // 조건이 바뀌면 새 목록이다. 자리와 초점을 처음부터 시작한다.
          key={JSON.stringify(filter)}
          rows={rows}
          total={total}
          selected={selected}
          setSelected={setSelected}
          place={props.place}
          open={open}
          more={assets.hasNextPage && !assets.isFetching}
          loadMore={assets.fetchNextPage}
        />
      )}
      {picked.length > 0 && filter.deleted && (
        <div className="panel flex flex-wrap items-center gap-2 p-3">
          <strong className="mr-2">{picked.length}개 선택</strong>
          <button
            type="button"
            className="btn btn-go"
            disabled={busy}
            onClick={() => remove(false)}
          >
            되살리기
          </button>
          <button type="button" className="link ml-auto" onClick={clear}>
            선택 해제
          </button>
        </div>
      )}
      {picked.length > 0 && !filter.deleted && (
        <div className="panel flex flex-wrap items-center gap-2 p-3">
          <strong className="mr-2">{picked.length}개 선택</strong>
          <button
            type="button"
            className="btn btn-go"
            disabled={busy || images.length === 0}
            onClick={convert}
          >
            {images.length === picked.length
              ? "프리셋으로 변환"
              : `그림 ${images.length}개 변환`}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy || images.length < 2}
            onClick={() => setDialog("sheet")}
          >
            시트로 묶기
          </button>
          {sounds.length > 0 && (
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => setDialog("ogg")}
            >
              소리 {sounds.length}개를 OGG로
            </button>
          )}
          <button
            type="button"
            className="btn"
            onClick={() => setDialog("source")}
          >
            출처와 라이선스 지정
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => setDialog("tags")}
          >
            태그
          </button>
          <button
            type="button"
            className="btn"
            disabled={approved.length === 0}
            onClick={() =>
              go({
                at: "export",
                revisionIds: approved.map((r) => r.revision_id),
              })
            }
          >
            {approved.length === picked.length
              ? "내보내기"
              : `승인된 ${approved.length}개 내보내기`}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => remove(true)}
          >
            지우기
          </button>
          <button type="button" className="link ml-auto" onClick={clear}>
            선택 해제
          </button>
        </div>
      )}
      {dialog === "source" && (
        <SourceDialog
          assetIds={picked.map((r) => r.id)}
          onClose={() => setDialog(null)}
          onSaved={(text) => {
            setDialog(null);
            clear();
            notify(text);
          }}
        />
      )}
      {dialog === "tags" && (
        <TagDialog
          rows={picked}
          onClose={() => setDialog(null)}
          onSaved={() => {
            setDialog(null);
            clear();
            notify(`에셋 ${picked.length}개의 태그를 바꿨습니다`);
          }}
        />
      )}
      {dialog === "sheet" && (
        <PackDialog
          project={project}
          rows={images}
          onClose={() => setDialog(null)}
          onStarted={() => {
            setDialog(null);
            clear();
            notify(`그림 ${images.length}개를 시트로 묶습니다.`);
          }}
        />
      )}
      {dialog === "ogg" && (
        <OggDialog
          project={project}
          rows={sounds}
          onClose={() => setDialog(null)}
          onStarted={() => {
            setDialog(null);
            clear();
            notify(
              `소리 ${sounds.length}개를 OGG로 바꿉니다. 끝나면 검토 대기가 됩니다.`,
            );
          }}
        />
      )}
      {dialog === "preset" && (
        <PresetDialog project={project} onClose={() => setDialog(null)} />
      )}
    </div>
  );
}

/** 보이는 줄만 그리는 그림 목록. 초점은 목록 하나에 두고 방향키로 옮긴다. */
function Grid(props: {
  rows: AssetRow[];
  total: number;
  selected: Map<string, AssetRow>;
  setSelected: Dispatch<SetStateAction<Map<string, AssetRow>>>;
  place: { scroll: number; focus: number };
  open: (index: number) => void;
  more: boolean;
  loadMore: () => void;
}) {
  const { rows, total, selected, setSelected, place, open } = props;
  const [box, { width }] = useSize<HTMLDivElement>();
  const [focus, setFocus] = useState(place.focus);
  const anchor = useRef(place.focus);
  const columns = Math.max(1, Math.floor((width + GAP) / (TILE + GAP)));
  const tile = (width - GAP * (columns - 1)) / columns;
  const lines = useVirtualizer({
    count: Math.ceil(total / columns),
    getScrollElement: () => box.current,
    estimateSize: () => tile + CAPTION + GAP,
    initialOffset: place.scroll,
    overscan: 2,
  });
  // biome-ignore lint/correctness/useExhaustiveDependencies: 폭이 바뀌면 줄 높이를 다시 잰다
  useEffect(() => lines.measure(), [tile]);

  const visible = lines.getVirtualItems();
  const last = ((visible.at(-1)?.index ?? 0) + 1) * columns;
  const { more, loadMore } = props;
  useEffect(() => {
    if (more && last >= rows.length) loadMore();
  }, [more, loadMore, last, rows.length]);

  const toggle = (index: number, range: boolean) => {
    const [from, to] = range
      ? [Math.min(anchor.current, index), Math.max(anchor.current, index)]
      : [index, index];
    const touched = rows.slice(from, to + 1);
    setSelected((old) => {
      const next = new Map(old);
      for (const row of touched) {
        if (!range && next.has(row.id)) next.delete(row.id);
        else next.set(row.id, row);
      }
      return next;
    });
    anchor.current = index;
    move(index);
  };
  const move = (index: number) => {
    place.focus = index;
    setFocus(index);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Enter") return rows[focus] && open(focus);
    if (e.key === " ") {
      e.preventDefault();
      return toggle(focus, e.shiftKey);
    }
    const next = moveFocus(focus, e.key, columns, total);
    if (next === null) return;
    e.preventDefault();
    move(next);
    lines.scrollToIndex(Math.floor(next / columns));
  };

  return (
    <div
      ref={box}
      role="listbox"
      tabIndex={0}
      aria-label="에셋 목록"
      aria-multiselectable
      aria-activedescendant={rows[focus] && `asset-${rows[focus].id}`}
      className="group min-h-0 flex-1 overflow-y-scroll"
      onKeyDown={onKey}
      onScroll={(e) => {
        place.scroll = e.currentTarget.scrollTop;
      }}
    >
      <div className="relative" style={{ height: lines.getTotalSize() }}>
        {width > 0 &&
          visible.map((line) =>
            Array.from({ length: columns }, (_, column) => {
              const index = line.index * columns + column;
              const row = rows[index];
              if (index >= total) return null;
              const style = {
                top: line.start,
                left: column * (tile + GAP),
                width: tile,
                height: tile + CAPTION,
              };
              if (!row)
                return (
                  <div
                    key={index}
                    className="absolute border border-line"
                    style={style}
                  />
                );
              const on = selected.has(row.id);
              return (
                // biome-ignore lint/a11y/useKeyWithClickEvents: 키보드는 목록이 처리한다
                <div
                  key={row.id}
                  id={`asset-${row.id}`}
                  role="option"
                  tabIndex={-1}
                  aria-selected={on}
                  aria-posinset={index + 1}
                  aria-setsize={total}
                  className={`absolute cursor-pointer overflow-hidden border p-1.5 select-none ${
                    on
                      ? "border-transparent bg-key-soft"
                      : "border-line bg-panel"
                  } ${index === focus ? "group-focus-visible:border-ink" : ""}`}
                  style={style}
                  onClick={(e) => {
                    box.current?.focus({ preventScroll: true });
                    toggle(index, e.shiftKey);
                  }}
                  onDoubleClick={() => open(index)}
                >
                  {on && (
                    <span className="marquee pointer-events-none absolute inset-0 z-1" />
                  )}
                  <Thumb
                    key={row.revision_id}
                    revisionId={row.revision_id}
                    file={row}
                  />
                  <span className="mt-1.5 block truncate font-medium">
                    {row.name}
                  </span>
                  <Status state={row.state} rights={row.rights}>
                    {rowStatus(row)}
                  </Status>
                </div>
              );
            }),
          )}
      </div>
    </div>
  );
}
