// 빌드한 앱을 예제 라이브러리로 띄우고 디버깅 포트로 조작하는 공통 부분.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
export function check(name, ok, detail = "") {
  console.log(`${ok ? "통과" : "실패"}  ${name}${ok ? "" : `: ${JSON.stringify(detail)}`}`);
  if (!ok) failed++;
}

/** `body`에 앱을 다루는 함수들을 넘긴다. 끝나면 앱과 임시 폴더를 정리하고 결과 코드로 끝낸다. */
export async function withApp(port, body) {
  const exe = process.argv[2] ?? "target/debug/asset-studio.exe";
  const temp = mkdtempSync(join(tmpdir(), "asset-studio-smoke-"));
  const library = join(temp, "예제 라이브러리");
  const pickFile = join(temp, "pick.txt");
  execFileSync(
    "cargo",
    ["test", "-q", "-p", "studio-workflow", "make_demo_library", "--", "--ignored"],
    { env: { ...process.env, STUDIO_DEMO_DIR: library }, stdio: ["ignore", "ignore", "inherit"] },
  );
  const app = spawn(exe, ["--library", library], {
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
    for (let i = 0; i < 100 && !page; i++) {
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
    const pick = (...paths) => writeFileSync(pickFile, paths.join("\n"));
    await body({ app, exe, exited, library, temp, send, run, pick, problems });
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
