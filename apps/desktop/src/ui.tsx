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
import type { RevisionState } from "./bindings/RevisionState";
import type { RightsState } from "./bindings/RightsState";
import { thumbUrl } from "./ipc";
import { hints, isImage, thumbable } from "./logic";

export function ErrorBox({ error }: { error: AppError | null | undefined }) {
  if (!error) return null;
  return (
    <div role="alert" className="rounded-sm border border-bad p-3">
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
      className="m-auto max-h-[90vh] w-[34rem] overflow-y-auto rounded-sm border border-soft bg-panel p-5 text-ink"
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
  in_review: [Clock, "text-key"],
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
    ? ([ShieldQuestion, "text-bad"] as const)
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
      className="block h-2 w-full accent-key"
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
    <span className="checker grid aspect-square w-full place-items-center overflow-hidden">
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
