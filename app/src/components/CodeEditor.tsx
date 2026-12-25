// Editor de código (Monaco, o editor do VS Code). Carregado sob demanda: o pacote é grande e só
// entra quando o usuário abre um arquivo. Os testes trocam este módulo por um campo de texto.
import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import * as monaco from "monaco-editor";
import { DiffEditor, Editor, loader } from "@monaco-editor/react";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import JsonWorker from "monaco-editor/language/json/json.worker?worker";
import CssWorker from "monaco-editor/language/css/css.worker?worker";
import HtmlWorker from "monaco-editor/language/html/html.worker?worker";
import TsWorker from "monaco-editor/language/typescript/ts.worker?worker";
import { codeFont, colorResolver, subscribeAppearance } from "@/lib/appearance";
import type { Snippet } from "@/lib/ask-agent";

// Tudo local: o app roda offline e o Tauri não carrega scripts de CDN.
self.MonacoEnvironment = {
  getWorker(_id, label) {
    if (label === "json") return new JsonWorker();
    if (label === "css" || label === "scss" || label === "less") return new CssWorker();
    if (label === "html" || label === "handlebars" || label === "razor") return new HtmlWorker();
    if (label === "typescript" || label === "javascript") return new TsWorker();
    return new EditorWorker();
  },
};
loader.config({ monaco });

// Os arquivos abertos não são um projeto TypeScript completo: sem os imports resolvidos, a
// checagem de tipos só mostraria erros falsos. Fica o realce e a sintaxe.
for (const defaults of [monaco.typescript.typescriptDefaults, monaco.typescript.javascriptDefaults]) {
  defaults.setDiagnosticsOptions({ noSemanticValidation: true, noSyntaxValidation: false });
}

const THEME = "av";

function applyTheme() {
  const colors = colorResolver(document.body);
  const bg = colors.resolve("--ui-background");
  const chrome = colors.resolve("--av-chrome");
  const fg = colors.resolve("--ui-foreground");
  const muted = colors.resolve("--ui-muted");
  const mutedFg = colors.resolve("--ui-muted-foreground");
  const line = colors.resolve("--ui-border");
  const primary = colors.resolve("--ui-primary");
  colors.done();
  monaco.editor.defineTheme(THEME, {
    base: bg.luminance < 128 ? "vs-dark" : "vs",
    inherit: true,
    rules: [],
    colors: {
      "editor.background": bg.hex,
      "editor.foreground": fg.hex,
      "editorGutter.background": chrome.hex,
      "minimap.background": bg.hex,
      "editorLineNumber.foreground": mutedFg.hex,
      "editorLineNumber.activeForeground": fg.hex,
      "editorCursor.foreground": primary.hex,
      "editor.selectionBackground": `${primary.hex}55`,
      "editor.inactiveSelectionBackground": `${primary.hex}30`,
      "editor.lineHighlightBackground": `${muted.hex}99`,
      "editor.lineHighlightBorder": "#00000000",
      "editorWidget.background": chrome.hex,
      "editorWidget.border": line.hex,
      "editorSuggestWidget.background": chrome.hex,
      "editorSuggestWidget.border": line.hex,
      "editorHoverWidget.background": chrome.hex,
      "editorHoverWidget.border": line.hex,
      "input.background": chrome.hex,
      "input.border": line.hex,
      "focusBorder": primary.hex,
      "scrollbarSlider.background": `${mutedFg.hex}33`,
      "scrollbarSlider.hoverBackground": `${mutedFg.hex}55`,
      // `--av-border-subtle` é translúcido e o `colorResolver` só devolve a cor opaca: aqui vale a borda do tema.
      "editorIndentGuide.background1": line.hex,
    },
  });
  monaco.editor.setTheme(THEME);
  const font = codeFont();
  for (const editor of [...monaco.editor.getEditors(), ...monaco.editor.getDiffEditors()]) editor.updateOptions(font);
  // A fonte escolhida só baixa quando usada: o editor mede de novo quando ela chega.
  void document.fonts?.load(`${font.fontSize}px ${font.fontFamily}`).then(() => monaco.editor.remeasureFonts(), () => {});
}

applyTheme();
subscribeAppearance(applyTheme);

