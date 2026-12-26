// 두 그림을 같은 배율로 나란히, 겹쳐서, 또는 차이만 본다.
import {
  type ReactNode,
  type UIEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import type { Anchor } from "./bindings/Anchor";
import type { Comparison } from "./bindings/Comparison";
import { previewUrl } from "./ipc";
import { fitZoom, ZOOMS } from "./logic";
import { CheckBox, Choice, StageChips, useSize } from "./ui";

export type Shown = {
  url: string;
  label: string;
  width: number;
  height: number;
  /** 변환한 도트 그림인가. 정수배로 보여야 하는 쪽이다. */
  converted: boolean;
};
/** 그림에서 찾아갈 자리. 같은 자리를 다시 눌러도 움직이도록 매번 새 객체를 넘긴다. */
export type Spot = { x: number; y: number };
type Mode = "side" | "over" | "diff";

export function Compare(props: {
  left: Shown | null;
  right: Shown;
  diff: Comparison | undefined;
  /** 결과 그림이 프리셋 크기일 때의 기준점과 도트 크기. */
  anchor: Anchor | null;
  dot: number;
  spot: Spot | null;
  /** 위쪽에 함께 두는 단추. */
  children: ReactNode;
}) {
  const { left, right, diff, anchor, dot, spot } = props;
  const [mode, setMode] = useState<Mode>("side");
  const [picked, setZoom] = useState<number | null>(null);
  const [grid, setGrid] = useState(false);
  const [mix, setMix] = useState(50);
  const [area, size] = useSize<HTMLDivElement>();
  const panes = useRef<(HTMLElement | null)[]>([]);

  // 크기가 다르면 변환한 그림을 정수배로 보여 주고, 다른 쪽을 그 칸에 맞춘다.
  const base = left?.converted && !right.converted ? left : right;
  const view: Mode = left ? mode : "side";
  const two = left && view === "side";
  const zoom =
    picked ??
    fitZoom(
      (two ? size.width / 2 : size.width) - 24,
      size.height - 24,
      base.width,
      base.height,
    );
  const frame = { width: base.width * zoom, height: base.height * zoom };

  useEffect(() => {
    if (!spot) return;
    setZoom((z) => Math.max(z ?? 1, 4));
    // 배율이 바뀐 다음에 옮긴다.
    requestAnimationFrame(() => {
      for (const pane of panes.current)
        pane
          ?.querySelector("[data-spot]")
          ?.scrollIntoView({ block: "center", inline: "center" });
    });
  }, [spot]);

  const sync = (from: number) => (e: UIEvent) => {
    const other = panes.current[1 - from];
    const { scrollLeft, scrollTop } = e.currentTarget;
    if (other && other.scrollLeft !== scrollLeft) other.scrollLeft = scrollLeft;
    if (other && other.scrollTop !== scrollTop) other.scrollTop = scrollTop;
  };
  const picture = (shown: Shown, stretch: boolean, opacity = 1) => (
    <Picture
      key={shown.url}
      shown={shown}
      smooth={shown.width > frame.width}
      stretch={stretch}
      opacity={opacity}
    />
  );
  const marks = (
    <>
      {grid && zoom * dot >= 4 && (
        <span
          className="pointer-events-none absolute inset-0 opacity-40 mix-blend-difference"
          style={{
            backgroundImage:
              "linear-gradient(to right, var(--color-ink) 1px, transparent 1px), linear-gradient(to bottom, var(--color-ink) 1px, transparent 1px)",
            backgroundSize: `${zoom * dot}px ${zoom * dot}px`,
          }}
        />
      )}
      {anchor && base === right && (
        <span
          title={`기준점 (${anchor.x}, ${anchor.y})`}
          className="pointer-events-none absolute -translate-1/2 text-2xl leading-none text-key mix-blend-difference"
          style={{ left: anchor.x * zoom, top: anchor.y * zoom }}
        >
          +
        </span>
      )}
      {spot && base === right && (
        <span
          data-spot
          className="absolute outline-3 outline-key"
          style={{
            left: spot.x * zoom,
            top: spot.y * zoom,
            width: zoom,
            height: zoom,
          }}
        />
      )}
    </>
  );
  const pane = (index: number, label: string, content: ReactNode) => (
    <div key={index} className="flex min-h-0 min-w-0 flex-1 flex-col">
      <p className="truncate px-2 py-1 text-center opacity-70">{label}</p>
      <section
        ref={(el) => {
          panes.current[index] = el;
        }}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: 키보드로도 그림을 움직일 수 있어야 한다
        tabIndex={0}
        aria-label={`${label} 그림`}
        className="grid min-h-0 flex-1 overflow-auto"
        onScroll={two ? sync(index) : undefined}
      >
        <div className="checker relative m-auto" style={frame}>
          {content}
        </div>
      </section>
    </div>
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col pb-14">
      <div className="flex flex-wrap items-center gap-2 p-3 text-ink">
        {left &&
          (
            [
              ["side", "나란히"],
              ["over", "겹쳐 보기"],
              ["diff", "차이만"],
            ] as const
          ).map(([key, name]) => (
            <button
              key={key}
              type="button"
              className={`btn ${mode === key ? "btn-on" : ""}`}
              aria-pressed={mode === key}
              onClick={() => setMode(key)}
            >
              {name}
            </button>
          ))}
        <span className="ml-auto" />
        <Choice
          inline
          label="배율"
          value={String(zoom)}
          options={Object.fromEntries(ZOOMS.map((z) => [z, `${z}배`]))}
          onChange={(z) => setZoom(Number(z))}
        />
        <span className="float">
          <CheckBox checked={grid} onChange={setGrid}>
            격자
          </CheckBox>
        </span>
        {props.children}
        <StageChips />
      </div>
      <div ref={area} className="flex min-h-0 flex-1 divide-x divide-line">
        {two && pane(0, left.label, picture(left, false))}
        {view === "side" &&
          pane(
            left ? 1 : 0,
            right.label,
            <>
              {picture(right, false)}
              {marks}
            </>,
          )}
        {left &&
          view === "over" &&
          pane(
            0,
            `${left.label} 위에 ${right.label}`,
            <>
              {picture(left, false)}
              {picture(right, false, mix / 100)}
              {marks}
            </>,
          )}
        {left &&
          view === "diff" &&
          pane(
            0,
            "달라진 픽셀",
            <>
              {picture(right, true, 0.25)}
              {diff && (
                <img
                  src={previewUrl(diff.diff_id)}
                  alt="달라진 픽셀의 위치"
                  className="pixels absolute inset-0 size-full"
                />
              )}
              {marks}
            </>,
          )}
      </div>
      {left && view === "over" && (
        <label className="float mx-3 mt-2 flex items-center gap-3">
          {left.label}
          <input
            type="range"
            className="flex-1 accent-key"
            aria-label="겹쳐 보는 정도"
            value={mix}
            onChange={(e) => setMix(Number(e.target.value))}
          />
          {right.label}
        </label>
      )}
      {view === "diff" && diff && (
        <p className="mt-2 text-center" data-changed={diff.stats.changed}>
          {diff.stats.changed === 0
            ? "두 그림이 같습니다."
            : `${diff.stats.total.toLocaleString()}픽셀 가운데 ${diff.stats.changed.toLocaleString()}픽셀이 다릅니다.`}
          {diff.stats.scaled && " 크기가 달라 작은 그림을 늘려서 비교했습니다."}
        </p>
      )}
    </div>
  );
}

function Picture(props: {
  shown: Shown;
  smooth: boolean;
  stretch: boolean;
  opacity: number;
}) {
  const [broken, setBroken] = useState(false);
  if (broken)
    return (
      <p className="absolute inset-0 grid place-items-center bg-panel p-2 text-center text-bad">
        파일을 읽을 수 없습니다. 보관하던 파일이 없어졌거나 손상되었습니다.
      </p>
    );
  return (
    <img
      src={props.shown.url}
      alt={props.shown.label}
      draggable={false}
      className={`absolute inset-0 size-full ${props.smooth ? "" : "pixels"} ${
        props.stretch ? "object-fill" : "object-contain"
      }`}
      style={{ opacity: props.opacity }}
      onError={() => setBroken(true)}
    />
  );
}
