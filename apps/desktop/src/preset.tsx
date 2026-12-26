// 프로젝트의 그림 규격.
import { useState } from "react";
import type { AnchorKind } from "./bindings/AnchorKind";
import type { Project } from "./bindings/Project";
import type { ScaleMethod } from "./bindings/ScaleMethod";
import type { StylePreset } from "./bindings/StylePreset";
import { NO_FILTER, useAction, useAssets, usePresets } from "./data";
import { ipc } from "./ipc";
import { directions } from "./logic";
import { Choice, Dialog, ErrorBox, TextField } from "./ui";

const START: StylePreset = {
  schema_version: 1,
  canvas: { width: 128, height: 128 },
  pixel_size: 1,
  palette_revision_id: null,
  alpha: { threshold: 128, mode: "binary" },
  scale: { method: "nearest" },
  camera: {
    projection: "orthographic",
    elevation_deg: 35.264,
    pixels_per_meter: 64,
  },
  directions: directions(8),
  anchor: { kind: "ground_center", x: 64, y: 116 },
  animation: { fps: 12, name_pattern: "{asset}_{action}_{dir}_{frame:02}" },
  max_triangles: null,
};
const ANCHOR: Record<AnchorKind, string> = {
  ground_center: "발밑 가운데",
  center: "그림 가운데",
  custom: "직접 지정",
};
export const SCALE: Record<ScaleMethod, string> = {
  nearest: "가장 가까운 픽셀 (빠름)",
  mode: "가장 많은 색 (점이 덜 남음)",
  superpixel: "얼굴용 (눈과 입이 덜 사라짐)",
  contrast: "대비 살리기 (가는 윤곽선 유지)",
};
const ANGLE: Record<string, string> = {
  "0": "0도 (옆에서, 횡스크롤)",
  "30": "30도 (2:1 쿼터뷰)",
  "35.264": "35.264도 (아이소메트릭)",
  "60": "60도 (높은 시점)",
  "90": "90도 (바로 위에서)",
};
export const ALPHA = {
  binary: "두 단계(투명, 불투명)",
  keep: "반투명 유지",
} as const;

export function presetText(p: StylePreset): string {
  const { canvas: c, anchor: a } = p;
  const palette = p.palette_revision_id ? "팔레트 사용" : "팔레트 없음";
  const limit = p.max_triangles
    ? `, 3D 삼각형 ${p.max_triangles.toLocaleString()}개까지`
    : "";
  return `${c.width} × ${c.height}, 도트 ${p.pixel_size}px, ${palette}, 기준점 (${a.x}, ${a.y})${limit}`;
}

/** 3D 모델을 어떻게 그리는지. */
export function cameraText(p: StylePreset): string {
  const { elevation_deg, pixels_per_meter } = p.camera;
  return `${p.directions.length}방향, 카메라 각도 ${elevation_deg}도, 1m에 ${pixels_per_meter}픽셀`;
}

export const useProjectPreset = (project: Project) =>
  usePresets().data?.find((p) => p.id === project.preset_revision_id);