/** Linguagem pelo nome do arquivo, como o VS Code faz. */
function languageOf(path: string) {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  const match = monaco.languages.getLanguages().find((language) =>
    language.filenames?.some((file) => file.toLowerCase() === name)
    || language.extensions?.some((ext) => name.endsWith(ext.toLowerCase())));
  return match?.id ?? "plaintext";
}

const baseOptions = (): monaco.editor.IStandaloneEditorConstructionOptions => ({
  ...codeFont(),
  automaticLayout: true,
  minimap: { enabled: true, renderCharacters: false },
  scrollBeyondLastLine: false,
  smoothScrolling: true,
  renderWhitespace: "selection",
  fixedOverflowWidgets: true,
});

export interface CodeEditorHandle {
  /** Linhas selecionadas (1 em diante), ou `null` sem seleção. */
  selectedLines(): [number, number] | null;
  /** Linhas inteiras da seleção (ou a linha do cursor, sem seleção) e o texto delas. */
  snippet(): Snippet | null;
}

interface Common {
  /** Identifica o modelo: a posição sobrevive à troca de aba. */
  uri: string;
  label: string;
  /** "Pedir ao agent": vira ação do menu de contexto e atalho (Ctrl/⌘+Shift+A) com este rótulo. */
  ask?: { label: string; run: () => void };
  ref?: Ref<CodeEditorHandle>;
}

function useLatest<T>(value: T) {
  const ref = useRef(value);
  useEffect(() => { ref.current = value; });
  return ref;
}

/**
 * O wrapper troca o texto só de leitura com `setValue`, que volta ao topo e perde a seleção. Quando o arquivo é relido
 * com a aba aberta, guarda a posição antes (efeito de layout) e a devolve depois (o efeito do filho roda primeiro).
 */
function useKeepView(editor: { current: monaco.editor.IStandaloneCodeEditor | monaco.editor.IStandaloneDiffEditor | null }, on: boolean, ...texts: string[]) {
  const view = useRef<ReturnType<monaco.editor.IStandaloneDiffEditor["saveViewState"]> | monaco.editor.ICodeEditorViewState>(null);
  useLayoutEffect(() => { view.current = on ? editor.current?.saveViewState() ?? null : null; }, texts);
  useEffect(() => { if (view.current) editor.current?.restoreViewState(view.current as never); }, texts);
}

/** O modelo sobrevive à aba e pode ser de uma leitura antiga: ao montar, vale o texto recebido. */
function syncModel(editor: monaco.editor.ICodeEditor, text: string) {
  if (editor.getValue() !== text) editor.setValue(text);
}

function selectionOf(editor: monaco.editor.ICodeEditor | null): [number, number] | null {
  const selection = editor?.getSelection();
  if (!selection || selection.isEmpty()) return null;
  // Seleção que termina no começo de uma linha não inclui essa linha.
  const end = selection.endColumn === 1 && selection.endLineNumber > selection.startLineNumber
    ? selection.endLineNumber - 1
    : selection.endLineNumber;
  return [selection.startLineNumber, end];
}

function snippetOf(editor: monaco.editor.ICodeEditor | null): Snippet | null {
  const model = editor?.getModel();
  const selection = editor?.getSelection();
  if (!model || !selection) return null;
  const cursor = selection.positionLineNumber;
  const [start, end] = selectionOf(editor) ?? [cursor, cursor];
  const text = model.getValueInRange({
    startLineNumber: start, startColumn: 1, endLineNumber: end, endColumn: model.getLineMaxColumn(end),
  });
  return { start, end, text };
}

/** Registra "Pedir ao agent" no menu de contexto e no atalho; chama sempre o `ask` mais recente. */
function addAskAction(editor: monaco.editor.IStandaloneCodeEditor, ask: { current: Common["ask"] }) {
  if (!ask.current) return;
  editor.addAction({
    id: "av.askAgent",
    label: ask.current.label,
    keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyMod.Shift | monaco.KeyCode.KeyA],
    contextMenuGroupId: "navigation",
    contextMenuOrder: 0,
    run: () => ask.current?.run(),
  });
}

/** Um problema a sublinhar no texto (linha e coluna a partir de 1). */
export interface CodeMarker {
  line: number;
  col: number;
  message: string;
  severity: "error" | "warning" | "hint";
}

const MARKER_SEVERITY = { error: monaco.MarkerSeverity.Error, warning: monaco.MarkerSeverity.Warning, hint: monaco.MarkerSeverity.Hint };

