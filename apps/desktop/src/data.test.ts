import { onlineManager } from "@tanstack/react-query";
import { afterEach, expect, it } from "vitest";
import { client } from "./data";

afterEach(() => onlineManager.setOnline(true));

it("인터넷이 끊겨도 앱 안의 데이터를 읽는다", async () => {
  onlineManager.setOnline(false);
  const read = client.fetchQuery({ queryKey: ["시험"], queryFn: () => "답" });
  const late = new Promise((r) => setTimeout(r, 200, "멈춤"));
  expect(await Promise.race([read, late])).toBe("답");
});
