// 유료 서비스로 그림 만들기. 비용을 보고 승인해야 시작한다.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { Screen } from "./app";
import type { Category } from "./bindings/Category";
import type { GeneratePrice } from "./bindings/GeneratePrice";
import type { GenerateRequest } from "./bindings/GenerateRequest";
import type { Service } from "./bindings/Service";
import { useAction } from "./data";
import { ipc } from "./ipc";
import { CATEGORY, money, SERVICE, STYLES } from "./logic";
import { CheckBox, Choice, ErrorBox, Labeled, TextField } from "./ui";

const firstStyle = (s: Service) => Object.keys(STYLES[s])[0] ?? "";

export function GenerateScreen({ project, go, notify }: Screen) {
  const services = useQuery({
    queryKey: ["services"],
    queryFn: ipc.serviceList,
  });
  const [form, setForm] = useState<GenerateRequest>({
    service: "retro_diffusion",
    style: firstStyle("retro_diffusion"),
    prompt: "",
    width: 128,
    height: 128,
    transparent: true,
    seed: null,
  });
  const [category, setCategory] = useState<Category>("character");
  const [price, setPrice] = useState<GeneratePrice | null>(null);
  const { busy, error, run } = useAction();
  const name = SERVICE[form.service];
  const ready = services.data?.find((s) => s.service === form.service)?.has_key;

  // 내용을 바꾸면 앞서 본 비용으로 승인할 수 없다.
  const change = (part: Partial<GenerateRequest>) => {
    setForm({ ...form, ...part });
    setPrice(null);
  };
  const start = (micros: number) =>
    run(async () => {
      const jobId = await ipc.generateStart(project.id, category, form, micros);
      go({ at: "jobs", jobId });
      notify("그림을 만들고 있습니다. 끝나면 모든 에셋에 들어갑니다");
    });

  return (
    <form
      className="max-w-2xl space-y-4"
      onSubmit={(e) => {
        e.preventDefault();
        run(async () => setPrice(await ipc.generatePrice(form)));
      }}
    >
      <h1>AI로 그림 만들기</h1>
      <p>
        유료 서비스에 부탁해 한 장을 만듭니다. 비용을 보고 허락하기 전에는
        요금이 나가지 않습니다.
      </p>
      {ready === false && (
        <p className="panel">
          {name} API 키가 필요합니다.{" "}
          <button
            type="button"
            className="link"
            onClick={() => go({ at: "settings" })}
          >
            설정에서 넣기
          </button>
        </p>
      )}
      <fieldset disabled={busy} className="panel space-y-4">
        <Choice
          label="서비스"
          value={form.service}
          options={SERVICE}
          onChange={(service) =>
            change({ service, style: firstStyle(service) })
          }
        />
        <Choice
          label={form.service === "pixellab" ? "시점" : "그림체"}
          value={form.style}
          options={STYLES[form.service]}
          onChange={(style) => change({ style })}
        />
        <Labeled
          label="설명"
          hint={`${form.service === "retro_diffusion" ? "비용을 확인할 때도" : "만들 때"} 이 내용이 ${name}에 전달됩니다. 영어로 적으면 더 잘 알아듣습니다.`}
        >
          <textarea
            className="field"
            rows={3}
            maxLength={2000}
            value={form.prompt}
            onChange={(e) => change({ prompt: e.target.value })}
          />
        </Labeled>
        <div className="grid grid-cols-3 gap-3">
          <TextField
            label="너비"
            type="number"
            value={String(form.width)}
            onChange={(v) => change({ width: whole(v) })}
          />
          <TextField
            label="높이"
            type="number"
            value={String(form.height)}
            onChange={(v) => change({ height: whole(v) })}
          />
          <TextField
            label="시드"
            type="number"
            placeholder="비우면 매번 다름"
            value={form.seed === null ? "" : String(form.seed)}
            onChange={(v) => change({ seed: v === "" ? null : whole(v) })}
          />
        </div>
        <CheckBox
          checked={form.transparent}
          onChange={(transparent) => change({ transparent })}
        >
          배경을 투명하게
        </CheckBox>
        <Choice
          label="분류"
          value={category}
          options={CATEGORY}
          onChange={setCategory}
        />
        <button
          type="submit"
          className="btn"
          disabled={!ready || !form.prompt.trim()}
        >
          비용 확인하기
        </button>
      </fieldset>
      <ErrorBox error={error ?? services.error} />
      {price && (
        <section className="panel space-y-3" aria-live="polite">
          <h2>
            {price.guessed && "많아야 약 "}
            {money(price.micros)}가 듭니다
          </h2>
          {!!price.free_left && (
            <p>
              남은 횟수: {price.free_left}번. 무료나 구독 횟수가 남아 있으면 돈
              대신 횟수를 씁니다.
            </p>
          )}
          {price.balance !== null && <p>남은 돈: {money(price.balance)}</p>}
          <p>
            {name}에 {form.width} × {form.height} 그림 한 장을 부탁합니다.{" "}
            {price.guessed
              ? `${name}은 미리 비용을 알려 주지 않아 가격표로 어림했습니다. 실제 금액은 다를 수 있고, 만든 뒤에 기록합니다.`
              : "이 금액보다 비싸지면 보내지 않습니다."}
          </p>
          <button
            type="button"
            className="btn btn-go"
            disabled={busy}
            onClick={() => start(price.micros)}
          >
            {money(price.micros)} 쓰고 만들기
          </button>
        </section>
      )}
    </form>
  );
}

/** 0부터 32비트까지의 정수. 범위는 서비스마다 달라 Rust에서 확인한다. */
const whole = (text: string) =>
  Math.min(Math.max(Math.trunc(Number(text)) || 0, 0), 2 ** 32 - 1);
