// 빌드한 앱을 예제 라이브러리로 띄우고 디버깅 포트로 조작하는 공통 부분.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";

const shots = process.env.STUDIO_SHOTS;

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
export function check(name, ok, detail = "") {
  console.log(`${ok ? "통과" : "실패"}  ${name}${ok ? "" : `: ${JSON.stringify(detail)}`}`);
  if (!ok) failed++;
}

/** 가운데에 반투명한 원이 있는 정사각형 PNG. */
export function png(size) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(size, 0);
  head.writeUInt32BE(size, 4);
  head.set([8, 6], 8);
  const rows = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) {
      const far = Math.hypot(x - size / 2, y - size / 2) / (size / 2);
      rows.set([200, x, y, far < 0.7 ? 255 : far < 0.9 ? 150 : 0], y * (size * 4 + 1) + 1 + x * 4);
    }
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  return Buffer.concat([signature, chunk("IHDR", head), chunk("IDAT", deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}

/**
 * `body`에 앱을 다루는 함수들을 넘긴다. 끝나면 앱과 임시 폴더를 정리하고 결과 코드로 끝낸다.
 * `libraryIn(temp)`이 라이브러리 폴더를 정하면 예제를 만들지 않고 빈 라이브러리로 시작한다.
 */
export async function withApp(port, body, { exe = "target/debug/asset-studio.exe", libraryIn, testServer = "http://127.0.0.1:9" } = {}) {
  exe = process.argv[2] ?? exe;
  const temp = mkdtempSync(join(tmpdir(), "asset-studio-smoke-"));
  const library = libraryIn ? libraryIn(temp) : join(temp, "예제 라이브러리");
  const pickFile = join(temp, "pick.txt");
  if (!libraryIn)
    execFileSync(
      "cargo",
      ["test", "-q", "-p", "studio-workflow", "make_demo_library", "--", "--ignored"],
      { env: { ...process.env, STUDIO_DEMO_DIR: library }, stdio: ["ignore", "ignore", "inherit"] },
    );
  const app = spawn(exe, ["--library", library, "--settings", join(temp, "settings.json"), "--test-server", testServer], {
    env: {
      ...process.env,
      STUDIO_TEST_PICK: pickFile,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      WEBVIEW2_USER_DATA_FOLDER: join(temp, "webview"),
    },
  });
  const exited = new Promise((r) => app.on("exit", r));
  try {
    let page;
    // 전체 점검은 컴파일과 함께 앱을 띄워 첫 화면이 늦을 수 있다. 60초까지 기다린다.
    for (let i = 0; i < 300 && !page; i++) {
      await sleep(200);
      const list = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []);
      page = list.find((t) => t.type === "page" && t.url.includes("tauri.localhost"));
    }
    if (!page) throw new Error("앱 화면이 뜨지 않았습니다");
    const socket = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((r, x) => Object.assign(socket, { onopen: r, onerror: x }));
    const waiting = new Map();
    const problems = [];
    socket.onmessage = (m) => {
      const message = JSON.parse(m.data);
      if (message.id) return waiting.get(message.id)?.(message);
      // 화면 코드의 오류와 CSP 위반을 모은다.
      const { exceptionDetails, entry } = message.params ?? {};
      if (exceptionDetails) problems.push(exceptionDetails.exception?.description ?? exceptionDetails.text);
      if (entry?.level === "error") problems.push(`${entry.text} ${entry.url ?? ""}`);
    };
    let next = 0;
    const send = async (method, params = {}) => {
      const id = ++next;
      const reply = new Promise((r) => waiting.set(id, r));
      socket.send(JSON.stringify({ id, method, params }));
      const { result, error } = await reply;
      if (error) throw new Error(JSON.stringify(error));
      return result;
    };
    const run = async (code) => {
      const expression = `(async () => { ${code} })()`;
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    };
    await send("Runtime.enable");
    await send("Log.enable");
    // 첫 화면이 뜨는 동안에는 실행 환경이 바뀌므로, 제목이 보일 때까지 기다린다.
    const ready = () => run(`return document.readyState === "complete" && !!document.querySelector("h1")`);
    for (let i = 0; !(await ready().catch(() => false)); i++) {
      if (i === 100) throw new Error("첫 화면이 그려지지 않았습니다");
      await sleep(100);
    }
    await run(`
      const all = (css, root = document) => [...root.querySelectorAll(css)];
      window.cmd = (name, args) => window.__TAURI_INTERNALS__.invoke(name, args);
      window.wait = async (what, f) => {
        // 설정 화면은 Blender 같은 프로그램을 실행해 확인하느라 몇 초씩 걸린다.
        for (let i = 0; i < 200; i++) {
          const v = await f();
          if (v) return v;
          await new Promise((r) => setTimeout(r, 100));
        }
        throw new Error("기다리다 멈춤: " + what + " (인터넷 " + (navigator.onLine ? "연결됨" : "끊김") + ")\\n" + document.body.innerText.slice(0, 1500));
      };
      window.scope = () => document.querySelector("dialog[open]") ?? document.body;
      // 칸 전체가 잠긴 동안에는 그 안의 단추도 눌리지 않는다. disabled 값만 보면 모른다.
      window.button = (text) => all("button", scope()).find((b) => (b.ariaLabel || b.innerText.trim()) === text && !b.matches(":disabled"));
      window.press = async (text) => (await wait("버튼 " + text, () => button(text))).click();
      window.see = (text) => wait("글 " + text, () => scope().textContent.includes(text));
      window.heading = (text) => wait("제목 " + text, () => all("h1").some((h) => h.textContent === text));
      window.control = (name) => wait("입력 " + name, () => all("input,select,textarea", scope()).find((el) =>
        el.ariaLabel === name || el.labels?.[0]?.textContent.startsWith(name)));
      window.fill = async (name, value) => {
        const el = await control(name);
        if (el.tagName === "SELECT" && ![...el.options].some((o) => o.value === value))
          value = [...el.options].find((o) => o.text === value || o.text.endsWith(": " + value)).value;
        Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value").set.call(el, value);
        el.dispatchEvent(new Event(el.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
        el.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
      };
      window.unfold = async (text) => { const s = await wait("접힌 칸 " + text, () => all("summary", scope()).find((s) => s.textContent === text)); if (!s.parentElement.open) s.click(); };
      window.tick = async (name) => (await control(name)).click();
      window.tile = (name) => wait("에셋 " + name, () => { const tiles = all('[role="option"]'); return tiles.find((t) => t.innerText.split("\\n").some((line) => line.trim() === name)) ?? tiles.find((t) => t.innerText.includes(name)); });
      window.openTile = async (name) => (await tile(name)).click();
      // 목록에서 고르기만 한다.
      window.mark = async (name) => (await tile(name)).querySelector("[data-pick]").click();
      // 에셋 화면 오른쪽의 "정보와 출처"나 "자세한 설정"을 연다.
      window.openSide = async (name) => { const b = await wait("버튼 " + name, () => button(name)); if (b.ariaExpanded !== "true") b.click(); await see(name); };
      window.all = all;`);
    const shot = async (name) => {
      if (!shots) return;
      await sleep(400);
      const { data } = await send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `${name}.png`), Buffer.from(data, "base64"));
    };
    const pick = (...paths) => writeFileSync(pickFile, paths.join("\n"));
    await body({ app, exe, exited, library, temp, send, run, shot, pick, problems });
    socket.close();
  } catch (e) {
    check("실행", false, String(e));
  } finally {
    if (app.exitCode === null) app.kill();
    await exited;
    // WebView2 프로세스가 앱보다 조금 늦게 파일을 놓는다.
    for (let i = 0; i < 20; i++) {
      await sleep(500);
      try {
        rmSync(temp, { recursive: true, force: true });
        break;
      } catch (e) {
        if (i === 19) console.log(`임시 폴더를 지우지 못했습니다: ${temp} (${e.code})`);
      }
    }
  }
  process.exit(failed ? 1 : 0);
}
