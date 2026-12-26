// 여러 화면이 함께 쓰는 부품.
import {
  Ban,
  Check,
  CircleAlert,
  CircleDashed,
  Clock,
  ShieldQuestion,
  X,
} from "lucide-react";
import {
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { RevisionState } from "./bindings/RevisionState";
import type { RightsState } from "./bindings/RightsState";
import { thumbUrl } from "./ipc";
import { hints, isImage, kindOf, rowStatus, thumbable } from "./logic";

export function ErrorBox({ error }: { error: AppError | null | undefined }) {
  if (!error) return null;
  return (
    <div role="alert" className="rounded-lg border border-bad/40 bg-bad/12 p-3">
      <p className="flex gap-2 font-medium text-bad">
        <CircleAlert size={18} aria-hidden className="shrink-0" />
        {error.message}
      </p>
      <p>{hints(error)}</p>
      {error.detail && (
        <details
          className="mt-1 text-soft"
          open={error.actions.includes("edit_input")}
        >
          <summary>자세히</summary>
          <p className="select-text">{error.detail}</p>
        </details>
      )}
    </div>
  );
}

export function Labeled(props: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    // biome-ignore lint/a11y/noLabelWithoutControl: 입력 칸은 children으로 들어온다
    <label className="block">
      <span className="mb-1 block font-medium">{props.label}</span>
      {props.children}
      {props.hint && <span className="mt-1 block text-soft">{props.hint}</span>}
    </label>
  );
}

export function TextField(props: {
  label: string;
  hint?: string;
  value: string;
  onChange: (value: string) => void;
  type?: "text" | "number" | "url" | "password";
  placeholder?: string;
}) {
  return (
    <Labeled label={props.label} hint={props.hint}>
      <input
        className="field"
        type={props.type ?? "text"}
        autoComplete="off"
        placeholder={props.placeholder}
        value={props.value}
        onChange={(e) => props.onChange(e.target.value)}
      />
    </Labeled>
  );
}

/** `options`의 키가 값이고 내용이 보이는 이름이다. */
export function Choice<T extends string>(props: {
  label: string;
  value: T;
  options: Partial<Record<T, string>>;
  onChange: (value: T) => void;
  hint?: string;
  inline?: boolean;
}) {
  const select = (
    <select
      className={props.inline ? "field w-auto" : "field"}
      aria-label={props.inline ? props.label : undefined}
      value={props.value}
      onChange={(e) => props.onChange(e.target.value as T)}
    >
      {Object.entries<string | undefined>(props.options).map(([key, name]) => (
        <option key={key} value={key}>
          {props.inline ? `${props.label}: ${name}` : name}
        </option>
      ))}
    </select>
  );
  if (props.inline) return select;
  return (
    <Labeled label={props.label} hint={props.hint}>
      {select}
    </Labeled>
  );
}

export function CheckBox(props: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  children: ReactNode;
}) {
  return (
    <label className="flex items-start gap-2">
      <input
        type="checkbox"
        className="mt-0.5 size-4 shrink-0 accent-key"
        checked={props.checked}
        onChange={(e) => props.onChange(e.target.checked)}
      />
      <span>{props.children}</span>
    </label>
  );
}

export function Dialog(props: {
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => ref.current?.showModal(), []);
  return (
    <dialog
      ref={ref}
      aria-label={props.title}
      onClose={props.onClose}
      className="m-auto max-h-[90vh] w-[34rem] overflow-y-auto rounded-xl border border-edge bg-panel p-5 text-ink"
    >
      <div className="mb-4 flex items-center justify-between">
        <h1>{props.title}</h1>
        <button
          type="button"
          className="p-1"
          aria-label="닫기"
          onClick={() => ref.current?.close()}
        >
          <X size={18} aria-hidden />
        </button>
      </div>
      {props.children}
    </dialog>
  );
}

