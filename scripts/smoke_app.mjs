// 빌드한 앱을 예제 라이브러리로 실제로 띄워 명령, 이미지 주소, 권한, 종료를 확인한다.
// 사용법: node scripts/smoke_app.mjs [실행 파일]
// 먼저 실행: npm --prefix apps/desktop run build
//           cargo build -p asset-studio --features tauri/custom-protocol
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const exe = process.argv[2] ?? "target/debug/asset-studio.exe";
const port = 9333;
const temp = mkdtempSync(join(tmpdir(), "asset-studio-smoke-"));
const library = join(temp, "예제 라이브러리");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
function check(name, ok, detail = "") {
  console.log(`${ok ? "통과" : "실패"}  ${name}${ok ? "" : `: ${JSON.stringify(detail)}`}`);
  if (!ok) failed++;
}

execFileSync(
  "cargo",
  ["test", "-q", "-p", "studio-workflow", "make_demo_library", "--", "--ignored"],
  { env: { ...process.env, STUDIO_DEMO_DIR: library }, stdio: ["ignore", "ignore", "inherit"] },
);

const app = spawn(exe, ["--library", library], {
  env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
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
  socket.onmessage = (m) => {
    const message = JSON.parse(m.data);
    waiting.get(message.id)?.(message);
  };
  let next = 0;
  const run = async (code) => {
    const id = ++next;
    const reply = new Promise((r) => waiting.set(id, r));
    const expression = `(async () => { ${code} })()`;
    const params = { expression, awaitPromise: true, returnByValue: true };
    socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params }));
    const { result, error } = await reply;
    if (error || result.exceptionDetails) throw new Error(JSON.stringify(error ?? result.result));
    return result.result.value;
  };
  await run(`
    for (let i = 0; !document.querySelector("h1") && i < 50; i++) await new Promise(r => setTimeout(r, 100));
    window.cmd = (name, args) => window.__TAURI_INTERNALS__.invoke(name, args);
    window.tryCmd = (name, args) => cmd(name, args).then(v => ({ ok: v }), e => ({ error: e.code ?? String(e) }));
    window.load = (url) => new Promise(r => {
      const im = new Image();
      im.onload = () => r([im.naturalWidth, im.naturalHeight]);
      im.onerror = () => r(null);
      im.src = url;
    });`);

  check("화면이 그려진다", (await run(`return document.querySelector("h1")?.textContent`)) === "Asset Studio");
  const info = await run(`return cmd("library_status")`);
  check("예제 라이브러리를 연다", info.root === library && info.problem === null, info);

  const page1 = await run(`return cmd("asset_list", { filter: { project_id: null, category: null, rights: null, state: null }, after: null })`);
  check("에셋 목록을 읽는다", page1.total === 4 && page1.rows.length === 4, page1);
  const [made] = page1.rows;
  check("한글 이름이 그대로 온다", made.name === "예제 2" && made.revision_count === 2, made);

  const image = (path) => run(`return load("http://thumb.localhost/${path}")`);
  check("썸네일이 보인다", String(await image(`${made.revision_id}/128`)) === "128,128");
  const detail = await run(`return cmd("asset_get", { id: "${made.id}" })`);
  const original = detail.revisions.at(-1).id;
  check("원본 크기로 보인다", String(await image(`${original}/full`)) === "100,160");
  check("모르는 이미지 주소는 거부한다", (await image(`${made.id}/128`)) === null);
  check("경로를 넣은 주소는 거부한다", (await image("..%2f..%2fcatalog.db/full")) === null);

  const projects = await run(`return (await cmd("project_list")).filter((p) => p.name === "시험")`);
  const preview = await run(`
    const recipe = await cmd("pipeline_recipe", { presetRevisionId: "${projects[0].preset_revision_id}" });
    const p = await cmd("pipeline_preview", { revisionId: "${original}", recipe });
    return { ...p, size: await load("http://preview.localhost/" + p.id) };`);
  check("미리보기가 보인다", String(preview.size) === "128,128" && preview.findings.length === 0, preview);

  const last = await run(`
    return new Promise(async (done) => {
      const id = window.__TAURI_INTERNALS__.transformCallback((m) => {
        if (m.message && m.message.state !== "running") done(m.message);
      });
      await cmd("job_subscribe", { channel: "__CHANNEL__:" + id });
      const recipe = await cmd("pipeline_recipe", { presetRevisionId: "${projects[0].preset_revision_id}" });
      await cmd("pipeline_run", { projectId: "${projects[0].id}", revisionIds: ["${original}"], recipe });
      setTimeout(() => done("시간 초과"), 10000);
    });`);
  check("변환 작업이 끝나고 진행 이벤트가 온다", last.state === "succeeded" && last.done === 1, last);

  const bad = await run(`return tryCmd("import_start", { token: "C:/Windows/win.ini", options: {
    project_id: "${projects[0].id}", category: "prop", keep_unreadable: false,
    source: { origin: "unknown", url: null, creator: null, tool: null, tool_version: null } } })`);
  check("화면이 만든 경로로는 가져올 수 없다", bad.error === "NOT_FOUND", bad);
  for (const name of ["plugin:dialog|open", "plugin:fs|read_file", "plugin:shell|execute", "plugin:window|close"]) {
    const r = await run(`return tryCmd("${name}", {})`);
    check(`${name}은 막혀 있다`, /not allowed|not found/i.test(r.error ?? ""), r);
  }
  const remote = await run(`return fetch("https://example.com").then(() => "열림", () => "막힘")`);
  check("외부 주소에 접속할 수 없다", remote === "막힘");
  socket.close();

  const second = spawn(exe, ["--library", library]);
  const code = await Promise.race([new Promise((r) => second.on("exit", r)), sleep(10000).then(() => "살아 있음")]);
  check("두 번째 실행은 바로 끝난다", code === 0, code);
  if (code === "살아 있음") second.kill();

  // 강제 종료가 아니라 창 닫기 신호를 보낸다.
  execFileSync("taskkill", ["/PID", String(app.pid)], { stdio: "ignore" });
  const closed = await Promise.race([exited, sleep(10000).then(() => "살아 있음")]);
  check("창을 닫으면 정상 종료한다", closed === 0, closed);
} catch (e) {
  check("실행", false, String(e));
} finally {
  if (app.exitCode === null) app.kill();
  await sleep(500);
  rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
}
process.exit(failed ? 1 : 0);
