// 3D 모델을 돌려 본다. three.js가 커서 모델을 열 때만 불러온다.
import { useEffect, useRef, useState } from "react";
import {
  Box3,
  BufferGeometry,
  Color,
  DirectionalLight,
  FileLoader,
  GridHelper,
  HemisphereLight,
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
import type { Revision } from "./bindings/Revision";
import { modelUrl } from "./ipc";
import type { Place } from "./logic";

/** 모델과 함께 쓰는 파일을 읽어 1이 1m이고 Y축이 위인 모양으로 만든다. */
async function load(id: string, format: string, manager: LoadingManager) {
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
    return model;
  }
  if (format !== "obj")
    try {
      return (await new GLTFLoader(manager).loadAsync(base)).scene;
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
  return loader.parse(text);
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
  const watch = new ResizeObserver(() => {
    const { clientWidth: width, clientHeight: height } = box;
    if (!width || !height) return;
    renderer.setPixelRatio(devicePixelRatio);
    renderer.setSize(width, height);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    render();
  });
  watch.observe(box);

  let model: Object3D | undefined;
  let closed = false;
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

  return {
    /** 읽은 모델의 폭, 높이, 깊이. 그릴 모양이 없으면 없다. */
    async load() {
      const read = await load(id, format, manager);
      if (closed) return null;
      model = read;
      // 파일에 든 조명은 밝기가 제각각이라 쓰지 않는다.
      model.traverse((o) => {
        if ("isLight" in o) o.visible = false;
      });
      scene.add(model);
      const around = new Box3().setFromObject(model);
      if (around.isEmpty()) return null;
      around.getBoundingSphere(whole);
      if (!Number.isFinite(whole.radius)) throw new Error("잘못된 좌표");
      const step = 10 ** Math.round(Math.log10(whole.radius));
      scene.add(new GridHelper(step * 10, 10, 0x808080, 0x808080));
      home();
      return around.getSize(new Vector3()).toArray();
    },
    home,
    /** 1보다 작으면 다가간다. */
    zoom: (by: number) => controls.dollyIn(by),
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

export default function Viewer(props: { revision: Revision; places: Place[] }) {
  const { revision, places } = props;
  const { id, format } = revision;
  const box = useRef<HTMLElement>(null);
  const [stage, setStage] = useState<ReturnType<typeof open> | null>(null);
  const [note, setNote] = useState("모양을 읽고 있습니다.");
  const [size, setSize] = useState("");

  useEffect(() => {
    if (!box.current) return;
    let made: ReturnType<typeof open> | undefined;
    const fail = () =>
      setNote("모양을 그리지 못했습니다. 아래 정보와 검사 결과는 맞습니다.");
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

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <p className="mr-auto text-soft">
          끌어서 돌리고, 휠로 확대하고, 오른쪽 버튼으로 끌어서 옮깁니다.
        </p>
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
      <div className="relative">
        {/* 그림 칸은 three.js가 채운다. 글을 같은 칸에 두면 React가 바꿀 때 그림까지 지운다. */}
        <section
          ref={box}
          // biome-ignore lint/a11y/noNoninteractiveTabindex: 키보드로도 모델을 돌릴 수 있어야 한다
          tabIndex={0}
          aria-label={`${revision.file_name}의 모양. Shift와 화살표 키로 돌리고 화살표 키로 옮깁니다.`}
          data-size={size}
          className="h-[26rem] overflow-hidden rounded-sm border border-line bg-panel text-key"
        />
        {note && (
          <p className="absolute inset-0 grid place-items-center">{note}</p>
        )}
      </div>
    </div>
  );
}