export function PresetDialog(props: { project: Project; onClose: () => void }) {
  const { project, onClose } = props;
  const presets = usePresets();
  const current = useProjectPreset(project);
  const [picked, setPicked] = useState(project.preset_revision_id ?? "new");
  const [name, setName] = useState("");
  const [spec, setSpec] = useState<StylePreset>(current?.spec ?? START);
  const { busy, error, run } = useAction();
  const palettes = useAssets({
    ...NO_FILTER,
    project_id: project.id,
    category: "palette",
  });

  const save = () =>
    run(async () => {
      const preset =
        picked === "new" ? (await ipc.presetSave(name, spec)).id : picked;
      await ipc.projectUpdate(project.id, { preset });
      onClose();
    });
  /** 캔버스를 바꾸면 기준점도 같은 비율의 자리로 옮긴다. */
  const resize = (side: "width" | "height", value: number) => {
    const { canvas, anchor } = spec;
    const scale = (at: number, from: number, to: number) =>
      from ? Math.round((at / from) * to) : 0;
    setSpec({
      ...spec,
      canvas: { ...canvas, [side]: value },
      anchor:
        side === "width"
          ? { ...anchor, x: scale(anchor.x, canvas.width, value) }
          : { ...anchor, y: scale(anchor.y, canvas.height, value) },
    });
  };
  const number = (
    label: string,
    value: number,
    onChange: (n: number) => void,
  ) => (
    <TextField
      label={label}
      type="number"
      value={String(value)}
      onChange={(s) => onChange(Math.max(0, Math.trunc(Number(s))))}
    />
  );

  const options = Object.fromEntries([
    ...(presets.data ?? []).map((p) => [p.id, `${p.name} (${p.seq}판)`]),
    ["new", "새로 만들기"],
  ]);
  const chosen = presets.data?.find((p) => p.id === picked);
  const angle = String(spec.camera.elevation_deg);
  const turns = String(spec.directions.length);
  return (
    <Dialog title="프로젝트 규격" onClose={onClose}>
      <div className="space-y-4">
        <p>
          새로 변환하는 그림부터 적용합니다. 이미 만든 결과는 바뀌지 않습니다.
        </p>
        <Choice
          label="프리셋"
          value={picked}
          options={options}
          onChange={setPicked}
          hint={chosen && presetText(chosen.spec)}
        />
        {picked === "new" && (
          <>
            <TextField
              label="이름"
              value={name}
              onChange={setName}
              hint="있는 이름을 쓰면 그 프리셋의 다음 판이 됩니다."
            />
            <div className="grid grid-cols-3 gap-3">
              {number("너비", spec.canvas.width, (n) => resize("width", n))}
              {number("높이", spec.canvas.height, (n) => resize("height", n))}
              {number("도트 크기", spec.pixel_size, (pixel_size) =>
                setSpec({ ...spec, pixel_size }),
              )}
            </div>
            <Choice
              label="팔레트"
              value={spec.palette_revision_id ?? ""}
              options={Object.fromEntries([
                ["", "쓰지 않음"],
                ...(palettes.data?.rows ?? []).map((r) => [
                  r.revision_id,
                  r.name,
                ]),
              ])}
              onChange={(id) =>
                setSpec({ ...spec, palette_revision_id: id || null })
              }
              hint=".hex나 .gpl 파일을 가져오면 여기에 나옵니다."
            />
            <div className="grid grid-cols-3 gap-3">
              <Choice
                label="기준점"
                value={spec.anchor.kind}
                options={ANCHOR}
                onChange={(kind) =>
                  setSpec({ ...spec, anchor: { ...spec.anchor, kind } })
                }
              />
              {number("가로 위치", spec.anchor.x, (x) =>
                setSpec({ ...spec, anchor: { ...spec.anchor, x } }),
              )}
              {number("세로 위치", spec.anchor.y, (y) =>
                setSpec({ ...spec, anchor: { ...spec.anchor, y } }),
              )}
            </div>
            <Choice
              label="줄이는 방법"
              value={spec.scale.method}
              options={SCALE}
              onChange={(method) => setSpec({ ...spec, scale: { method } })}
            />
            <div className="grid grid-cols-2 gap-3">
              <Choice
                label="투명도"
                value={spec.alpha.mode}
                options={ALPHA}
                onChange={(mode) =>
                  setSpec({ ...spec, alpha: { ...spec.alpha, mode } })
                }
              />
              {number("투명도 임계값", spec.alpha.threshold, (n) =>
                setSpec({
                  ...spec,
                  alpha: { ...spec.alpha, threshold: Math.min(n, 255) },
                }),
              )}
            </div>
            <div className="grid grid-cols-3 gap-3">
              <Choice
                label="3D 카메라 각도"
                value={angle}
                options={{ ...ANGLE, [angle]: ANGLE[angle] ?? `${angle}도` }}
                onChange={(v) =>
                  setSpec({
                    ...spec,
                    camera: { ...spec.camera, elevation_deg: Number(v) },
                  })
                }
              />
              <Choice
                label="3D 방향 수"
                value={turns}
                options={{
                  [turns]: `${turns}방향`,
                  "4": "4방향",
                  "8": "8방향",
                  "16": "16방향",
                }}
                onChange={(v) =>
                  setSpec({
                    ...spec,
                    directions: directions(Number(v) as 4 | 8 | 16),
                  })
                }
              />
              {number(
                "1m의 픽셀 수",
                spec.camera.pixels_per_meter,
                (pixels_per_meter) =>
                  setSpec({
                    ...spec,
                    camera: { ...spec.camera, pixels_per_meter },
                  }),
              )}
            </div>
            <TextField
              label="3D 삼각형 상한"
              type="number"
              value={String(spec.max_triangles ?? 0)}
              onChange={(s) =>
                setSpec({
                  ...spec,
                  max_triangles: Math.max(0, Math.trunc(Number(s))) || null,
                })
              }
              hint="모델 하나의 삼각형 수입니다. 0이면 검사하지 않습니다."
            />
          </>
        )}
        <ErrorBox error={error ?? presets.error ?? palettes.error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || (picked === "new" && !name.trim())}
          onClick={save}
        >
          이 규격 쓰기
        </button>
      </div>
    </Dialog>
  );
}
