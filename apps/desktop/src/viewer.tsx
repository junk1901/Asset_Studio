// 3D 모델을 돌려 본다. three.js가 커서 모델을 열 때만 불러온다.
import { useEffect, useRef, useState } from "react";
import {
  type AnimationClip,
  AnimationMixer,
  Box3,
  BufferGeometry,
  Color,
  DirectionalLight,
  FileLoader,
  Float32BufferAttribute,
  HemisphereLight,
  LineBasicMaterial,
  LineSegments,
  LoadingManager,
  type Material,
  type Mesh,
  type Object3D,
  PerspectiveCamera,
  PMREMGenerator,
  Points,
  PointsMaterial,
  Scene,
  Sphere,
  Texture,
  Vector3,
  WebGLRenderer,
} from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { FBXLoader } from "three/examples/jsm/loaders/FBXLoader.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { MTLLoader } from "three/examples/jsm/loaders/MTLLoader.js";
import { OBJLoader } from "three/examples/jsm/loaders/OBJLoader.js";
import { TGALoader } from "three/examples/jsm/loaders/TGALoader.js";
import type { Clip } from "./bindings/Clip";
import type { Revision } from "./bindings/Revision";
import { ipc, modelUrl } from "./ipc";
import { clipText, type Place } from "./logic";
import { Choice, StageChips } from "./ui";

/** 모델과 함께 쓰는 파일을 읽어 1이 1m이고 Y축이 위인 모양으로 만든다. */
async function load(
  id: string,
  format: string,
  manager: LoadingManager,
): Promise<{ model: Object3D; clips: AnimationClip[] }> {
  const base = modelUrl(id);
  const inside: string[] = [];
  manager.setURLModifier((url) => {
    if (url.startsWith(base))
      return modelUrl(id, url.slice(base.length), format === "gltf");
    // 앱은 `data:` 주소를 막아 두었다. glTF에 글로 든 내용은 앱 안의 주소로 바꾼다.
    const [head = "", body] = url.split(";base64,", 2);
    if (!head.startsWith("data:") || !body) return url;
    const bytes = Uint8Array.from(atob(body), (c) => c.charCodeAt(0));
    inside.push(
      URL.createObjectURL(new Blob([bytes], { type: head.slice(5) })),
    );
    return inside.at(-1) ?? url;
  });
  manager.addHandler(/\.tga$/i, new TGALoader(manager));
  if (format === "fbx") {
    const model = await new FBXLoader(manager).loadAsync(base);
    // 파일의 1이 몇 cm인지 적혀 있다. 없으면 1cm다.
    model.scale.multiplyScalar((model.userData.unitScaleFactor ?? 1) / 100);
    return { model, clips: model.animations };
  }
  if (format !== "obj")
    try {
      const read = await new GLTFLoader(manager).loadAsync(base);
      return { model: read.scene, clips: read.animations };
    } finally {
      inside.forEach(URL.revokeObjectURL);
    }
  const text = (await new FileLoader(manager).loadAsync(base)) as string;
  const loader = new OBJLoader(manager);
  const name = /^\s*mtllib\s+(.+)$/m.exec(text)?.[1]?.trim();
  if (name) {
    const mtl = new MTLLoader(manager).setPath(base).loadAsync(name);
    // 재질 파일이 없어도 모양은 볼 수 있다.
    await mtl.then((m) => loader.setMaterials(m)).catch(() => {});
  }
  return { model: loader.parse(text), clips: [] };
}

