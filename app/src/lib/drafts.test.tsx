import { act, renderHook } from "@testing-library/react";
import { expect, test } from "vitest";
import { clearDraft, hasDraft, useDraftState, useDropEmptyDraft } from "./drafts";

const field = (scope?: string) => renderHook(() => {
  const [text, setText] = useDraftState(scope, "prompt", "");
  const [folder, setFolder] = useDraftState<string | null>(scope, "folder", null);
  useDropEmptyDraft(scope, text !== "");
  return { text, setText, folder, setFolder };
});

test("o rascunho sobrevive ao campo, recebe o que chega com ele fechado e não vaza para outro escopo", () => {
  const first = field("a");
  act(() => first.result.current.setText("oi"));
  act(() => first.result.current.setFolder("/app"));
  first.unmount();
  act(() => first.result.current.setText((text) => `${text}!`));
  expect(field("a").result.current).toMatchObject({ text: "oi!", folder: "/app" });
  expect(field("b").result.current.text).toBe("");
  act(() => clearDraft("a"));
  expect(field("a").result.current).toMatchObject({ text: "", folder: null });
});

test("sem conteúdo, a pasta escolhida não fica para a próxima vez", () => {
  const first = field("a");
  act(() => first.result.current.setFolder("/app"));
  first.unmount();
  expect(hasDraft("a")).toBe(false);
});

test("sem escopo, o estado some com o campo", () => {
  const first = field();
  act(() => first.result.current.setText("oi"));
  expect(first.result.current.text).toBe("oi");
  first.unmount();
  expect(field().result.current.text).toBe("");
});
