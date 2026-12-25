// 출처와 라이선스 입력.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { LicenseTerms } from "./bindings/LicenseTerms";
import type { Permission } from "./bindings/Permission";
import type { Picked } from "./bindings/Picked";
import type { Service } from "./bindings/Service";
import type { SourceInfo } from "./bindings/SourceInfo";
import { useAction } from "./data";
import { ipc } from "./ipc";
import {
  missingText,
  ORIGIN,
  PERMISSION,
  SERVICE,
  SERVICE_URL,
  serviceTerms,
  TERMS_NOTE,
} from "./logic";
import { CheckBox, Choice, Dialog, ErrorBox, TextField } from "./ui";

export const EMPTY_SOURCE: SourceInfo = {
  origin: "unknown",
  url: null,
  creator: null,
  tool: null,
  tool_version: null,
};
const orNull = (s: string) => (s.trim() ? s : null);
const { derived: _, ...PICKABLE } = ORIGIN;
const SERVICES = Object.keys(SERVICE) as Service[];

export function SourceFields(props: {
  value: SourceInfo;
  onChange: (value: SourceInfo) => void;
}) {
  const { value, onChange } = props;
  const text = (key: "url" | "creator" | "tool" | "tool_version") => ({
    value: value[key] ?? "",
    onChange: (s: string) => onChange({ ...value, [key]: orNull(s) }),
  });
  return (
    <>
      {value.origin !== "derived" && (
        <div className="flex flex-wrap items-center gap-2">
          {SERVICES.map((s) => (
            <button
              key={s}
              type="button"
              className="btn"
              onClick={() =>
                onChange({
                  ...value,
                  origin: "ai_generated",
                  tool: SERVICE[s],
                  url: SERVICE_URL[s],
                })
              }
            >
              {SERVICE[s]}에서 만든 그림
            </button>
          ))}
        </div>
      )}
      <Choice
        label="얻은 방법"
        value={value.origin}
        options={value.origin === "derived" ? ORIGIN : PICKABLE}
        onChange={(origin) => onChange({ ...value, origin })}
      />
      <TextField label="제작자" {...text("creator")} />
      {value.origin !== "self_made" && (
        <TextField
          label="출처 주소"
          type="url"
          placeholder="https://"
          {...text("url")}
        />
      )}
      {(value.origin === "ai_generated" || value.origin === "editor") && (
        <>
          <TextField label="서비스나 도구 이름" {...text("tool")} />
          <TextField label="모델이나 버전" {...text("tool_version")} />
        </>
      )}
      <p className="text-soft">{SOURCE_HELP[value.origin]}</p>
    </>
  );
}
const SOURCE_HELP: Record<SourceInfo["origin"], string> = {
  unknown: "출처를 몰라도 가져올 수 있지만 상업용으로 내보낼 수 없습니다.",
  self_made: "제작자를 적으면 상업용으로 내보낼 수 있습니다.",
  store: "라이선스와 구매 증빙을 연결해야 상업용으로 내보낼 수 있습니다.",
  ai_generated: "생성할 때의 약관 사본을 증빙으로 연결해야 합니다.",
  editor: "라이선스를 연결해야 상업용으로 내보낼 수 있습니다.",
  derived: "바탕이 된 에셋의 권리를 함께 따집니다.",
};

const EMPTY_TERMS: LicenseTerms = {
  name: "",
  spdx: null,
  source_url: null,
  creator: null,
  commercial_use: "unknown",
  modification: "unknown",
  attribution_text: null,
  share_alike: false,
  terms_captured_at: null,
};