/** 멀어질수록 옅어지는 바닥. 선 하나를 칸마다 끊어 끝의 투명도를 따로 준다. */
function floor(step: number) {
  const half = 12;
  const [points, colors]: [number[], number[]] = [[], []];
  for (let line = -half; line <= half; line++)
    for (let at = -half; at < half; at++)
      for (const flip of [false, true])
        for (const end of [at, at + 1]) {
          const [x, z] = flip ? [end, line] : [line, end];
          points.push(x * step, 0, z * step);
          const near = Math.max(0, 1 - Math.hypot(x, z) / half);
          colors.push(0.6, 0.6, 0.6, near * 0.4);
        }
  const shape = new BufferGeometry();
  shape.setAttribute("position", new Float32BufferAttribute(points, 3));
  shape.setAttribute("color", new Float32BufferAttribute(colors, 4));
  return new LineSegments(
    shape,
    new LineBasicMaterial({
      vertexColors: true,
      transparent: true,
      depthWrite: false,
    }),
  );
}

/** `box` 안에 모델을 그린다. 다 쓰면 `close`를 불러야 GPU 메모리가 풀린다. */
function open(box: HTMLElement, id: string, format: string) {
  const renderer = new WebGLRenderer({
    antialias: true,
    alpha: true,
    // 움직일 때만 그리므로, 그사이 화면을 찍어도 그림이 남아 있게 한다.
    preserveDrawingBuffer: true,
  });
  const canvas = renderer.domElement;
  box.append(canvas);

  const scene = new Scene();
  const room = new PMREMGenerator(renderer);
  scene.environment = room.fromScene(new RoomEnvironment(), 0.04).texture;
  room.dispose();
  scene.environmentIntensity = 0.3;
  const camera = new PerspectiveCamera(35);
  // 주변 그림은 glTF 재질만 비추고, FBX와 OBJ의 재질에는 조명이 있어야 한다.
  const lamp = new DirectionalLight(0xffffff, 1.5);
  lamp.position.set(1, 1, 1);
  camera.add(lamp);
  scene.add(camera, new HemisphereLight(0xffffff, 0x888888, 1));
  const marks = new Points(
    new BufferGeometry(),
    new PointsMaterial({
      size: 10,
      sizeAttenuation: false,
      depthTest: false,
      transparent: true,
    }),
  );
  marks.frustumCulled = false;
  scene.add(marks);

  const render = () => renderer.render(scene, camera);
  const controls = new OrbitControls(camera, canvas);
  controls.addEventListener("change", render);
  controls.listenToKeyEvents(box);
  canvas.addEventListener("webglcontextrestored", render);
  const resize = () => {
    const { clientWidth: width, clientHeight: height } = box;
    if (!width || !height) return;
    renderer.setPixelRatio(devicePixelRatio);
    renderer.setSize(width, height);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    render();
  };
  const watch = new ResizeObserver(resize);
  watch.observe(box);

  let model: Object3D | undefined;
  let clips: AnimationClip[] = [];
  let mixer: AnimationMixer | undefined;
  let grid: LineSegments | undefined;
  let closed = false;
  // 읽는 중인 파일이 남아 있으면, 다 읽었을 때 알린다.
  let reading = false;
  let finished = () => {};
  const whole = new Sphere();
  const home = () => {
    const { center, radius } = whole;
    const far = radius / Math.sin((camera.fov * Math.PI) / 360);
    camera.near = radius / 100;
    camera.far = radius * 100;
    camera.updateProjectionMatrix();
    controls.minDistance = radius / 20;
    controls.maxDistance = radius * 30;
    controls.target.copy(center);
    camera.position.set(0.6, 0.4, 1).setLength(far).add(center);
    controls.update();
    render();
  };

  const manager = new LoadingManager(() => {
    reading = false;
    finished();
    if (closed) return;
    // 읽지 못한 그림을 그대로 두면 새까맣게 보인다. 빼면 재질의 색이 보인다.
    model?.traverse((o) => {
      for (const m of [(o as Mesh).material ?? []].flat() as Material[])
        for (const [key, value] of Object.entries(m))
          if (value instanceof Texture && !value.image)
            Object.assign(m, { [key]: null, needsUpdate: true });
    });
    render();
  });
  manager.onStart = () => {
    reading = true;
  };

  return {
    /** 읽은 모델의 폭, 높이, 깊이. 그릴 모양이 없으면 없다. */
    async load() {
      const read = await load(id, format, manager);
      if (closed) return null;
      ({ model, clips } = read);
      mixer = new AnimationMixer(model);
      // 파일에 든 조명은 밝기가 제각각이라 쓰지 않는다.
      model.traverse((o) => {
        if ("isLight" in o) o.visible = false;
        // 움직이면 처음 자세로 어림한 자리를 벗어나, 보이는데도 지워질 수 있다.
        o.frustumCulled = false;
      });
      scene.add(model);
      const around = new Box3().setFromObject(model);
      if (around.isEmpty()) return null;
      around.getBoundingSphere(whole);
      if (!Number.isFinite(whole.radius)) throw new Error("잘못된 좌표");
      const step = 10 ** Math.round(Math.log10(whole.radius));
      grid = floor(step);
      scene.add(grid);
      home();
      return around.getSize(new Vector3()).toArray();
    },
    home,
    /** 1보다 작으면 다가간다. */
    zoom: (by: number) => controls.dollyIn(by),
    /** 동작의 처음으로 간다. 동작을 주지 않으면 멈춘 자세로 돌아간다. */
    pose(clip: Clip | null, index: number) {
      mixer?.stopAllAction();
      // 앱과 three.js가 FBX의 동작을 읽는 차례는 다를 수 있다.
      const at = clips[index];
      const found =
        at?.name === clip?.name
          ? at
          : (clips.find((c) => c.name === clip?.name) ?? at);
      if (clip && found) mixer?.clipAction(found).play();
      mixer?.update(0);
      render();
    },
    /** 고른 동작을 움직이거나 그 자리에서 멈춘다. */
    run(on: boolean) {
      let last = performance.now();
      renderer.setAnimationLoop(
        on
          ? (now: number) => {
              mixer?.update(Math.max(now - last, 0) / 1000);
              last = now;
              render();
            }
          : null,
      );
    },
    /** 바닥 없이 모델만 그린 PNG. */
    async picture() {
      if (reading)
        await new Promise<void>((done) => {
          finished = done;
        });
      if (grid) grid.visible = false;
      resize();
      home();
      return new Promise<Blob | null>((done) => canvas.toBlob(done));
    },
    mark(places: Place[]) {
      marks.geometry.dispose();
      marks.geometry = new BufferGeometry().setFromPoints(
        places.map((p) => new Vector3(...p)),
      );
      marks.material.color = new Color(getComputedStyle(box).color);
      render();
    },
    close() {
      closed = true;
      watch.disconnect();
      controls.dispose();
      renderer.dispose();
      // 창이 가질 수 있는 화면은 몇 개뿐이라 쓰레기 수집을 기다리지 않는다.
      renderer.forceContextLoss();
      canvas.remove();
    },
  };
}