const STATE_ICON: Record<RevisionState, [typeof Check, string]> = {
  draft: [CircleDashed, "text-soft"],
  in_review: [Clock, "text-warn"],
  approved: [Check, "text-good"],
  rejected: [Ban, "text-bad"],
  superseded: [CircleDashed, "text-soft"],
};
/** 상태를 색만으로 구분하지 않도록 아이콘과 글을 항상 함께 쓴다. */
export function Status(props: {
  state: RevisionState;
  rights?: RightsState;
  children: ReactNode;
}) {
  const doubtful =
    props.state === "approved" && props.rights && props.rights !== "cleared";
  const [Icon, color] = doubtful
    ? ([ShieldQuestion, "text-warn"] as const)
    : STATE_ICON[props.state];
  return (
    <span className="flex items-start gap-1">
      <Icon size={15} aria-hidden className={`mt-0.5 shrink-0 ${color}`} />
      <span>{props.children}</span>
    </span>
  );
}

export function Progress(props: {
  done: number;
  total: number;
  label: string;
}) {
  return (
    <progress
      className="block h-1.5 w-full accent-key"
      aria-label={props.label}
      value={props.done}
      max={Math.max(props.total, 1)}
    />
  );
}

/** 그리지 못한 모델. 목록을 넘길 때마다 다시 읽지 않는다. */
const undrawable = new Set<string>();
let drawing = Promise.resolve();
/** 모델의 작은 그림을 한 번에 하나씩 만든다. 한꺼번에 읽으면 메모리와 그래픽 자원이 모자란다. */
function drawModel(id: string, format: string, wanted: () => boolean) {
  const made = drawing.then(async () => {
    if (!wanted()) return false;
    await (await import("./viewer")).drawThumb(id, format);
    return true;
  });
  drawing = made.then(
    () => {},
    () => {
      undrawable.add(id);
    },
  );
  return made;
}

/** 썸네일. 그림이 아니거나 읽지 못하면 형식 이름을 보여 준다. 3D 모델은 처음 볼 때 그린다. */
export function Thumb(props: {
  revisionId: string;
  file: { format: string; size: number; width: number | null };
  size?: 128 | 256;
  /** 정사각형 대신 낮고 넓게 보여 준다. */
  wide?: boolean;
}) {
  const { revisionId: id, file } = props;
  const model = thumbable(file);
  const [shown, setShown] = useState<"kept" | "drawn" | "none">(
    isImage(file) || (model && !undrawable.has(id)) ? "kept" : "none",
  );
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  const missing = () => {
    setShown("none");
    if (!model || shown === "drawn") return;
    drawModel(id, file.format, () => here.current).then(
      (made) => made && setShown("drawn"),
      () => {},
    );
  };
  return (
    <span
      className={`checker grid w-full grid-rows-[minmax(0,1fr)] place-items-center overflow-hidden ${props.wide ? "aspect-[8/5]" : "aspect-square"}`}
    >
      {shown !== "none" ? (
        <img
          key={shown}
          src={`${thumbUrl(id, props.size ?? 256)}${shown === "drawn" ? "?drawn" : ""}`}
          alt=""
          loading="lazy"
          draggable={false}
          className={`size-full object-contain ${model ? "" : "pixels"}`}
          onError={missing}
        />
      ) : (
        <span className="rounded-sm bg-panel px-2 py-1 text-soft">
          {isImage(file) ? "읽을 수 없음" : file.format.toUpperCase()}
        </span>
      )}
    </span>
  );
}

export const Badge = ({ row }: { row: Parameters<typeof kindOf>[0] }) => (
  <span className="badge" data-kind={kindOf(row)}>
    {kindOf(row)}
  </span>
);

