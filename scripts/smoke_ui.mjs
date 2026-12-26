// 빌드한 앱의 화면을 사람처럼 눌러 가져오기부터 내보내기까지 확인한다.
// 사용법: node scripts/smoke_ui.mjs [실행 파일]
// 먼저 실행: npm --prefix apps/desktop run build
//           cargo build -p asset-studio --features tauri/custom-protocol
// STUDIO_SHOTS에 폴더를 주면 화면 사진을 남긴다.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { check, png, sleep, withApp } from "./app_driver.mjs";

// 유료 서비스인 척하는 서버. 응답은 공식 문서의 예시를 따른다.
const orders = { free: 0, paid: 0, pixellab: 0 };
const fake = createServer(async (q, a) => {
  let body = "";
  for await (const part of q) body += part;
  const reply = (v) => a.end(JSON.stringify(v));
  if (q.url === "/balance") return reply({ credits: { type: "usd", usd: 0 }, subscription: { type: "generations", status: "trial", generations: 40, total: 40 } });
  if (q.url.startsWith("/background-jobs/")) return reply({ id: "t2", status: "completed", usage: { type: "generations", generations: 1 }, last_response: { image: { type: "base64", base64: png(48).toString("base64") } } });
  if (q.url === "/create-image-pixflux-background") {
    orders.pixellab++;
    return reply({ background_job_id: "t2", status: "processing" });
  }
  if (q.method === "GET") return reply({ status: "succeeded", result: { balance_cost: 0.05, model: "rd_lite", remaining_balance: 9.45, base64_images: [png(32).toString("base64")] } });
  if (JSON.parse(body).check_cost) {
    orders.free++;
    return reply({ balance_cost: 0.05, model: "check_cost", base64_images: [], remaining_balance: 9.5 });
  }
  orders.paid++;
  reply({ status: "accepted", task_id: "t1" });
});
await new Promise((r) => fake.listen(0, "127.0.0.1", r));

