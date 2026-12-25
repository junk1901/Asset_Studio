import { renderToString } from "react-dom/server";
import { expect, test } from "vitest";
import { App } from "./app";

test("앱 이름을 표시한다", () => {
  expect(renderToString(<App />)).toContain("Asset Studio");
});
