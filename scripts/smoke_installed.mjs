// 설치한 앱으로 한글·공백·300자 경로에서 가져오기부터 내보내기까지 확인한다 (TC-M24-05).
// Windows 파일 창도 실제로 조작한다. 도는 동안 마우스와 키보드를 쓰지 않는 것이 좋다.
// 사용법: node scripts/smoke_installed.mjs [실행 파일]
import { execFile } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { promisify } from "node:util";
import { check, png, withApp } from "./app_driver.mjs";

/** `base` 아래에 전체 길이가 `length`자를 넘는 폴더 경로를 만든다. */
const deep = (base, length) => {
  let path = base;
  while (path.length < length) path = join(path, "한글과 공백이 있는 긴 폴더 이름");
  return path;
};

const exe = join(process.env.LOCALAPPDATA, "ATLAS STUDIO", "asset-studio.exe");
const libraryIn = (temp) => deep(join(temp, "라이브러리"), 300);

await withApp(
  9336,
  async ({ app, temp, library, run, shot, problems }) => {
    const listFile = join(temp, "dialog.txt");
    /** 파일 창을 여는 버튼을 누르고, 뜬 창에 경로를 넣는다. 실패하면 이유를 돌려준다. */
    const choose = async (button, path) => {
      writeFileSync(listFile, path);
      await run(`await press(${JSON.stringify(button)})`);
      const args = ["-NoProfile", "-File", "scripts/file_dialog.ps1", "-ProcessId", app.pid, "-ListFile", listFile];
      return promisify(execFile)("pwsh", args.map(String)).then(() => null, (e) => (e.stderr || String(e)).trim());
    };

    check("300자 경로에 라이브러리를 만든다", library.length >= 300 && existsSync(join(library, "catalog.db")), library);
    await run(`await heading("첫 프로젝트를 만드세요"); await fill("프로젝트 이름", "긴 경로 시험"); await press("프로젝트 만들기"); await heading("지금 할 일")`);
    await run(`await press("규격 정하기"); await fill("이름", "기본"); await press("이 규격 쓰기"); await see("기본: 128 × 128")`);

    const from = deep(join(temp, "원본"), 300);
    mkdirSync(from, { recursive: true });
    const files = [200, 128, 64].map((size) => {
      const path = join(from, `그림 ${size}.png`);
      writeFileSync(path, png(size));
      return path;
    });
    await run(`await press("가져오기"); await heading("가져오기")`);
    let refused = await choose("파일 고르기", files[0]);
    check("파일 창에서 300자 경로의 파일을 고른다", !refused, refused);
    await shot("installed-import");
    await run(`await heading("파일 1개"); await fill("얻은 방법", "직접 제작"); await fill("제작자", "시험하는 사람"); await press("1개 가져오기"); await heading("그림 200")`);
    check("300자 경로의 파일을 가져온다", true);

    await run(`await press("라이브러리"); (await tile("그림 200")).click(); await press("프리셋으로 변환");
      await wait("변환 끝", () => all('[role="option"]').some((t) => t.innerText.includes("검토 대기")));
      await press("홈"); await press("검토 시작"); await press("승인"); await heading("지금 할 일")`);
    check("변환하고 승인한다", true);

    const out = deep(join(temp, "내보낸 곳"), 300);
    mkdirSync(out, { recursive: true });
    await run(`await press("내보내기")`);
    refused = await choose("내보낼 폴더 고르기", out);
    check("폴더 창에서 300자 경로를 고른다", !refused, refused);
    await run(`await press("1개 내보내기"); await see("폴더로 내보냈습니다")`);
    const made = readdirSync(out, { recursive: true }).map(String);
    const image = made.find((f) => f.endsWith(".png"));
    check("300자 경로로 내보낸다", image && readFileSync(join(out, image)).readUInt32BE(16) === 128, made);
    await shot("installed-export");
    check("화면 오류와 막힌 요청이 없다", problems.length === 0, problems);
  },
  { exe, libraryIn },
);