export function CodeEditor({ uri, label, value, ask, goto, markers, onChange, ref }: Common & {
  value: string;
  /** Com ele, o texto é editável; sem ele, só leitura. */
  onChange?: (value: string) => void;
  markers?: readonly CodeMarker[];
  /** Linha a mostrar e onde pôr o cursor (link de stack trace); `at` repete o pedido para a mesma linha. */
  goto?: { line: number; at: number };
}) {
  const editor = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const [mounted, setMounted] = useState<monaco.editor.IStandaloneCodeEditor | null>(null);
  const asking = useLatest(ask);
  const latest = useLatest(value);
  useKeepView(editor, !onChange, value);
  useEffect(() => {
    if (!mounted || !goto) return;
    const line = Math.min(goto.line, mounted.getModel()?.getLineCount() ?? goto.line);
    mounted.revealLineInCenter(line);
    mounted.setPosition({ lineNumber: line, column: 1 });
    mounted.focus();
  }, [mounted, goto?.line, goto?.at]);
  useEffect(() => {
    const model = mounted?.getModel();
    if (!model || !markers) return;
    monaco.editor.setModelMarkers(model, "av", markers.filter((m) => m.line > 0 && m.line <= model.getLineCount()).map((m) => ({
      message: m.message,
      severity: MARKER_SEVERITY[m.severity],
      startLineNumber: m.line,
      startColumn: Math.max(1, m.col),
      endLineNumber: m.line,
      endColumn: model.getLineMaxColumn(m.line),
    })));
  }, [mounted, markers]);
  useImperativeHandle(ref, () => ({
    selectedLines: () => selectionOf(editor.current),
    snippet: () => snippetOf(editor.current),
  }), []);
  return (
    <Editor
      path={uri}
      language={languageOf(uri)}
      value={value}
      theme={THEME}
      keepCurrentModel
      loading={null}
      options={{ ...baseOptions(), readOnly: !onChange, ariaLabel: label, ...(onChange ? { tabSize: 2, minimap: { enabled: false } } : {}) }}
      onChange={(next) => onChange?.(next ?? "")}
      onMount={(instance) => {
        editor.current = instance;
        if (!onChange) syncModel(instance, latest.current);
        addAskAction(instance, asking);
        setMounted(instance);
      }}
    />
  );
}

export function CodeDiff({ uri, label, original, modified, ask, ref }: Common & {
  original: string;
  modified: string;
}) {
  const editor = useRef<monaco.editor.IStandaloneDiffEditor | null>(null);
  const asking = useLatest(ask);
  const latest = useLatest(modified);
  useKeepView(editor, true, original, modified);
  useImperativeHandle(ref, () => ({
    selectedLines: () => selectionOf(editor.current?.getModifiedEditor() ?? null),
    snippet: () => snippetOf(editor.current?.getModifiedEditor() ?? null),
  }), []);
  // O wrapper libera o modelo original antes de soltar o diff, e o Monaco reclama. Aqui o diff
  // solta os modelos primeiro (este efeito desmonta antes do wrapper) e o original sai depois.
  useEffect(() => () => {
    const models = editor.current?.getModel();
    editor.current?.setModel(null);
    models?.original.dispose();
  }, []);
  const language = languageOf(uri);
  return (
    <DiffEditor
      original={original}
      modified={modified}
      language={language}
      originalModelPath={`${uri}.base`}
      modifiedModelPath={uri}
      keepCurrentOriginalModel
      keepCurrentModifiedModel
      theme={THEME}
      loading={null}
      options={{
        ...baseOptions(),
        readOnly: true,
        originalEditable: false,
        renderSideBySideInlineBreakpoint: 700,
        ariaLabel: label,
      }}
      onMount={(instance) => {
        editor.current = instance;
        const modifiedEditor = instance.getModifiedEditor();
        syncModel(modifiedEditor, latest.current);
        // No diff avulso, os editores internos também são standalone (têm `addAction`).
        addAskAction(modifiedEditor as monaco.editor.IStandaloneCodeEditor, asking);
      }}
    />
  );
}

/** Libera o modelo (texto e posição) de um arquivo cuja aba fechou. */
export function disposeModel(uri: string) {
  for (const path of [uri, `${uri}.base`]) monaco.editor.getModel(monaco.Uri.parse(path))?.dispose();
}