/** 에셋 여러 개의 출처와 라이선스를 한 번에 정한다. 하나면 지금 값에서 시작한다. */
export function SourceDialog(props: {
  assetIds: string[];
  onClose: () => void;
  onSaved: (text: string) => void;
}) {
  const { assetIds } = props;
  const only = assetIds.length === 1 ? assetIds[0] : undefined;
  const detail = useQuery({
    queryKey: ["asset", only],
    queryFn: () => ipc.assetGet(only ?? ""),
    enabled: only !== undefined,
  });
  const licenses = useQuery({
    queryKey: ["licenses"],
    queryFn: ipc.licenseList,
  });
  const [edited, setEdited] = useState<SourceInfo | null>(null);
  const [change, setChange] = useState(only !== undefined);
  const [license, setLicense] = useState("");
  const [terms, setTerms] = useState(EMPTY_TERMS);
  const [proof, setProof] = useState<Picked | null>(null);
  const { busy, error, run } = useAction();
  const source = edited ?? detail.data?.source ?? EMPTY_SOURCE;
  const attached = detail.data?.licenses ?? [];

  const save = () =>
    run(async () => {
      if (change) for (const id of assetIds) await ipc.sourceSet(id, source);
      if (license === "new")
        await ipc.licenseAdd(
          { ...terms, terms_captured_at: proof ? Date.now() : null },
          proof?.token ?? null,
          assetIds,
        );
      else if (license)
        for (const id of assetIds) await ipc.licenseAttach(id, license);
      props.onSaved(`에셋 ${assetIds.length}개의 출처와 권리를 저장했습니다`);
    });

  const options = Object.fromEntries([
    ["", only ? "추가하지 않음" : "바꾸지 않음"],
    ...(licenses.data ?? [])
      .filter((l) => !attached.some((a) => a.id === l.id))
      .map((l) => [l.id, l.terms.name]),
    ["new", "새 라이선스 입력"],
  ]);
  if (only && !detail.data) return null;
  return (
    <Dialog title="출처와 라이선스" onClose={props.onClose}>
      <div className="space-y-4">
        {!only && (
          <CheckBox checked={change} onChange={setChange}>
            고른 {assetIds.length}개의 출처를 아래 내용으로 바꾸기
          </CheckBox>
        )}
        {change && <SourceFields value={source} onChange={setEdited} />}
        {!edited && detail.data && detail.data.missing.length > 0 && (
          <p className="text-bad">
            지금 부족한 것: {missingText(detail.data.missing)}
          </p>
        )}
        {attached.map((l) => (
          <p key={l.id} className="flex items-center justify-between gap-2">
            <span>
              연결된 라이선스: {l.terms.name}
              {l.proof_hash ? " (증빙 있음)" : " (증빙 없음)"}
            </span>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() =>
                run(() => ipc.licenseDetach(assetIds[0] ?? "", l.id))
              }
            >
              연결 끊기
            </button>
          </p>
        ))}
        <Choice
          label={only ? "라이선스 추가" : "라이선스 연결"}
          value={license}
          options={options}
          onChange={setLicense}
        />
        {license === "new" && (
          <TermsFields
            terms={terms}
            setTerms={setTerms}
            proof={proof}
            setProof={setProof}
          />
        )}
        <ErrorBox error={error ?? detail.error ?? licenses.error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={
            busy ||
            (!change && !license) ||
            (license === "new" && !terms.name.trim())
          }
          onClick={save}
        >
          저장
        </button>
      </div>
    </Dialog>
  );
}

function TermsFields(props: {
  terms: LicenseTerms;
  setTerms: (terms: LicenseTerms) => void;
  proof: Picked | null;
  setProof: (proof: Picked | null) => void;
}) {
  const { terms, setTerms } = props;
  const { error, run } = useAction();
  const text = (
    key: "spdx" | "source_url" | "creator" | "attribution_text",
  ) => ({
    value: terms[key] ?? "",
    onChange: (s: string) => setTerms({ ...terms, [key]: orNull(s) }),
  });
  const permission = (key: "commercial_use" | "modification") => ({
    value: terms[key],
    options: PERMISSION,
    onChange: (p: Permission) => setTerms({ ...terms, [key]: p }),
  });
  const [filled, setFilled] = useState<Service | null>(null);
  return (
    <fieldset className="space-y-4 border-l-2 border-line pl-4">
      <div className="flex flex-wrap items-center gap-2">
        {SERVICES.map((s) => (
          <button
            key={s}
            type="button"
            className="btn"
            onClick={() => {
              setTerms(serviceTerms(s));
              setFilled(s);
            }}
          >
            {SERVICE[s]} 약관으로 채우기
          </button>
        ))}
      </div>
      {filled && (
        <p className="text-soft">
          {TERMS_NOTE[filled]} 2026-12-26에 읽은 내용입니다. 아래 라이선스
          주소를 브라우저에서 열어 PDF로 저장한 뒤 증빙 파일로 고르세요.
        </p>
      )}
      <TextField
        label="라이선스 이름"
        placeholder="CC BY 4.0, 스토어 표준 라이선스 등"
        value={terms.name}
        onChange={(name) => setTerms({ ...terms, name })}
      />
      <div className="grid grid-cols-2 gap-3">
        <Choice label="상업 이용" {...permission("commercial_use")} />
        <Choice label="수정" {...permission("modification")} />
        <TextField label="제작자" {...text("creator")} />
        <TextField
          label="SPDX 이름"
          placeholder="CC-BY-4.0"
          {...text("spdx")}
        />
      </div>
      <TextField
        label="라이선스 주소"
        type="url"
        placeholder="https://"
        {...text("source_url")}
      />
      <TextField label="표시할 문구" {...text("attribution_text")} />
      <CheckBox
        checked={terms.share_alike}
        onChange={(share_alike) => setTerms({ ...terms, share_alike })}
      >
        결과물도 같은 조건으로 배포해야 함
      </CheckBox>
      <div className="flex items-center gap-2">
        <button
          type="button"
          className="btn"
          onClick={() => run(async () => props.setProof(await ipc.pickFiles()))}
        >
          증빙 파일 고르기
        </button>
        <span className="text-soft">
          {props.proof?.names[0] ?? "영수증, 화면 캡처, 약관 사본"}
        </span>
      </div>
      <ErrorBox error={error} />
    </fieldset>
  );
}