/** 목록에 놓는 에셋 하나의 속. 바깥 상자는 쓰는 쪽이 정한다. */
export function CardBody({ row, wide }: { row: AssetRow; wide?: boolean }) {
  return (
    <>
      <span className="block">
        <Thumb
          key={row.revision_id}
          revisionId={row.revision_id}
          file={row}
          wide={wide}
        />
        <span className="absolute top-2 left-2 flex">
          <Badge row={row} />
        </span>
      </span>
      <span className="block px-3 pt-2 pb-3">
        <span className="block truncate font-semibold">{row.name}</span>
        <span className="block text-soft">
          <Status state={row.state} rights={row.rights}>
            {rowStatus(row)}
          </Status>
        </span>
      </span>
    </>
  );
}

const STAGE = { dark: "어두운", mid: "중간", light: "밝은" };
const stageNow = () => document.documentElement.dataset.stage ?? "dark";
/**
 * 그림을 보는 곳의 바탕을 바꾼다. 검은 신발은 어두운 바탕에서 안 보인다.
 * 에셋을 넘겨도 자리가 같도록 어느 뷰어에서나 맨 오른쪽에 둔다.
 */
export function StageChips() {
  const [now, setNow] = useState(stageNow);
  return (
    <span className="float ml-3 flex gap-3 rounded-full py-2">
      {Object.entries(STAGE).map(([key, name]) => (
        <button
          key={key}
          type="button"
          aria-label={`${name} 바탕`}
          title={`${name} 바탕`}
          aria-pressed={now === key}
          data-chip={key}
          className="size-4 rounded-full border border-soft data-[chip=dark]:bg-[#0b0d10] data-[chip=light]:bg-[#e4e4e7] data-[chip=mid]:bg-[#525866] aria-pressed:ring-2 aria-pressed:ring-key aria-pressed:ring-offset-2 aria-pressed:ring-offset-panel"
          onClick={() => {
            localStorage.setItem("stage", key);
            document.documentElement.dataset.stage = key;
            setNow(key);
          }}
        />
      ))}
    </span>
  );
}

/** 에셋 화면 아래의 칸. 한 번에 하나만 묻는다. */
export function Dock(props: {
  title: string;
  about?: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <section className="dock" aria-label={props.title}>
      <div className="space-y-1">
        <h2 className="text-[17px]">{props.title}</h2>
        <div className="text-soft">{props.about}</div>
      </div>
      <div className="max-h-[38vh] min-w-0 space-y-2 overflow-y-auto p-0.5">
        {props.children}
      </div>
      <div className="flex w-56 flex-col gap-1.5 self-start pt-3 [&>.btn-big]:w-full">
        {props.actions}
      </div>
    </section>
  );
}

export type MoreProps = { open: boolean; toggle: () => void };
/** 오른쪽에 자세한 설정을 여닫는다. */
export const More = ({ open, toggle }: MoreProps) => (
  <button
    type="button"
    className="btn btn-bare"
    aria-expanded={open}
    onClick={toggle}
  >
    자세한 설정
  </button>
);
/** 쓸지 묻는 칸으로 돌아간다. 이어서 만들 원본이면 돌아갈 곳이 없다. */
export const Back = ({ back }: { back: (() => void) | undefined }) =>
  back && (
    <button type="button" className="btn btn-bare" onClick={back}>
      돌아가기
    </button>
  );

/** 에셋 화면 오른쪽에 여는 칸. */
export function Side(props: {
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <aside className="side" aria-label={props.title}>
      <div className="sticky top-0 z-1 -mx-4 flex items-center justify-between border-b border-line bg-panel py-2 pr-2 pl-4">
        <h2>{props.title}</h2>
        <button
          type="button"
          className="btn btn-bare px-2"
          aria-label={`${props.title} 닫기`}
          onClick={props.onClose}
        >
          <X size={18} aria-hidden />
        </button>
      </div>
      {props.children}
    </aside>
  );
}

/** 요소의 안쪽 크기. */
export function useSize<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () =>
      setSize({ width: el.clientWidth, height: el.clientHeight });
    read();
    const watch = new ResizeObserver(read);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  return [ref, size] as const;
}