await withApp(9334, async ({ temp, send, run, shot, pick, problems }) => {
  const key = async (name, code) => {
    for (const type of ["keyDown", "keyUp"])
      await send("Input.dispatchKeyEvent", { type, key: name, code: name, windowsVirtualKeyCode: code });
  };

  // 홈
  // 인터넷이 끊겨도 앱 안의 목록은 나온다 (판단 157).
  await run(`window.dispatchEvent(new Event("offline")); await fill("프로젝트", "시험"); await see("마음에 드는지 봐 주세요, 2개"); window.dispatchEvent(new Event("online"))`);
  check("처음 화면에 확인할 개수가 보인다", true);
  await shot("home");

  // 1만 건 목록 (TC-M03-01). 예제는 네 개 가운데 하나를 타일로 만든다.
  await run(`await fill("프로젝트", "대량 목록"); await see("출처를 확인할 에셋"); await press("확인 안 됨 10,000개 보기"); await heading("에셋 10,000개"); await see("조건 지우기"); await press("조건 지우기")`);
  check("1만 건 목록이 열린다", true);
  check("보이는 줄만 그린다", (await run(`await tile("대량"); return all('[role="option"]').length`)) < 200);
  await run(`await press("타일"); await heading("에셋 2,500개")`);
  check("TC-M03-01 필터 결과 수가 맞다", true);
  await run(`await fill("이름이나 태그 찾기", "대량 0123"); await heading("에셋 2개"); await see("대량 01232"); await fill("이름이나 태그 찾기", ""); await heading("에셋 2,500개")`);
  check("1만 건에서 글자로 찾는다", true);
  await run(`(await tile("대량")).parentElement.parentElement.focus()`);
  await key("End", 35);
  const end = await run(`return (await wait("마지막 에셋", () => {
    const id = document.querySelector('[role="listbox"]').getAttribute("aria-activedescendant");
    return id && document.getElementById(id);
  })).innerText`);
  // 목록은 최근 것부터이므로 마지막은 가장 먼저 만든 타일이다.
  check("End 키로 마지막 에셋까지 간다", end.includes("대량 00000"), end);
  await key("Enter", 13);
  await run(`await heading("대량 00000"); await press("목록"); await heading("에셋 2,500개"); await tile("대량 00000")`);
  check("상세에서 돌아오면 필터와 자리가 그대로다", true);
  await run(`await press("조건 지우기"); await heading("에셋 10,000개")`);
  await run(`await mark("대량"); await see("1개 선택")`);
  await shot("library-10000");

  // 여러 에셋의 출처를 한 번에. 예제에는 제작자가 없어 상업용으로 쓸 수 없다.
  await run(`await fill("프로젝트", "시험"); await press("모든 에셋"); await openTile("예제 2"); await openSide("정보와 출처"); await see("상업용으로 내보낼 수 없음"); await press("팔레트"); await heading("팔레트"); await press("목록")`);
  check("권리를 막는 다른 에셋으로 갈 수 있다", true);
  await run(`await tile("예제 0"); const tiles = all('[role="option"]'); tiles[0].querySelector("[data-pick]").click();
    tiles.at(-1).dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
    await see("4개 선택"); await press("출처 적기"); await tick("고른 4개"); await fill("얻은 방법", "직접 제작"); await fill("제작자", "시험하는 사람"); await press("저장"); await see("에셋 4개의 출처와 권리를 저장했습니다")`);
  check("고른 에셋의 출처를 한 번에 바꾼다", true);

  // 상세 (TC-M03-03)
  await run(`await openTile("예제 2"); await heading("예제 2"); await openSide("정보와 출처"); `);
  const row = await run(`
    const project = (await cmd("project_list")).find((p) => p.name === "시험");
    const page = await cmd("asset_list", { filter: { project_id: project.id, category: null, rights: null, state: null }, after: null });
    return cmd("asset_get", { id: page.rows.find((r) => r.name === "예제 2").id });`);
  const [made, original] = row.revisions;
  await run(`await see("상업용으로 쓸 수 있음")`);
  const text = await run(`return document.querySelector("main").innerText`);
  for (const [what, value] of [["원본 해시", original.hash], ["원본 리비전", "원본\n"], ["결과 리비전", "2번 결과"], ["출처", "직접 제작, 제작자"], ["권리", "확인됨"]])
    check(`TC-M03-03 상세에 ${what}가 있다`, text.includes(value), text);
  check("결과의 기준점이 보인다", await run(`return !!document.querySelector('[title="기준점 (64, 116)"]')`));
  await shot("asset-side");

  // 픽셀 차이 (TC-M21-03)
  const { stats } = await run(`return cmd("revision_compare", { a: "${original.id}", b: "${made.id}" })`);
  const shown = await run(`await press("차이만"); return Number((await wait("차이 수", () => document.querySelector("[data-changed]"))).dataset.changed)`);
  check("TC-M21-03 화면의 차이 수가 엔진 계산과 같다", shown === stats.changed && shown > 0, { shown, stats });
  const mask = await run(`return wait("차이 그림", () => { const i = document.querySelector('img[alt="달라진 픽셀의 위치"]'); return i?.complete && [i.naturalWidth, i.naturalHeight]; })`);
  check("달라진 위치가 그림으로 보인다", mask[0] > 0, mask);
  await shot("asset-diff");
  await run(`await press("겹쳐 보기")`);
  await shot("asset-over");
  await run(`await press("나란히")`);

  // 가짜 도트 격자 맞추기 (REQ-M06-03). 예제는 격자가 없는 그림이라 칸 크기를 직접 적어야 한다.
  await run(`await press("고치기"); await openSide("자세한 설정"); await tick("가짜 도트"); await press("미리보기"); await see("격자를 뚜렷하게 찾지 못했습니다"); await see("후보 없음")`);
  check("격자가 없으면 이유를 보여 준다", true);
  await shot("snap");
  // 미리보기를 켜 두면 설정을 바꿀 때마다 다시 그린다.
  await run(`const src = () => document.querySelector('img[alt^="미리보기(저장 안 됨)"]')?.src;
    window.renewed = async (act) => { const old = src(); await act(); await wait("새 미리보기", () => src() && src() !== old); };
    await fill("칸 크기 (비우면 자동)", "2.5"); await press("미리보기"); await see("미리보기(저장 안 됨)"); await renewed(() => tick("가짜 도트"))`);
  check("칸 크기를 직접 적으면 맞춘다", true);
  await run(`await renewed(() => fill("줄이는 방법", "가장 많은 색 (점이 덜 남음)"))`);
  check("가장 많은 색으로 줄인 미리보기가 보인다", true);
  await shot("mode");
  await run(`await renewed(() => fill("줄이는 방법", "얼굴용 (눈과 입이 덜 사라짐)"))`);
  check("얼굴용으로 줄인 미리보기가 보인다", true);
  await shot("face");
  await run(`await renewed(() => fill("줄이는 방법", "대비 살리기 (가는 윤곽선 유지)"))`);
  check("대비를 살려 줄인 미리보기가 보인다", true);
  await shot("contrast");
  await run(`await renewed(() => fill("줄이는 방법", "가장 가까운 픽셀 (빠름)"))`);

  // 미리보기와 새 결과
  await run(`await renewed(() => fill("투명도 임계값", "200"))`);
  check("미리보기는 리비전을 만들지 않는다", (await run(`return (await cmd("asset_get", { id: "${row.row.id}" })).revisions.length`)) === 2);
  await run(`await press("도트 그림 만들기"); await see("3번 결과"); await wait("새 결과 선택", () => all('[aria-label="만든 결과"] button[aria-pressed]').at(-1).ariaPressed === "true")`);
  check("새 결과가 저장되고 바로 보인다", true);
  // 저장하지 않은 미리보기를 보면서 저장된 그림을 승인하면 안 된다. 돌아온 뒤에 늦게 온 것도 버린다.
  const ghosts = await run(`const ghost = () => !!document.querySelector('img[alt^="미리보기(저장 안 됨)"]'); const left = [];
    await press("고치기"); await press("미리보기"); await see("미리보기(저장 안 됨)"); await press("돌아가기"); await see("이 그림을 쓸까요?"); left.push(ghost());
    await press("고치기"); if (button("미리보기 끄기")) await press("미리보기 끄기"); await press("미리보기"); await press("돌아가기"); await see("이 그림을 쓸까요?"); await new Promise((r) => setTimeout(r, 1500)); left.push(ghost()); return left`);
  check("승인할 때는 미리보기가 아니라 저장된 그림이 보인다", ghosts.join() === "false,false", ghosts);

  // 확인하고 쓰기로 정한다. 확인할 것은 예제 1의 결과와 예제 2의 새 결과다.
  await run(`await press("처음으로"); await press("하나씩 확인하기"); await see("확인 1 / 2"); await see("이 그림을 쓸까요?")`);
  await shot("review");
  await run(`const first = document.querySelector("h1").textContent;
    await press("이 그림 쓰기"); await see("확인 2 / 2"); await see("쓰기로 했습니다");
    await press("이 그림 쓰기"); await heading("지금 할 일"); await see("게임으로 보낼 준비가 됐어요, 2개"); await wait("확인할 것이 없음", () => !document.body.textContent.includes("마음에 드는지 봐 주세요"))`);
  check("쓰기로 하면 다음 에셋으로 넘어가고 끝나면 처음 화면으로 간다", true);

  // 내보내기
  const out = join(temp, "내보낸 곳");
  mkdirSync(out);
  pick(out);
  await run(`await press("내보내기"); await press("내보낼 폴더 고르기"); await wait("줄", () => all("tbody tr").length === 2)`);
  await run(`await fill("예제 1 파일 이름", "../밖.png"); await see("쓸 수 없는 이름입니다")`);
  check("폴더 밖을 가리키는 이름은 막는다", await run(`return !button("2개 내보내기")`));
  await run(`await fill("예제 1 파일 이름", "영웅/걷기.png"); await press("2개 내보내기"); await see("폴더로 내보냈습니다")`);
  const files = readdirSync(out, { recursive: true }).map(String);
  check("고친 이름으로 파일이 생긴다", existsSync(join(out, "영웅", "걷기.png")), files);
  const manifest = files.find((f) => f.endsWith(".json"));
  check("manifest가 함께 생긴다", manifest && readFileSync(join(out, manifest), "utf8").includes("걷기.png"), files);
  await run(`await see("저장함"); await press("처음으로"); await press("내보내기"); await see("폴더 바꾸기"); await fill("예제 1 파일 이름", "영웅/걷기.png"); await see("기존 파일")`);
  await run(`await wait("덮어쓰기 확인", () => all("label").some((l) => l.innerText.startsWith("기존 파일")))`);
  check("있는 파일은 확인해야 바꾼다", await run(`return !button("2개 내보내기")`));
  await shot("export");
  await run(`await tick("기존 파일"); await press("2개 내보내기"); await see("폴더로 내보냈습니다")`);
  check("확인하면 다시 내보낸다", true);

  // 가져오기: 새 그림, 이미 있는 그림, 깨진 그림, 팔레트
  const file = (name, bytes) => (writeFileSync(join(temp, name), bytes), join(temp, name));
  const picture = png(200);
  pick(file("새 그림.png", picture), file("같은 그림.png", picture), file("깨짐.png", picture.subarray(0, 300)), file("색.hex", "ff0000\n00ff00\n"));
  await run(`await press("가져오기"); await press("파일 고르기"); await heading("파일 4개"); await press("4개 가져오기"); await press("모든 에셋 보기")`).catch(async (e) => {
    await shot("import-error");
    throw e;
  });
  await run(`await press("가져오기"); await see("실패")`);
  const results = await run(`return all("tbody tr").map((r) => r.cells[1].innerText)`);
  check("가져온 결과가 파일마다 보인다", results.join() === "등록됨. 변환 가능,이미 있음,실패,등록됨. 규격에서 쓸 수 있음", results);
  await shot("import");
  await run(`await press("작업"); await see("깨짐.png")`);
  check("작업 화면에 실패한 항목과 이유가 있다", await run(`return document.body.innerText.includes("손상되었습니다")`));
  await shot("jobs");

  // 출처가 없는 에셋: 승인은 되지만 상업용으로 못 내보낸다. 출처를 채우면 풀린다.
  await run(`await press("모든 에셋"); await mark("새 그림"); await press("도트로 바꾸기"); await see("1개를 도트로 바꿉니다");
    await wait("변환 끝", async () => all('[role="option"]').some((t) => t.innerText.includes("새 그림") && t.innerText.includes("확인 전")));
    await openTile("새 그림"); await heading("새 그림")`);
  await run(`await press("이 그림 쓰기"); await see("이 그림을 쓰기로 했습니다"); await press("목록"); await mark("새 그림"); await press("1개 내보내기"); await see("새 그림")`);
  pick(out);
  await run(`await press("처음으로"); await press("내보내기"); await see("이 게임으로 돈을 버나요?")`);
  await shot("export-blocked");
  check("권리를 모르는 에셋은 상업용으로 못 내보낸다", await run(`return !button("3개 내보내기")`));
  await run(`await press("아니요, 취미나 연습입니다"); await wait("풀림", () => button("3개 내보내기") || (!document.body.textContent.includes("돈을 버나요") && document.body.textContent.includes("기존 파일 2개를 바꿉니다"))); await press("처음으로"); await press("내보내기"); await wait("기억한 용도", async () => (await control("용도")).value === "non_commercial")`);
  check("취미라고 답하면 바로 내보낼 수 있고 다음에도 기억한다", true);
  await run(`await fill("용도", "상업용"); await press("네, 출처를 채우겠습니다"); await fill("얻은 방법", "직접 제작"); await fill("제작자", "시험하는 사람")`);
  await shot("source-dialog");
  await run(`await press("저장"); await wait("풀림", () => button("3개 내보내기") || (!document.body.textContent.includes("돈을 버나요") && document.body.textContent.includes("기존 파일 2개를 바꿉니다"))); await press("모든 에셋"); await openTile("새 그림"); await heading("새 그림"); await openSide("정보와 출처"); await see("상업용으로 쓸 수 있음")`);
  check("출처를 채우면 권리가 확인된다", true);

  // 시트로 묶기 (REQ-M12-01)
  await run(`await press("목록"); await press("모든 에셋"); await mark("예제 1"); await mark("예제 2"); await press("시트로 묶기"); await fill("새 에셋 이름", "예제 모음"); await fill("한 줄의 칸 수", "2")`);
  await shot("sheet-pack");
  await run(`await press("시트 만들기"); await see("시트로 묶습니다"); await openTile("예제 모음"); await heading("예제 모음"); await see("이 그림을 쓸까요?"); await press("고치기"); await openSide("자세한 설정"); await see("2개, 한 프레임 128 × 128")`);
  check("고른 그림을 시트 한 장으로 묶는다", true);
  await shot("sheet");
  // 다시 나누기 (REQ-M12-02)
  await run(`await press("다시 나누기"); await fill("줄마다 붙일 이름", "walk 북쪽 2"); await see("읽을 수 없습니다"); await fill("줄마다 붙일 이름", "walk N 2"); await see("2칸씩 1줄로 나눕니다")`);
  await shot("sheet-split");
  await run(`await press("나누기"); await see("walk_N: 1~2번")`);
  check("줄마다 이름을 붙여 프레임으로 나눈다", true);
  await run(`await press("도트 그림 만들기"); await see("3번 결과"); await see("이 그림을 쓸까요?"); await see("walk_N: 1~2번"); await press("시트 전체 보기"); await see("3번 결과 256 × 128")`);
  check("시트를 변환해도 프레임이 남는다", true);

  // 움직이는 그림 (REQ-M12-04)
  pick(join(process.cwd(), "tests/fixtures/anim/blink.gif"));
  // MCP로 만든 파일처럼 서비스 버튼으로 출처를 채워 가져온다 (TC-M18-12).
  await run(`await press("가져오기"); await press("PixelLab에서 만든 그림"); await fill("모델이나 버전", "create_character (MCP)"); await press("파일 고르기"); await press("1개 가져오기"); await heading("blink"); await press("모든 에셋")`);
  check("파일 하나만 가져오면 바로 열린다", true);
  await run(`await openTile("blink"); await heading("blink"); await openSide("정보와 출처"); await see("PixelLab, create_character (MCP)"); await see("https://www.pixellab.ai"); await openSide("자세한 설정"); await press("모든 프레임 펼치기"); await see("3개, 한 프레임 128 × 128"); await press("멈춤"); await see("다음 프레임")`);
  const frame = async () => {
    const box = await run(`const c = document.querySelector("canvas[aria-label]"); c.scrollIntoView({ block: "center" }); await new Promise((r) => setTimeout(r, 300)); const { x, y, width, height } = c.getBoundingClientRect(); return { x: x + scrollX, y: y + scrollY, width, height }`);
    return (await send("Page.captureScreenshot", { format: "png", clip: { ...box, scale: 1 } })).data;
  };
  // 프레임은 큰 칸에 나오고, 화면 가득 볼 수 있다.
  const wide = await run(`return document.querySelector("canvas[aria-label]").getBoundingClientRect().width`);
  const full = await run(`return JSON.stringify(button("화면 가득 보기").getBoundingClientRect())`).then(JSON.parse);
  for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: full.x + 9, y: full.y + 9, button: "left", buttons: 1, clickCount: 1 });
  const filled = await run(`await wait("화면 가득", () => button("작게 보기")); await new Promise((r) => setTimeout(r, 500)); return { width: document.querySelector("canvas[aria-label]").getBoundingClientRect().width, box: document.querySelector("section[aria-label='움직이는 모습']").clientHeight - innerHeight }`);
  await shot("anim-full");
  await run(`await press("작게 보기"); await wait("돌아옴", () => !document.fullscreenElement)`);
  check("프레임을 큰 화면으로 본다", wide >= 256 && filled.width > wide && filled.box === 0, { wide, filled });
  // 전체 화면을 거절당해도 창 안을 채운다.
  const refused = await run(`const real = Element.prototype.requestFullscreen; Element.prototype.requestFullscreen = () => Promise.reject(new TypeError("not granted"));
    await press("화면 가득 보기"); await wait("창 가득", () => button("작게 보기")); await new Promise((r) => setTimeout(r, 300));
    const { width, height } = document.querySelector("section[aria-label='움직이는 모습']").getBoundingClientRect(); const fills = width === innerWidth && height === innerHeight;
    await press("작게 보기"); await wait("작게", () => button("화면 가득 보기")); Element.prototype.requestFullscreen = real; return fills`);
  check("전체 화면을 거절당해도 창을 가득 채운다", refused);
  const before = await frame();
  await run(`await press("다음 프레임")`);
  await sleep(200);
  check("움직이는 그림을 펼치고 프레임을 넘겨 본다", before !== (await frame()));
  await shot("anim");
  // 다듬기 (REQ-M06-05, 06)
  await run(`await openSide("자세한 설정"); await tick("외곽선 두르기"); await tick("혼자 있는 픽셀 없애기"); await tick("프레임 사이의 깜빡임 줄이기"); await press("미리보기")`);
  await sleep(1500);
  await shot("finish");
  await run(`await press("도트 그림 만들기"); await see("3번 결과")`);
  check("다듬는 단계를 켜고 저장한다", true);

  // ASE, PSD, SVG (REQ-M02-08, REQ-M05-05)
  const add = async (file, note) => {
    pick(join(process.cwd(), "tests/fixtures/layered", file));
    await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); ${note ? `await see("${note}"); await press("모든 에셋 보기")` : `await heading("${file.split(".")[0]}"); await press("모든 에셋")`}`);
  };
  await add("slime.aseprite");
  await run(`await openTile("slime"); await heading("slime"); await openSide("자세한 설정"); await press("모든 프레임 펼치기"); await see("4개, 한 프레임 64 × 64"); await see("walk: 3~4번")`);
  await shot("ase");
  check("ASE의 프레임과 태그를 시트로 펼친다", true);
  await add("ball.psd");
  await run(`await openTile("ball"); await heading("ball"); await see("64 × 64")`);
  await sleep(800);
  await shot("psd");
  check("PSD를 연다", true);
  await add("badge.svg", "never.png");
  await run(`await openTile("badge"); await heading("badge"); await openSide("자세한 설정"); await fill("긴 변(픽셀)", "300"); await press("이 크기로 그리기"); await see("300 × 300"); await see("SVG를 그린 그림에서")`);
  await sleep(800);
  await shot("svg");
  check("SVG를 고른 크기로 그린다", true);

  // 태그와 검색 (REQ-M03-02)
  await run(`await press("목록"); await mark("slime"); await mark("ball"); await see("2개 선택"); await press("태그"); await fill("붙일 태그", "한복, 밤 풍경"); await press("저장"); await see("에셋 2개의 태그를 바꿨습니다")`);
  await run(`await fill("이름이나 태그 찾기", "한복"); await heading("에셋 2개")`);
  await shot("search");
  await run(`await openTile("slime"); await heading("slime"); await openSide("정보와 출처"); await see("밤 풍경, 한복"); await press("목록"); await press("조건 지우기")`);
  check("태그를 붙이고 두 글자로 찾는다", true);

  // 설정과 외부 프로그램 (REQ-M18-01, REQ-M24-03). Aseprite 대신 시험용 실행 파일을 쓴다.
  execFileSync("cargo", ["build", "-q", "-p", "studio-adapters", "--example", "fake_tool"], { stdio: "inherit" });
  const broken = join(temp, "tiles.aseprite");
  writeFileSync(broken, "broken");
  pick(broken);
  await run(`await press("가져오기"); await tick("읽지 못한 파일도 보관하기"); await press("파일 고르기"); await press("1개 가져오기"); await see("보관만"); await tick("읽지 못한 파일도 보관하기"); await press("모든 에셋 보기"); await openTile("tiles"); await heading("tiles"); await see("Aseprite로 펼치기")`);
  pick(join(process.cwd(), "Cargo.toml"));
  await run(`await press("설정"); await press("Aseprite 고르기"); await see("입력값이 올바르지 않습니다")`);
  pick(join(process.cwd(), "target/debug/examples/fake_tool.exe"));
  await run(`await press("Aseprite 고르기"); await see("버전 1.3.0-시험"); await fill("동시에 쓸 코어 수", "0"); await press("저장"); await see("1부터"); await see("입력값이 올바르지 않습니다"); await fill("동시에 쓸 코어 수", "2"); await press("저장"); await see("설정을 저장했습니다")`);
  await shot("settings");
  const saved = JSON.parse(readFileSync(join(temp, "settings.json"), "utf8"));
  check("프로그램과 자원 상한을 확인하고 저장한다", saved.limits.threads === 2 && saved.tools.aseprite.endsWith("fake_tool.exe"));

  // API 키 (REQ-M18-06). 시험에서는 Windows에 저장하지 않고 앱이 켜져 있는 동안만 기억한다.
  const secret = "smoke-secret-0123456789";
  await run(`await fill("Retro Diffusion API 키", "짧음"); await press("Retro Diffusion 키 저장"); await see("API 키의 모양이 아닙니다"); await fill("Retro Diffusion API 키", ${JSON.stringify(secret)}); await press("Retro Diffusion 키 저장"); await see("Retro Diffusion: 키를 저장했습니다")`);
  await shot("services");
  const holds = (path) => readFileSync(path).includes(secret);
  const all = (dir) => readdirSync(dir, { recursive: true, withFileTypes: true }).filter((f) => f.isFile()).map((f) => join(f.parentPath, f.name));
  check("키가 화면과 파일에 남지 않는다", !(await run(`return document.documentElement.outerHTML.includes(${JSON.stringify(secret)})`)) && !all(temp).filter((p) => !p.includes("webview") && !p.endsWith("library.lock")).some(holds));

  // 유료 생성 (REQ-M18-04, REQ-M18-11). 시험용 서버로만 보낸다.
  await run(`await press("처음으로"); await press("AI로 그림 만들기"); await heading("AI로 그림 만들기"); await fill("설명", "blue knight"); await press("비용 확인하기"); await see("$0.05가 듭니다"); await see("남은 돈: $9.50")`);
  await shot("generate");
  await run(`await fill("너비", "64"); await wait("비용이 사라짐", () => !document.body.innerText.includes("$0.05"))`);
  check("비용을 보고 내용을 바꾸면 다시 확인해야 한다", orders.free === 1 && orders.paid === 0, orders);
  await run(`await press("비용 확인하기"); await press("$0.05 쓰고 만들기"); await press("에셋 열기"); await heading("blue knight"); await openSide("정보와 출처"); await see("Retro Diffusion, rd_lite"); await see("https://retrodiffusion.ai"); await see("설명: blue knight"); await see("비용: $0.05")`);
  await shot("generated");
  check("허락한 뒤에 한 번만 보내고 비용을 남긴다", orders.paid === 1, orders);
  // 서비스 약관을 버튼으로 채우고 사본만 넣으면 상업용으로 쓸 수 있다.
  await run(`await see("상업용으로 내보낼 수 없음"); await press("출처 고치기"); await fill("라이선스 추가", "새 라이선스 입력"); await press("Retro Diffusion 약관으로 채우기"); await see("PDF로 저장한 뒤"); await press("저장"); await see("증빙 파일 없음"); await see("상업용으로 내보낼 수 없음")`);
  const proof = join(temp, "terms.pdf");
  writeFileSync(proof, "%PDF-1.7 terms");
  pick(proof);
  await run(`await press("출처 고치기"); await press("연결 끊기"); await fill("라이선스 추가", "새 라이선스 입력"); await press("Retro Diffusion 약관으로 채우기"); await press("증빙 파일 고르기"); await see("terms.pdf")`);
  await shot("service-terms");
  await run(`await press("저장"); await see("상업용으로 쓸 수 있음"); await see("(증빙 있음)")`);
  check("서비스 약관은 사본을 넣어야 확인된다", true);
  await run(`await press("설정"); await fill("PixelLab API 키", ${JSON.stringify(secret)}); await press("PixelLab 키 저장"); await see("PixelLab: 키를 저장했습니다"); await press("처음으로"); await press("AI로 그림 만들기"); await fill("서비스", "PixelLab"); await fill("설명", "red knight"); await press("비용 확인하기"); await see("많아야 약 $0.01가 듭니다"); await see("가격표로 어림했습니다"); await see("남은 횟수: 40번")`);
  await shot("generate-pixellab");
  await run(`await press("$0.01 쓰고 만들기"); await press("에셋 열기"); await heading("red knight"); await openSide("정보와 출처"); await see("PixelLab, pixflux"); await see("https://www.pixellab.ai"); await see("비용: $0.00 (무료나 구독 횟수를 씀)")`);
  check("견적이 없는 서비스는 어림한 금액이라고 알린다", orders.pixellab === 1 && orders.paid === 1, orders);
  await run(`await press("설정"); await press("PixelLab 키 지우기"); await press("Retro Diffusion 키 지우기"); await see("Retro Diffusion API 키"); await press("처음으로"); await press("AI로 그림 만들기"); await see("API 키가 필요합니다"); await press("설정에서 넣기")`);

  // 배경 제거 (REQ-M18-09). 목록만 보고 닫는다. 승인하지 않았으므로 아무것도 받지 않아야 한다.
  await run(`await press("깊이 뽑기에 쓸 AI 모델 보기"); await see("Depth Anything V2 Small"); await see("라이선스 Apache-2.0"); await press("닫기"); await press("배경 제거에 쓸 AI 모델 보기"); await see("BiRefNet lite"); await see("라이선스 MIT"); await see("huggingface.co")`);
  await shot("models");
  await run(`await press("닫기"); await press("모든 에셋"); await openTile("예제 0"); await heading("예제 0"); await openSide("자세한 설정"); await see("설정에서 모델을 먼저 받아 주세요"); await see("깊이 뽑기에 쓸 AI 모델을 먼저 받아 주세요")`);
  check("승인하기 전에는 모델을 받지 않는다", (await run(`return !button("배경 지우기") && !button("깊이 그림 만들기")`)) && !existsSync(join(temp, "models")));

  await run(`await press("모든 에셋"); await openTile("tiles"); await heading("tiles"); await press("Aseprite로 펼치기"); await see("프레임으로 나눈 시트에서 바꿉니다")`);
  await shot("aseprite");
  check("앱이 읽지 못한 파일을 외부 프로그램으로 펼친다", true);

  // 소리 (REQ-M16-03, 04). FFmpeg 대신 시험용 실행 파일을 쓴다. 소리는 실제 파일이다.
  const bin = join(temp, "ffmpeg");
  mkdirSync(bin);
  for (const name of ["ffmpeg.exe", "ffprobe.exe"]) copyFileSync(join(process.cwd(), "target/debug/examples/fake_tool.exe"), join(bin, name));
  pick(join(bin, "ffmpeg.exe"));
  await run(`await press("설정"); await press("FFmpeg 고르기"); await see("버전 9.1-시험 (GPLv3)")`);
  await shot("settings-ffmpeg");
  pick(join(process.cwd(), "tests/fixtures/audio/tone.wav"));
  await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("tone"); await see("0.5초, 모노, 22,050Hz")`);
  const plays = `await wait("소리를 읽음", () => document.querySelector("audio")?.readyState >= 1); const a = document.querySelector("audio"); a.muted = true; a.currentTime = 0.2; await a.play(); return [a.src.split("/").pop(), a.duration, a.currentTime]`;
  const [first, length, at] = await run(plays);
  check("소리를 들어 볼 수 있고 자리를 옮긴다", Math.abs(length - 0.5) < 0.1 && at >= 0.2, [length, at]);
  await run(`await fill("품질", "좋은 음질"); await press("OGG로 바꾸기"); await see("이 소리를 쓸까요?")`);
  await shot("sound");
  const [second] = await run(plays);
  check("OGG로 바꾼 결과를 듣고 쓰기로 한다", second !== first && (await run(`await press("이 소리 쓰기"); await see("이 소리를 쓰기로 했습니다"); return true`)));
  await run(`await press("목록"); await mark("tone"); await see("1개 선택"); await press("소리 1개를 OGG로"); await see("소리 1개의 원본에서")`);
  await shot("sound-many");
  await run(`await press("닫기"); await press("선택 해제")`);
  check("목록에서 고른 소리를 한꺼번에 바꿀 수 있다", true);

  // 폴더와 ZIP (REQ-M02-06, 07)
  pick(join(process.cwd(), "tests/fixtures/bundle"));
  await run(`await press("가져오기"); await press("폴더 고르기"); await see("bundle/maps/town.tmx 외 2개"); await press("2개 가져오기"); await see("보관만"); await see("변환 가능"); await press("모든 에셋 보기")`);
  await run(`await openTile("town"); await heading("town"); await openSide("정보와 출처"); await unfold("함께 보관한 파일 2개"); await see("tiles/town.tsx")`);
  await shot("bundle");
  check("폴더의 지도와 타일 그림이 한 에셋이 된다", true);
  await run(`await press("목록"); await openTile("hero"); await heading("hero"); await openSide("자세한 설정"); await see("4개, 한 프레임 32 × 32"); await see("walk: 1~4번")`);
  check("시트 옆의 JSON에서 프레임을 읽는다", true);
  pick(join(process.cwd(), "tests/fixtures/escape.zip"));
  await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await see("바깥을 가리키는 이름")`);
  await shot("bad-zip");
  check("폴더 밖에 파일을 만들려는 ZIP을 거부한다", !existsSync(join(process.cwd(), "tests/escaped.txt")));

  // 3D 모델 (REQ-M07-01)
  pick(...["robot.gltf", "robot.bin", "robot.png"].map((f) => join(process.cwd(), "tests/fixtures/model", f)));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("robot.gltf 외 2개"); await press("1개 가져오기"); await heading("robot"); await see("무엇을 만들까요?"); await openSide("정보와 출처"); await see("가로 1m, 높이 1.7m, 깊이 1m"); await see("walk 1.2초"); await see("문제가 없습니다.")`);
  await shot("model");
  check("3D 모델의 크기와 애니메이션을 보여 준다", true);
  // 동작이 든 모델은 열면 움직이고, 멈추거나 처음 자세로 되돌릴 수 있다. (TC-M07-12)
  const moving = await run(`const view = () => document.querySelector("[data-size]"); await wait("모양", () => view()?.dataset.size);
    const look = () => { const to = new OffscreenCanvas(256, 128).getContext("2d"); to.drawImage(view().querySelector("canvas"), 0, 0, 256, 128); return to.getImageData(0, 0, 256, 128).data; };
    const later = () => new Promise((r) => setTimeout(r, 300)); const differ = (a, b) => a.reduce((n, v, i) => n + (Math.abs(v - b[i]) > 20), 0);
    const a = look(); await later(); const b = look(); await press("멈춤"); const c = look(); await later(); const d = look();
    await fill("동작", "동작: 멈춘 자세"); await later(); const e = look(); await fill("동작", "동작: walk 1.2초"); await press("재생"); await later(); const f = look(); await fill("동작", "동작: 멈춘 자세"); await later();
    return { played: differ(a, b), paused: differ(c, d), moved: differ(e, f), restored: differ(e, look()) }`);
  check("TC-M07-12 동작을 재생하고 멈추고 멈춘 자세로 되돌린다", moving.played > 20 && moving.paused === 0 && moving.moved > 20 && moving.restored === 0, moving);

  // 모델을 돌려 본다. (TC-M07-09)
  const drawn = `const view = () => document.querySelector("[data-size]");
    // 지금 그려진 그림의 가운데를 128칸 높이로 줄인 것. 옆 칸을 여닫아 너비가 달라져도 같다.
    const look = () => {
      const from = view().querySelector("canvas"), to = new OffscreenCanvas(128, 128).getContext("2d");
      const side = Math.min(from.width, from.height);
      to.drawImage(from, (from.width - side) / 2, (from.height - side) / 2, side, side, 0, 0, 128, 128);
      return to.getImageData(0, 0, 128, 128).data;
    };
    // 빈 곳인지 아닌지가 다른 칸의 비율
    const apart = (a, b) => { let n = 0; for (let i = 3; i < a.length; i += 4) n += (a[i] > 127) !== (b[i] > 127); return n / (a.length / 4); };
    await wait("모양", () => view()?.dataset.size);
    const still = document.querySelector('[aria-label="동작"]'); if (still && still.value !== "still") await fill("동작", "동작: 멈춘 자세");
    await new Promise((r) => setTimeout(r, 500));`;
  const robot = await run(`${drawn} window.first = look(); const p = first; let brown = 0;
    for (let i = 0; i < p.length; i += 4) brown += p[i + 3] > 200 && p[i] > p[i + 2] * 1.8;
    return { size: view().dataset.size, brown, filled: apart(p, new Uint8ClampedArray(p.length)) }`);
  check("TC-M07-09 모델이 실제 크기로 그려진다", robot.size === "1.000 1.700 1.000" && robot.filled > 0.05, robot);
  check("함께 둔 그림이 입혀진다", robot.brown > 200, robot);
  const mid = await run(`const b = document.querySelector("[data-size]").getBoundingClientRect(); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }`);
  const mouse = (type, x, y, more) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: 1, ...more });
  await mouse("mousePressed", mid.x, mid.y, { clickCount: 1 });
  await mouse("mouseMoved", mid.x + 120, mid.y + 30);
  await mouse("mouseReleased", mid.x + 120, mid.y + 30, { clickCount: 1 });
  const turned = await run(`${drawn} window.second = look(); return apart(first, second)`);
  await mouse("mouseWheel", mid.x, mid.y, { button: "none", buttons: 0, deltaX: 0, deltaY: -300 });
  const near = await run(`${drawn} return apart(second, look())`);
  await shot("model-turned");
  await run(`document.querySelector("[data-size]").focus()`);
  await send("Input.dispatchKeyEvent", { type: "keyDown", key: "ArrowLeft", code: "ArrowLeft", windowsVirtualKeyCode: 37, modifiers: 8 });
  const back = await run(`${drawn} const before = look(); await press("확대"); const zoomed = apart(before, look()); await press("처음 위치로"); return { zoomed, home: apart(first, look()) }`);
  check("모델을 돌리고 확대하고 처음으로 되돌린다", turned > 0.01 && near > 0.01 && back.zoomed > 0.01 && back.home === 0, { turned, near, back });
  check("모델을 닫으면 GPU 자원을 놓는다", await run(`const gl = document.querySelector("[data-size] canvas").getContext("webgl2"); const open = gl.isContextLost(); await press("목록"); await tile("robot"); return !open && gl.isContextLost()`));

  // 목록에는 모델을 그린 작은 그림이 보인다. (TC-M03-06)
  const small3d = await run(`let picture; await wait("작은 그림", async () => (picture = (await tile("robot")).querySelector("img"))?.naturalWidth === 256); return (await tile("robot")).innerText`);
  await shot("library-model");
  check("TC-M03-06 목록에서 3D 모델을 작은 그림으로 보여 준다", !small3d.includes("GLTF"), small3d);

  // 배경은 캐릭터 칸에 맞춰 줄이지 않는다.
  pick(join(process.cwd(), "tests/fixtures/pixeloe/town.png"));
  await run(`await press("가져오기"); await fill("분류", "배경"); await press("파일 고르기"); await press("1개 가져오기"); await heading("town"); await see("원본 크기 그대로 (384 × 256)")`);
  await shot("whole");
  await run(`await press("도트 그림 만들기"); await see("2번 결과 384 × 256"); await see("바로 쓸 수 있습니다.")`);
  check("배경은 원본 크기 그대로 도트가 된다", await run(`await press("고치기"); return (await control("결과 크기")).value === "whole" && (await control("도트 크기")).value === "2"`));
  await shot("whole-made");

  // 지우고 되살린다. (TC-M21-06, TC-M03-07)
  await run(`await press("2번 결과 지우기"); await see("2번 결과를 지웠습니다."); await wait("원본만", () => !button("2번 결과 지우기") && !document.body.textContent.includes("2번 결과 384"))`);
  await shot("result-deleted");
  await run(`await press("되돌리기"); await see("2번 결과 384 × 256")`);
  check("결과 하나만 지우고 되돌린다", true);
  const newest = `await wait("새 목록", () => /^2D\\s+town\\s+확인 전/.test(all('[role="option"]')[0]?.innerText.trim()))`;
  const total = `Number(document.querySelector("h1").textContent.replace(/\\D/g, ""))`;
  const gone = await run(`await press("목록"); ${newest}; const before = ${total}; await mark("town"); await see("1개 선택"); document.querySelector('[role="listbox"]').dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); await heading("town"); await openSide("정보와 출처"); await press("에셋 지우기"); await see("에셋 1개를 지웠습니다."); await wait("줄어듦", () => ${total} === before - 1); await wait("선택에서 빠짐", () => !document.body.innerText.includes("개 선택"));
    await fill("상태", "지운 것"); await see("지운 에셋 1개"); return before`);
  await shot("library-deleted");
  await run(`await openTile("town"); await see("지운 에셋입니다."); await press("되살리기"); await see("에셋을 되살렸습니다"); await press("목록"); await see("지운 에셋 0개"); await press("조건 지우기"); await wait("돌아옴", () => ${total} === ${gone}); ${newest}`);
  check("에셋을 지우면 목록에서 빠지고 지운 것에서 되살린다", true);
  await run(`await mark("town"); await mark("robot"); await see("2개 선택"); await press("지우기"); await see("에셋 2개를 지웠습니다."); await wait("줄어듦", () => ${total} === ${gone} - 2); await press("되돌리기"); await see("되돌렸습니다"); await wait("돌아옴", () => ${total} === ${gone}); ${newest}; await openTile("town"); await heading("town"); await see("2번 결과 384 × 256")`);
  check("고른 에셋을 한꺼번에 지우고 되돌린다", true);

  await run(`await press("고치기"); await fill("결과 크기", "규격에 맞추기 (128 × 128)"); await press("미리보기"); await see("미리보기(저장 안 됨) 128 × 128"); await press("가져오기"); await fill("분류", "캐릭터")`);

  // 규격
  await run(`await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "직접 정하기"); await fill("너비", "0"); await fill("너비", "3"); await fill("너비", "384")`);
  check("너비를 지웠다 다시 써도 기준점이 가운데다", await run(`return (await control("가로 위치")).value === "192"`), await run(`return (await control("가로 위치")).value`));
  await shot("preset-own");
  await run(`document.querySelector("dialog[open] button").click(); await wait("창 닫힘", () => !document.querySelector("dialog")); await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "옆모습 캐릭터 128"); await see("옆으로 걷고 뛰는 게임에 맞습니다")`);
  await shot("preset-ready");
  await run(`await press("이 규격 쓰기"); await see("옆모습 캐릭터 128: 128 × 128")`);
  check("준비된 규격을 이름만 보고 고른다", true);
  await run(`await press("규격 바꾸기"); await fill("규격", "직접 정하기"); await fill("이름", "작은 캐릭터"); await fill("너비", "64"); await fill("높이", "64"); await fill("3D 삼각형 상한", "20"); await fill("3D 카메라 각도", "30도 (2:1 쿼터뷰)"); await fill("3D 방향 수", "4방향"); await fill("1m의 픽셀 수", "24")`);
  await shot("preset-dialog");
  await run(`await press("이 규격 쓰기"); await see("작은 캐릭터: 64 × 64")`);
  check("새 규격을 만들어 쓴다", true);

  // 규격을 어긴 3D 모델은 예외 사유가 있어야 쓸 수 있다. (REQ-M07-02, REQ-M20-06)
  await run(`await press("모든 에셋"); await openTile("robot"); await heading("robot"); await openSide("정보와 출처"); await see("고칠 것이 있음. 오류 1개"); await see("오류: 삼각형이 24개로 상한 20개보다 많습니다")`);
  await shot("model-check");
  await run(`await openSide("자세한 설정"); await press("그대로 쓸지 정하기"); await see("오류를 고치거나 예외로 허용해야 쓸 수 있습니다.")`);
  check("규격을 어긴 모델은 쓰기로 정할 수 없다", await run(`return !button("이 모델 쓰기")`));

  // 규격에 맞지 않는 원본은 예외 사유가 있어야 쓸 수 있다.
  await run(`await press("모든 에셋"); await openTile("예제 0"); await heading("예제 0"); await openSide("자세한 설정"); await press("그대로 쓸지 정하기"); await see("누르면 검사합니다"); await press("이 그림 쓰기"); await see("예외로 허용")`);
  check("검사 오류가 있으면 쓰기로 정할 수 없다", await run(`return !button("이 그림 쓰기")`));
  await run(`all("label input[type=checkbox]").filter((c) => c.labels[0].innerText.includes("예외로 허용")).forEach((c) => c.click());
    await fill("사유", "참고용 원본"); await press("이 그림 쓰기"); await see("이 그림을 쓰기로 했습니다")`);
  check("예외와 사유를 적으면 쓸 수 있다", true);

  // 같은 로봇이면 형식이 달라도 같은 크기와 방향으로 보인다. FBX는 cm 단위에 Z축이 위다.
  const models = join(process.cwd(), "tests/fixtures/model");
  const holed = readFileSync(join(models, "robot-text.fbx"), "utf8").replace(",1,5,7,-4", "").replace("PolygonVertexIndex: *24", "PolygonVertexIndex: *20");
  writeFileSync(join(temp, "구멍.fbx"), holed);
  // 버퍼와 그림을 글로 품은 glTF. 몸은 밝은 회색이고, VRM처럼 마음대로 더한 정점 속성이 있다.
  const inline = JSON.parse(readFileSync(join(models, "robot.gltf"), "utf8"));
  const inside = (type, f) => `data:${type};base64,${readFileSync(join(models, f), "base64")}`;
  inline.buffers[0].uri = inside("application/octet-stream", "robot.bin");
  inline.images[0].uri = inside("image/png", "robot.png");
  inline.materials[0].pbrMetallicRoughness = { baseColorFactor: [0.8, 0.8, 0.8, 1], metallicFactor: 0 };
  for (const { primitives: [p] } of inline.meshes) p.attributes._OUTLINE = p.attributes.POSITION;
  writeFileSync(join(temp, "robot gltf.gltf"), JSON.stringify(inline));
  for (const [name, ...others] of [["robot.gltf"], ["robot.glb"], ["robot.fbx", "robot.png"], ["robot.obj", "robot.mtl", "robot.png"]]) {
    const title = name.replace(".", " ");
    const main = join(temp, `${title}.${name.split(".")[1]}`);
    if (!existsSync(main)) copyFileSync(join(models, name), main);
    for (const f of others) copyFileSync(join(models, f), join(temp, f));
    pick(main, ...others.map((f) => join(temp, f)));
    await run(`await press("가져오기"); await press("파일 고르기"); await see("${title}"); await press("1개 가져오기"); await heading("${title}")`);
    const same = await run(`${drawn} const now = look(); let brown = 0; for (let i = 0; i < now.length; i += 4) brown += now[i + 3] > 200 && now[i] > now[i + 2] * 1.8; let burnt = 0; for (let i = 0; i < now.length; i += 4) burnt += now[i + 3] === 255 && now[i] + now[i + 1] + now[i + 2] === 765; return { size: view().dataset.size, apart: apart(first, now), brown, burnt }`);
    await shot(`model-${name.split(".")[1]}`);
    check(`${title}도 처음 glTF와 같은 모양으로 보인다`, same.size === "1.000 1.700 1.000" && same.apart < 0.01 && same.brown > 200, same);
    check(`${title}의 밝은 곳이 하얗게 타지 않는다`, same.burnt < 100, same);
  }

  // 표준 좌표로 맞추기 (REQ-M07-03, REQ-M10-01). Blender 대신 시험용 실행 파일을 쓴다.
  const blender = join(temp, "blender.exe");
  copyFileSync(join(process.cwd(), "target/debug/examples/fake_tool.exe"), blender);
  pick(blender);
  await run(`await press("설정"); await press("Blender 고르기"); await see(${JSON.stringify(blender)}); await see("버전 5.2.6 LTS")`);
  await shot("settings-blender");
  await run(`await press("모든 에셋"); await openTile("robot fbx"); await heading("robot fbx"); await openSide("자세한 설정"); await press("맞춘 GLB 만들기"); await wait("새 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("2번 결과"))); await openSide("정보와 출처"); await see("GLB, ")`);
  const rebuilt = await run(`${drawn} return { size: view().dataset.size, apart: apart(first, look()) }`);
  check("FBX를 Blender로 바꾼 GLB가 같은 모양으로 보인다", rebuilt.size === "1.000 1.700 1.000" && rebuilt.apart < 0.01, rebuilt);
  await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await openSide("자세한 설정"); await press("맞춘 GLB 만들기"); await see("이미 표준 좌표에 맞습니다")`);
  await run(`await fill("파일의 1이 뜻하는 길이", "키를 정해서 맞추기"); await fill("키(m)", "0"); await see("키는 0보다 커야 합니다."); if (button("맞춘 GLB 만들기")) throw new Error("키가 0인데 누를 수 있다"); await fill("키(m)", "0.85"); await see("맞춘 뒤: 가로 50cm, 높이 85cm, 깊이 50cm"); await press("맞춘 GLB 만들기"); await wait("새 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("2번 결과")))`);
  await run(`all("h2").find((h) => h.textContent === "표준 좌표로 맞추기").scrollIntoView()`);
  await shot("model-normalize");
  const small = await run(`${drawn} return view().dataset.size`);
  check("TC-M07-03 GLB의 키를 정해 맞춘다", small === "0.500 0.850 0.500", small);
  // 방향마다 그려 시트로 만든다 (REQ-M10-02).
  await run(`await see("4방향, 카메라 각도 30도, 1m에 24픽셀, 한 장 64 × 64"); await see("멈춘 자세를 그립니다"); await press("도트 그림 만들기"); await heading("robot glb 4방향"); await see("왼쪽")`);
  await shot("model-render");
  check("TC-M10-02 모델을 규격의 네 방향으로 그린 시트가 새 에셋이 된다", await run(`await press("시트 전체 보기"); await see("64 × 256"); return true`));
  // 동작을 골라 프레임으로 나눈다 (REQ-M10-04). 1.2초를 초당 12장으로 나누면 14장이다.
  await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await see("지금 보이는 동작(idle 0.5초)"); await fill("동작", "walk 1.2초"); await see("지금 보이는 동작(walk 1.2초)을 4방향으로 그립니다."); await openSide("자세한 설정"); await see("초당 12장으로 나누어")`);
  await shot("model-motion");
  await run(`await press("도트 그림 만들기"); await heading("robot glb walk 4방향"); await see("왼쪽")`);
  await shot("model-motion-made");
  check("고른 동작이 방향마다 한 줄에 놓인 시트가 새 에셋이 된다", await run(`await press("시트 전체 보기"); await see("896 × 256"); return true`));
  // 동작이 없는 모델에는 없다고 적는다 (REQ-M09-04).
  pick(join(models, "marker.glb"));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("marker"); await press("1개 가져오기"); await heading("marker"); await see("파일에 동작이 없어 멈춘 자세만 그릴 수 있습니다.")`);
  check("동작이 없는 모델에서는 동작을 고를 수 없다", await run(`return !document.querySelector('[aria-label="동작"]')`));
  // 참고 그림은 크게 그려 값과 뜻을 함께 보이고, 도트로 바꾸는 칸은 없다 (REQ-M10-06).
  await run(`await press("깊이"); await see("참고 그림은 멈춘 자세만 그립니다.");`);
  await shot("model-look");
  await run(`await press("참고 그림 만들기"); await heading("marker 깊이 4방향"); await see("왼쪽"); await openSide("정보와 출처"); await see("앞뒤로 1.00m 떨어져"); await see("AI가 짐작한 것이 아닙니다")`);
  await shot("model-depth");
  check("TC-M10-06 참고 그림은 무엇을 잰 것인지 적고 도트로 바꾸지 않는다", await run(`await press("시트 전체 보기"); await see("1024 × 4096"); return !button("도트 그림 만들기") && !button("고치기")`));
  // FBX도 한 번 눌러 시트까지 만든다. 맞춘 GLB는 원래 에셋에 남는다 (REQ-M10-05).
  await run(`await press("모든 에셋"); await openTile("robot fbx"); await heading("robot fbx"); await press("원본"); await openSide("자세한 설정");  await see("그리기 전에 GLB로 맞추고"); await fill("동작", "walk 1.2초"); await fill("모델의 높이(m)", "0"); await see("높이는 0보다 커야 합니다."); if (button("도트 그림 만들기")) throw new Error("높이가 0인데 누를 수 있다"); await fill("모델의 높이(m)", "0.85")`);
  await shot("model-at-once");
  await run(`await press("도트 그림 만들기"); await heading("robot fbx walk 4방향"); await see("왼쪽"); await press("시트 전체 보기"); await see("896 × 256")`);
  const sheet = true;
  const kept = await run(`await press("모든 에셋"); await openTile("robot fbx"); await heading("robot fbx"); await see("3번 결과"); ${drawn} return view().dataset.size`);
  check("TC-M10-05 FBX에서 시트까지 한 번에 만들고 맞춘 모델도 남긴다", sheet && kept === "0.500 0.850 0.500", { sheet, kept });

  pick(join(temp, "구멍.fbx"));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("구멍"); await press("1개 가져오기"); await see("함께 쓰는 파일이 없거나 열리지 않습니다"); await press("열기"); await heading("구멍"); await openSide("정보와 출처"); await see("고칠 것이 있음. 오류 1개, 주의 1개"); await see("구멍이나 열린 가장자리 1개")`);
  const opened = await run(`return all("details").some((d) => d.open && d.textContent.startsWith("고칠 것이 있음"))`);
  const spots = await run(`${drawn} const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i++) n += Math.abs(a[i] - b[i]) > 20; return n; };
    const plain = look(); await press("모양에서 보기"); await wait("표시", () => button("표시 지우기")); await new Promise((r) => setTimeout(r, 100)); return differ(plain, look())`);
  await shot("model-spots");
  const cleared = await run(`${drawn} const with_ = look(); await press("표시 지우기"); await wait("지움", () => button("모양에서 보기")); await new Promise((r) => setTimeout(r, 100)); let n = 0; const b = look(); for (let i = 0; i < b.length; i++) n += Math.abs(b[i] - with_[i]) > 20; return n`);
  check("검사에서 찾은 구멍을 모양에서 짚어 준다", spots > 10 && cleared > 10, { spots, cleared });
  // 삼각형 상한이 없는 규격으로 바꾸면 주의만 남는다.
  await run(`await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "옆모습 캐릭터 128 (1판)"); await press("이 규격 쓰기"); await see("옆모습 캐릭터 128: "); await press("모든 에셋"); await openTile("구멍"); await heading("구멍"); await openSide("정보와 출처"); await see("쓸 수 있음. 주의 1개")`);
  const folded = await run(`const d = all("details").find((d) => d.textContent.startsWith("쓸 수 있음")); const before = d.open; d.querySelector("summary").click(); return [before, d.open]`);
  check("검사 결과는 고칠 것이 있을 때만 펼쳐 두고, 아니면 한 줄로 접는다", opened && !folded[0] && folded[1], { opened, folded });
  // 그림을 일부러 함께 넣지 않았다. 그림이 없어도 모양은 보인다.
  const lost = problems.findIndex((p) => p.includes("404") && p.endsWith("/robot.png"));
  check("그림이 빠진 모델도 새까맣지 않게 보인다", lost >= 0 && (await run(`${drawn} const p = look(); let blue = 0; for (let i = 0; i < p.length; i += 4) blue += p[i + 3] > 200 && p[i + 2] > 120; return blue`)) > 1000);
  // 처음 화면과 목록이 작은 그림을 그릴 때도 같은 그림을 찾는다. 그 모델의 요청만 뺀다.
  const known = problems[lost];
  await run(`await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "작은 캐릭터 (1판)"); await press("이 규격 쓰기"); await see("작은 캐릭터: 64 × 64")`);

  // 방향별 묶음 (REQ-M21-04). 묶음은 도트로 줄이기 전의 그림을 가리킨다.
  await run(`await press("모든 에셋"); await press("만들기"); await press("방향별 묶음"); await see("아직 묶음이 없습니다"); await press("그림 고르러 가기"); await mark("예제 1"); await mark("예제 2"); await press("방향별로 묶기"); await see("그림마다 방향을 고르세요")`);
  await shot("set-new");
  await run(`await fill("묶음 이름", "소녀"); await fill("예제 1", "앞"); await fill("예제 2", "앞"); await see("'앞'을 고른 그림이 둘입니다")`);
  check("한 방향에 그림이 둘이면 묶지 않고 이유를 알린다", await run(`return !button("묶음 만들기")`));
  await run(`await fill("예제 2", "왼쪽"); await press("묶음 만들기"); await heading("방향별 묶음"); await see('"소녀"에 그림 2개를 묶었습니다'); await see("뒤 없음")`);
  check("같은 캐릭터의 그림을 방향별로 묶는다", await run(`return document.querySelector('nav [aria-current="step"]').ariaLabel === "만들기"`));
  await shot("sets");
  await run(`await press("그림 고르러 가기"); await mark("예제 0"); await press("방향별로 묶기"); await fill("어디에 넣을까요?", "소녀"); await wait("있던 그림", () => all("select", scope()).length === 4); await fill("예제 0", "뒤"); await press("묶음 저장"); await see("그림 3개를 묶었습니다"); await wait("뒤", () => !document.body.innerText.includes("뒤 없음"))`);
  const views = await run(`const id = (await cmd("project_list")).find((p) => p.name === "시험").id; const [set] = await cmd("reference_list", { projectId: id }); return Promise.all(set.views.map(async (v) => [v.azimuth_deg, v.name, (await cmd("asset_get", { id: v.asset_id })).row.base_id === v.revision_id]))`);
  check("있는 묶음에 다른 방향을 더한다", views.join() === "0,예제 1,true,90,예제 2,true,180,예제 0,true", views);
  await shot("sets-three");
  // 키와 발 위치 맞추기 (REQ-M05-07, REQ-M05-08)
  await run(`await press("크기와 발 위치 맞추기"); await see("모두 키가 같고 발이 같은 줄에 있습니다")`);
  await shot("sets-aligned");
  const aligned = await run(`const id = (await cmd("project_list")).find((p) => p.name === "시험").id; const [set] = await cmd("reference_list", { projectId: id }); return Promise.all(set.views.map(async (v) => [v.width, v.aligned, (await cmd("asset_get", { id: v.asset_id })).row.revision_id !== v.revision_id]))`);
  // 어긋난 곳 찾기 (REQ-M20-03, REQ-M20-04)
  const checked = await run(`await see("살펴볼 곳"); return [...document.querySelectorAll("main li b")].map((b) => b.parentElement.textContent)`);
  check("작은 그림과 다른 색을 한 번씩 알리고 점수를 낮춘다", checked.length === 2 && checked[0].startsWith("앞, 왼쪽, 뒤: 그림 속 대상이 작습니다") && checked[1].startsWith("앞, 왼쪽, 뒤: 다른 그림에 없는 색") && (await run(`return all(".card").every((c) => c.textContent.includes("그림 점수 50"))`)), checked);
  await shot("sets-checked");
  check("TC-M05-07 묶은 그림을 맞추고 목록의 그림은 그대로 둔다", aligned.join() === "2048,true,true,2048,true,true,2048,true,true", aligned);
  await run(`await press("지우기"); await see("아직 묶음이 없습니다"); await press("되돌리기"); await see("오른쪽 없음"); await press("고치기"); await fill("예제 0", "넣지 않기"); await press("묶음 저장"); await see("뒤 없음")`);
  check("묶음을 지우고 되살리고, 그림을 뺀다", true);

  // Windows가 밝은 화면이어도 어둡게 보인다 (판단 147).
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
  await run(`await press("처음으로"); await heading("지금 할 일"); await see("마음에 드는지 봐 주세요")`);
  check("Windows가 밝은 화면이어도 어두운 화면이다", (await run(`return getComputedStyle(document.body).backgroundColor`)) === "rgb(11, 13, 16)");
  await shot("home-last");
  // 위쪽의 순서는 보고 있는 에셋을 따라간다.
  const step = () => run(`return wait("순서", () => document.querySelector('nav [aria-current="step"]')?.ariaLabel)`);
  await run(`await press("모든 에셋"); await openTile("예제 2"); await heading("예제 2"); await see("이 그림을 쓰기로 했습니다")`);
  const steps = [await step()];
  await run(`await press("고치기"); await see("도트 그림으로 바꿀까요?")`);
  steps.push(await step());
  await shot("asset-last");
  await run(`await press("만들기"); await see("하나를 열면 무엇을 만들지 물어봅니다")`);
  steps.push(await step());
  await shot("library-make");
  await run(`await press("내보내기"); await see("게임으로 내보내기")`);
  steps.push(await step());
  check("위쪽 순서가 지금 하는 일을 짚는다", steps.join() === "확인하기,만들기,만들기,내보내기", steps);
  // 에셋을 넘겨도 오른쪽 단추가 제자리에 있다 (판단 155). 자세한 설정이 저절로 열리는 원본만 다르다.
  const places = await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await openSide("정보와 출처"); await press("정보와 출처"); await press("모든 에셋"); await wait("첫 에셋", () => all('[role="option"]')[0]).then((t) => t.click());
    const found = { "다음": new Set(), "밝은 바탕": new Set(), "큰 단추": new Set() };
    const at = (b) => { const r = b.getBoundingClientRect(); return Math.round(r.left) + "," + Math.round(r.top); };
    let seen = 0;
    const tall = [];
    for (;;) {
      await wait("에셋 " + seen, () => document.querySelector(".dock") && document.body.innerText.includes((seen + 1) + " / "));
      await new Promise((r) => setTimeout(r, 250));
      if (!document.querySelector(".side")) {
        for (const name of ["다음", "밝은 바탕"]) { const b = all("button").find((b) => (b.ariaLabel || b.innerText.trim()) === name); if (b) found[name].add(at(b)); }
        const go = document.querySelector(".dock .btn-go"); if (go) found["큰 단추"].add(at(go));
        const dock = document.querySelector(".dock"); if (dock.offsetHeight !== 148) tall.push(document.querySelector("h1").innerText + " " + dock.offsetHeight + ": " + dock.innerText.slice(0, 200));
      }
      seen++;
      if (!button("다음")) break;
      await press("다음");
    }
    return { seen, tall, ...Object.fromEntries(Object.entries(found).map(([k, v]) => [k, [...v]])) }`);
  check("에셋을 넘겨도 오른쪽 단추가 움직이지 않는다", places.seen > 10 && [places["다음"], places["밝은 바탕"], places["큰 단추"]].every((p) => p.length === 1), places);
  await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await openSide("정보와 출처"); await press("다음"); await wait("다음 에셋", () => document.querySelector("h1").innerText !== "robot glb")`);
  check("열어 둔 정보와 출처가 다음 에셋에서도 열려 있다", await run(`return !!(await wait("정보", () => document.querySelector(".side"))).innerText.includes("정보와 출처")`));
  await run(`await press("정보와 출처")`);
  // 바탕을 밝게 하면 어두운 그림이 드러난다. 다른 에셋을 열어도 그대로다.
  await run(`await press("모든 에셋"); await openTile("예제 2"); await heading("예제 2"); await press("밝은 바탕"); await press("모든 에셋"); await openTile("robot"); await see("무엇을 만들까요?"); await wait("모양", () => document.querySelector("[data-size]")?.dataset.size)`);
  check("고른 바탕이 다른 에셋에서도 그대로다", (await run(`return getComputedStyle(document.querySelector(".stage")).backgroundColor`)) === "rgb(228, 228, 231)");
  await shot("stage-light");
  await run(`await press("어두운 바탕"); await press("모든 에셋"); await openTile("예제 2"); await heading("예제 2")`);
  check("규격을 바꿔도 지난 결과의 기준점은 그대로다", await run(`return !!document.querySelector('[title="기준점 (64, 116)"]')`));
  // 빙 돌려 찍은 영상 (REQ-M02-09, REQ-M20-05). 영상은 진짜라 재생되고, 그림은 시험용 실행 파일이 꺼낸다.
  pick(join(process.cwd(), "tests/fixtures/video/turn.mp4"));
  await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("turn"); await see("2초, 128 × 128")`);
  check("영상을 볼 수 있다", (await run(`await wait("영상을 읽음", () => document.querySelector("video")?.readyState >= 1); return document.querySelector("video").videoWidth`)) === 128);
  await run(`await press("방향별 그림 고르기"); await see("그림 49장을 살펴보았습니다. 흐린 그림 1장, 똑같은 그림 1장은 뺐습니다."); await see("1. 앞모습을 누르세요")`);
  check("얼굴의 방향을 답하기 전에는 묶을 수 없다", !(await run(`return document.querySelector("dialog").innerText.includes("묶음 만들기")`)));
  await run(`await press("왼쪽을 봅니다"); await see("그림 4개로 묶음 만들기"); await press("뒤: 다음 그림으로")`);
  await shot("turntable");
  await run(`await press("그림 4개로 묶음 만들기"); await see("고른 그림을 방향별로 묶었습니다"); await heading("방향별 묶음"); for (const s of ["앞", "왼쪽", "뒤", "오른쪽"]) await see("turn " + s)`);
  await shot("turntable-set");
  check("영상에서 고른 네 방향이 묶음이 된다", true);
  const unknown = problems.filter((p) => p !== known);
  check("화면 오류와 막힌 요청이 없다", unknown.length === 0, unknown);
}, { testServer: `http://127.0.0.1:${fake.address().port}` });
