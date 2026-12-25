import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { AssetRow } from "./bindings/AssetRow";
import { useAction } from "./data";
import { ipc } from "./ipc";
import { parseTags } from "./logic";
import { CheckBox, Dialog, ErrorBox, Labeled } from "./ui";

/** 고른 에셋에 태그를 붙이고 뗀다. */
export function TagDialog(props: {
  rows: Pick<AssetRow, "id" | "tags">[];
  onClose: () => void;
  onSaved: () => void;
}) {
  const { rows } = props;
  const [text, setText] = useState("");
  const [removed, setRemoved] = useState<string[]>([]);
  const known = useQuery({ queryKey: ["tags"], queryFn: ipc.tagList });
  const { busy, error, run } = useAction();
  const add = parseTags(text);
  const used = [...new Set(rows.flatMap((r) => r.tags))].sort((a, b) =>
    a.localeCompare(b, "ko"),
  );
  const others = (known.data ?? []).filter(
    (t) => !used.includes(t) && !add.includes(t),
  );
  const save = () =>
    run(async () => {
      await ipc.tagChange(
        rows.map((r) => r.id),
        add,
        removed,
      );
      props.onSaved();
    });
  return (
    <Dialog title={`에셋 ${rows.length}개의 태그`} onClose={props.onClose}>
      <form
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <Labeled label="붙일 태그 (쉼표로 나눔)">
          <input
            className="field"
            value={text}
            placeholder="마을, 밤"
            onChange={(e) => setText(e.target.value)}
          />
        </Labeled>
        {others.length > 0 && (
          <div className="space-y-1">
            <p className="text-soft">쓰던 태그</p>
            <div className="flex max-h-32 flex-wrap gap-2 overflow-y-auto">
              {others.map((t) => (
                <button
                  key={t}
                  type="button"
                  className="btn"
                  onClick={() => setText([...add, t].join(", "))}
                >
                  {t}
                </button>
              ))}
            </div>
          </div>
        )}
        {used.length > 0 && (
          <div className="space-y-1">
            <p className="text-soft">뗄 태그</p>
            {used.map((t) => {
              const count = rows.filter((r) => r.tags.includes(t)).length;
              return (
                <CheckBox
                  key={t}
                  checked={removed.includes(t)}
                  onChange={(on) =>
                    setRemoved(
                      on ? [...removed, t] : removed.filter((r) => r !== t),
                    )
                  }
                >
                  {t}
                  {rows.length > 1 && ` (${count}개)`}
                </CheckBox>
              );
            })}
          </div>
        )}
        <ErrorBox error={error ?? known.error} />
        <button
          type="submit"
          className="btn btn-go"
          disabled={busy || (add.length === 0 && removed.length === 0)}
        >
          저장
        </button>
      </form>
    </Dialog>
  );
}