/** 모델을 보이지 않는 곳에 그려 목록에 쓸 작은 그림으로 맡긴다. */
export async function drawThumb(id: string, format: string) {
  const box = document.createElement("div");
  box.style.cssText = "position:fixed;left:-999px;width:256px;height:256px";
  document.body.append(box);
  let stage: ReturnType<typeof open> | undefined;
  try {
    stage = open(box, id, format);
    const png = (await stage.load()) && (await stage.picture());
    if (!png) throw new Error("그릴 모양이 없음");
    await ipc.modelDrawn(id, await png.arrayBuffer());
  } finally {
    stage?.close();
    box.remove();
  }
}

export default function Viewer(props: {
  revision: Revision;
  places: Place[];
  /** 보여 줄 동작의 차례. 없으면 멈춘 자세다. */
  clip: number | null;
  onClip: (clip: number | null) => void;
}) {
  const { revision, places, clip } = props;
  const clips = revision.model?.clips ?? [];
  const { id, format } = revision;
  const box = useRef<HTMLElement>(null);
  const [stage, setStage] = useState<ReturnType<typeof open> | null>(null);
  const [note, setNote] = useState("모양을 읽고 있습니다.");
  const [size, setSize] = useState("");
  const [playing, setPlaying] = useState(
    () => !matchMedia("(prefers-reduced-motion: reduce)").matches,
  );
  // 검사가 짚어 주는 자리는 멈춘 자세의 것이다.
  const shown = places.length || clip === null ? null : (clips[clip] ?? null);

  useEffect(() => {
    if (!box.current) return;
    let made: ReturnType<typeof open> | undefined;
    const fail = () =>
      setNote("모양을 그리지 못했습니다. 정보와 검사 결과는 맞습니다.");
    setNote("모양을 읽고 있습니다.");
    try {
      const now = open(box.current, id, format);
      made = now;
      now.load().then(
        (size) => {
          if (made !== now) return;
          setStage(size && now);
          setSize(size?.map((v) => v.toFixed(3)).join(" ") ?? "");
          setNote(
            size ? "" : "그릴 모양이 없습니다. 뼈나 동작만 든 파일입니다.",
          );
        },
        () => made === now && fail(),
      );
    } catch {
      fail();
    }
    return () => {
      made?.close();
      made = undefined;
      setStage(null);
      setSize("");
    };
  }, [id, format]);

  useEffect(() => stage?.mark(places), [stage, places]);
  useEffect(() => stage?.pose(shown, clip ?? 0), [stage, shown, clip]);
  useEffect(
    () => stage?.run(playing && shown !== null),
    [stage, playing, shown],
  );

  return (
    <>
      {/* 그림 칸은 three.js가 채운다. 글을 같은 칸에 두면 React가 바꿀 때 그림까지 지운다. */}
      <section
        ref={box}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: 키보드로도 모델을 돌릴 수 있어야 한다
        tabIndex={0}
        aria-label={`${revision.file_name}의 모양. Shift와 화살표 키로 돌리고 화살표 키로 옮깁니다.`}
        data-size={size}
        className="absolute inset-0 overflow-hidden text-bad -outline-offset-2!"
      />
      {note && (
        <p className="pointer-events-none absolute inset-0 grid place-items-center">
          {note}
        </p>
      )}
      <div className="pointer-events-none absolute inset-x-3 top-3 flex flex-wrap items-center gap-2 text-ink *:pointer-events-auto">
        {clips.length > 0 && (
          <>
            <Choice
              inline
              label="동작"
              value={clip === null ? "still" : `c${clip}`}
              options={{
                ...Object.fromEntries(
                  clips.map((c, i) => [`c${i}`, clipText(c)]),
                ),
                still: "멈춘 자세",
              }}
              onChange={(key) =>
                props.onClip(key === "still" ? null : Number(key.slice(1)))
              }
            />
            <button
              type="button"
              className="btn"
              disabled={!stage || !shown}
              onClick={() => setPlaying(!playing)}
            >
              {playing && shown ? "멈춤" : "재생"}
            </button>
            {places.length > 0 && clip !== null && (
              <span className="float">
                짚은 자리를 보여 주려고 동작을 멈췄습니다.
              </span>
            )}
          </>
        )}
        <span className="mr-auto" />
        <StageChips />
        {(
          [
            ["확대", () => stage?.zoom(0.8)],
            ["축소", () => stage?.zoom(1.25)],
            ["처음 위치로", () => stage?.home()],
          ] as const
        ).map(([name, act]) => (
          <button
            key={name}
            type="button"
            className="btn"
            disabled={!stage}
            onClick={act}
          >
            {name}
          </button>
        ))}
      </div>
      <p className="pointer-events-none absolute bottom-14 left-4 text-xs opacity-70">
        끌어서 돌리고, 휠로 확대하고, 오른쪽 버튼으로 끌어서 옮깁니다.
      </p>
    </>
  );
}
