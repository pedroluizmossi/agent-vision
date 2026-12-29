// O editor de verdade (`CodeEditor` e o wrapper do Monaco) sobre um Monaco de mentira: o jsdom não monta o real, e nos
// outros testes o editor é um campo de texto, que não guarda o modelo entre uma montagem e outra.
import { act, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import { CodeEditor } from "@/components/CodeEditor";

const fake = vi.hoisted(() => {
  type Model = { text: string; uri: string; changed: Set<() => void> };
  const models = new Map<string, Model>();
  const state = { type: (_text: string) => {}, shown: () => "" };
  const monaco = {
    Uri: { parse: (path: string) => path },
    MarkerSeverity: {},
    languages: { getLanguages: () => [] },
    typescript: { typescriptDefaults: { setDiagnosticsOptions() {} }, javascriptDefaults: { setDiagnosticsOptions() {} } },
    editor: {
      EditorOption: { readOnly: 1 },
      defineTheme() {}, setTheme() {}, setModelLanguage() {}, remeasureFonts() {}, getEditors: () => [], getDiffEditors: () => [],
      onDidChangeMarkers: () => ({ dispose() {} }),
      getModel: (uri: string) => models.get(uri) ?? null,
      createModel: (text: string, _language: string, uri: string) => {
        const model = { text, uri, changed: new Set<() => void>() };
        models.set(uri, model);
        return model;
      },
      create: (_box: unknown, { model, readOnly }: { model: Model; readOnly: boolean }) => {
        const write = (text: string) => { model.text = text; model.changed.forEach((tell) => tell()); };
        state.type = (text) => write(model.text + text);
        state.shown = () => model.text;
        return {
          getModel: () => model, getValue: () => model.text, setValue: write, getOption: () => readOnly,
          executeEdits: (_source: string, [edit]: { text: string }[]) => write(edit!.text), pushUndoStop() {},
          saveViewState: () => null, restoreViewState() {}, updateOptions() {}, dispose() {},
          onDidChangeModelContent: (tell: () => void) => { model.changed.add(tell); return { dispose: () => model.changed.delete(tell) }; },
        };
      },
    },
  };
  // O tema do app olha a preferência do sistema já ao importar o editor.
  window.matchMedia ??= () => ({ matches: false, addEventListener() {}, removeEventListener() {} }) as unknown as MediaQueryList;
  return { monaco, state };
});

vi.unmock("@/components/CodeEditor");
vi.mock("monaco-editor", () => fake.monaco);
for (const worker of [
  "monaco-editor/editor/editor.worker?worker", "monaco-editor/language/json/json.worker?worker", "monaco-editor/language/css/css.worker?worker",
  "monaco-editor/language/html/html.worker?worker", "monaco-editor/language/typescript/ts.worker?worker",
]) vi.doMock(worker, () => ({ default: class {} }));

test("o editor remontado mostra o texto atual, sem avisar mudança, e digitar parte dele", async () => {
  const changed = vi.fn();
  let show!: (yaml: boolean) => void;
  let write!: (text: string) => void;
  function Editor() {
    const [source, setSource] = useState("passo 1\n");
    const [yaml, setYaml] = useState(true);
    [show, write] = [setYaml, setSource];
    return <>
      <output>{source}</output>
      {yaml && <CodeEditor uri="workflow://a.yaml" label="a" value={source} onChange={(next) => { changed(next); setSource(next); }} />}
    </>;
  }
  render(<Editor />);
  await vi.waitFor(() => expect(fake.state.shown()).toBe("passo 1\n"));
  act(() => show(false));
  act(() => write("passo 1\npasso 2\n"));
  act(() => show(true));
  await vi.waitFor(() => expect(fake.state.shown()).toBe("passo 1\npasso 2\n"));
  expect(changed).not.toHaveBeenCalled();
  act(() => fake.state.type("passo 3\n"));
  expect(changed).toHaveBeenCalledExactlyOnceWith("passo 1\npasso 2\npasso 3\n");
  expect(screen.getByRole("status").textContent).toBe("passo 1\npasso 2\npasso 3\n");
});
