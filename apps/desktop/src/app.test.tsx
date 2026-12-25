import { expect, test } from "vitest";
import { addBatch } from "./app";

test("시작 전에는 고른 파일이 쌓이고, 가져온 뒤에는 새 목록으로 시작한다", () => {
  const first = { token: "1", names: ["a.png"] };
  const second = { token: "2", names: ["b.png"] };
  const waiting = addBatch(addBatch([], first), second);
  expect(waiting.map((b) => b.token)).toEqual(["1", "2"]);
  const done = waiting.map((b) => ({ ...b, jobId: "job" }));
  expect(addBatch(done, first)).toEqual([{ ...first, jobId: null }]);
});
