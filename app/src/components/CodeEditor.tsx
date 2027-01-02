// Editor de código (Monaco, o editor do VS Code). Carregado sob demanda: o pacote é grande e só
// entra quando o usuário abre um arquivo. Os testes trocam este módulo por um campo de texto.
import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import * as monaco from "monaco-editor";
import { setupJavaScript, setupTypeScript } from "monaco-editor/languages/features/typescript/tsMode";
import { DiffEditor, loader } from "@monaco-editor/react";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import JsonWorker from "monaco-editor/language/json/json.worker?worker";
import CssWorker from "monaco-editor/language/css/css.worker?worker";
import HtmlWorker from "monaco-editor/language/html/html.worker?worker";
import TsWorker from "monaco-editor/language/typescript/ts.worker?worker";
import { codeFont, colorResolver, subscribeAppearance } from "@/lib/appearance";
import { CODE_COLORS, codeVar, type CodeColor } from "@/lib/package-themes";
import type { Snippet } from "@/lib/ask-agent";
import { languageOf } from "@/lib/file-language";
import { useUserSettings } from "@/lib/settings-context";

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

/**
 * O analisador de TypeScript tem 7 MB e só ajuda quem edita (completar, erros de sintaxe). O Monaco o carregaria ao abrir
 * qualquer arquivo da linguagem: aqui ela começa sem nada ligado, e a primeira edição liga tudo.
 */
const analysis = [
  { language: "typescript", defaults: monaco.typescript.typescriptDefaults, start: setupTypeScript },
  { language: "javascript", defaults: monaco.typescript.javascriptDefaults, start: setupJavaScript },
].map(({ language, defaults, start }) => {
  // O Monaco também liga a linguagem sozinho, às vezes depois da primeira edição: o padrão dele fica vazio para sempre, e só
  // a nossa chamada vê tudo ligado. Com os dois, cada sugestão viria em dobro.
  const full = Object.create(defaults, { modeConfiguration: { value: defaults.modeConfiguration } }) as typeof defaults;
  defaults.setModeConfiguration({});
  let on = false;
  return {
    language,
    start: () => {
      if (on) return;
      on = true;
      start(full);
    },
  };
});

// Como no VS Code, que abre `tsconfig.json` e afins aceitando comentário e vírgula no fim.
monaco.json.jsonDefaults.setDiagnosticsOptions({ validate: true, allowComments: true, trailingCommas: "ignore", comments: "ignore" });

const THEME = "av";

/** Os tokens do Monaco de cada cor do código. Os mais específicos repetem os que o `vs` e o `vs-dark` pintam à parte. */
const CODE_TOKENS: Record<CodeColor, readonly string[]> = {
  comment: ["comment"],
  keyword: ["keyword", "keyword.flow", "keyword.json", "keyword.flow.scss", "operator.scss", "operator.sql", "operator.swift"],
  string: ["string", "string.html", "string.sql", "string.yaml", "string.value.json", "attribute.value"],
  constant: ["number", "number.hex", "constant", "regexp", "attribute.value.number", "attribute.value.unit", "attribute.value.hex", "annotation"],
  function: ["type", "predefined", "predefined.sql"],
  variable: ["variable", "variable.predefined", "variable.parameter", "attribute.name", "string.key.json", "key"],
  tag: ["tag", "metatag", "metatag.html", "metatag.xml", "tag.id.pug", "tag.class.pug"],
};

const zooms = new WeakMap<monaco.editor.IEditor, number>();

function applyTheme() {
  const colors = colorResolver(document.body);
  const bg = colors.resolve("--ui-background");
  const chrome = colors.resolve("--av-chrome");
  const fg = colors.resolve("--ui-foreground");
  const muted = colors.resolve("--ui-muted");
  const mutedFg = colors.resolve("--ui-muted-foreground");
  const line = colors.resolve("--ui-border");
  const primary = colors.resolve("--ui-primary");
  const defined = getComputedStyle(document.documentElement);
  const rules = CODE_COLORS.flatMap((name) => {
    if (!defined.getPropertyValue(codeVar(name))) return [];
    const foreground = colors.resolve(codeVar(name)).hex.slice(1);
    return CODE_TOKENS[name].map((token) => ({ token, foreground }));
  });
  colors.done();
  monaco.editor.defineTheme(THEME, {
    base: bg.luminance < 128 ? "vs-dark" : "vs",
    inherit: true,
    rules,
    colors: {
      "editor.background": bg.hex,
      "editor.foreground": fg.hex,
      "editorGutter.background": bg.hex,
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
  for (const editor of [...monaco.editor.getEditors(), ...monaco.editor.getDiffEditors()]) editor.updateOptions(zoomed(editor, font));
  // A fonte escolhida só baixa quando usada: o editor mede de novo quando ela chega.
  void document.fonts?.load(`${font.fontSize}px ${font.fontFamily}`).then(() => monaco.editor.remeasureFonts(), () => {});
}

/** O tamanho escolhido para o arquivo de cada editor: mudar a fonte do app não o desfaz. */
function zoomed(editor: monaco.editor.IEditor, font = codeFont()) {
  return { ...font, fontSize: font.fontSize * (zooms.get(editor) ?? 1) };
}

function setZoom(editor: monaco.editor.IStandaloneCodeEditor | monaco.editor.IStandaloneDiffEditor, percent = 100) {
  const parts = "getModifiedEditor" in editor ? [editor, editor.getOriginalEditor(), editor.getModifiedEditor()] : [editor];
  for (const part of parts) zooms.set(part, percent / 100);
  editor.updateOptions(zoomed(editor));
}

applyTheme();
subscribeAppearance(applyTheme);

/** A linguagem do arquivo, com as associações do usuário (`lib/file-language.ts`). */
function useLanguage(path: string, text: string) {
  const { fileAssociations } = useUserSettings();
  const end = text.indexOf("\n");
  return languageOf(path, (end < 0 ? text : text.slice(0, end)).slice(0, 200), monaco.languages.getLanguages(), fileAssociations);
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
  /** Tamanho do texto, em porcentagem do normal. */
  zoom?: number;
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
function useKeepView(editor: { current: monaco.editor.IStandaloneDiffEditor | null }, ...texts: string[]) {
  const view = useRef<monaco.editor.IDiffEditorViewState>(null);
  useLayoutEffect(() => { view.current = editor.current?.saveViewState() ?? null; }, texts);
  useEffect(() => { if (view.current) editor.current?.restoreViewState(view.current); }, texts);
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
  return editor.addAction({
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

interface Pooled { editor: monaco.editor.IStandaloneCodeEditor; box: HTMLElement }

/** Montar um editor custa mais que trocar o arquivo dele: quem fecha deixa o seu aqui para o próximo que abrir. */
const spare: Pooled[] = [];

function newEditor(): Pooled {
  const box = document.createElement("div");
  box.style.cssText = "width:100%;height:100%";
  return { box, editor: monaco.editor.create(box, { ...baseOptions(), theme: THEME, model: null }) };
}

function release(pooled: Pooled) {
  pooled.editor.setModel(null);
  pooled.box.remove();
  if (spare.length) pooled.editor.dispose();
  else spare.push(pooled);
}

/** Deixa um editor pronto antes do primeiro arquivo (`lib/preload-editor.ts`). */
export function warmEditor() {
  if (!spare.length) spare.push(newEditor());
}

/** O que volta com o arquivo ao reabrir a aba: cursor, rolagem e a linha pedida que já foi mostrada. */
const views = new Map<string, { view: monaco.editor.ICodeEditorViewState | null; goto?: number }>();

function setText(editor: monaco.editor.IStandaloneCodeEditor, model: monaco.editor.ITextModel, text: string, undo: boolean) {
  if (model.getValue() === text) return;
  const view = editor.saveViewState();
  if (undo) {
    editor.executeEdits("", [{ range: model.getFullModelRange(), text, forceMoveMarkers: true }]);
    editor.pushUndoStop();
  } else model.setValue(text);
  editor.restoreViewState(view);
}

export function CodeEditor({ uri, label, zoom, value, ask, goto, markers, onChange, file, light, ref }: Common & {
  value: string;
  /** Com ele, o texto é editável; sem ele, só leitura. */
  onChange?: (value: string) => void;
  /** Um arquivo do disco: editar não muda o minimapa nem o recuo dele. */
  file?: boolean;
  /** Arquivo grande: sem cores, minimapa, dobras nem links, para abrir e rolar rápido. */
  light?: boolean;
  markers?: readonly CodeMarker[];
  /** Linha a mostrar e onde pôr o cursor (link de stack trace); `at` repete o pedido para a mesma linha. */
  goto?: { line: number; at: number };
}) {
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const detected = useLanguage(uri, value);
  const language = light ? "plaintext" : detected;
  const [mounted, setMounted] = useState<monaco.editor.IStandaloneCodeEditor | null>(null);
  const asking = useLatest(ask);
  const changed = useLatest(onChange);
  const editable = !!onChange;
  /** O texto que entra vem de fora: não é digitação. */
  const syncing = useRef(false);
  const options: monaco.editor.IStandaloneEditorConstructionOptions = {
    readOnly: !editable,
    ariaLabel: label,
    minimap: { enabled: !light && (!editable || !!file), renderCharacters: false },
    folding: !light,
    links: !light,
    occurrencesHighlight: light ? "off" : "singleFile",
  };

  useLayoutEffect(() => {
    const pooled = spare.pop() ?? newEditor();
    const instance = pooled.editor;
    const path = monaco.Uri.parse(uri);
    const model = monaco.editor.getModel(path) ?? monaco.editor.createModel(value, language, path);
    host.current!.append(pooled.box);
    // Fora da página o editor mede zero: sem isto, a rolagem até a linha pedida se perde.
    instance.layout();
    instance.updateOptions(options);
    setZoom(instance, zoom);
    // O modelo sobrevive à aba e pode ser de uma leitura antiga.
    if (model.getValue() !== value) model.setValue(value);
    instance.setModel(model);
    instance.restoreViewState(views.get(uri)?.view ?? null);
    const action = addAskAction(instance, asking);
    const typing = instance.onDidChangeModelContent(() => { if (!syncing.current) changed.current?.(instance.getValue()); });
    editor.current = instance;
    setMounted(instance);
    return () => {
      views.set(uri, { ...views.get(uri), view: instance.saveViewState() });
      // A busca aberta reapareceria no próximo arquivo.
      instance.trigger("", "closeFindWidget", null);
      action?.dispose();
      typing.dispose();
      editor.current = null;
      setMounted(null);
      release(pooled);
    };
  }, [uri]);
  useLayoutEffect(() => { mounted?.updateOptions(options); }, [mounted, editable, label, file, light]);
  useLayoutEffect(() => { if (mounted) setZoom(mounted, zoom); }, [mounted, zoom]);
  useLayoutEffect(() => {
    const model = mounted?.getModel();
    if (!model) return;
    syncing.current = true;
    setText(mounted!, model, value, editable);
    syncing.current = false;
  }, [mounted, value]);
  useEffect(() => {
    const model = mounted?.getModel();
    if (!model) return;
    if (model.getLanguageId() !== language) monaco.editor.setModelLanguage(model, language);
    if (!editable) return;
    if (!file) model.updateOptions({ tabSize: 2 });
    analysis.find((a) => a.language === language)?.start();
  }, [mounted, language, editable, file]);
  useEffect(() => {
    if (!mounted || !goto || views.get(uri)?.goto === goto.at) return;
    views.set(uri, { view: null, goto: goto.at });
    const line = Math.min(goto.line, mounted.getModel()?.getLineCount() ?? goto.line);
    mounted.revealLineInCenter(line, monaco.editor.ScrollType.Immediate);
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
  return <div ref={host} className="size-full" />;
}

export function CodeDiff({ uri, label, zoom, original, modified, ask, ref }: Common & {
  original: string;
  modified: string;
}) {
  const editor = useRef<monaco.editor.IStandaloneDiffEditor | null>(null);
  const asking = useLatest(ask);
  const latest = useLatest(modified);
  useEffect(() => { if (editor.current) setZoom(editor.current, zoom); }, [zoom]);
  useKeepView(editor, original, modified);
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
  const language = useLanguage(uri, modified || original);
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
        fontSize: codeFont().fontSize * (zoom ?? 100) / 100,
        readOnly: true,
        originalEditable: false,
        renderSideBySideInlineBreakpoint: 700,
        ariaLabel: label,
      }}
      onMount={(instance) => {
        editor.current = instance;
        setZoom(instance, zoom);
        const modifiedEditor = instance.getModifiedEditor();
        syncModel(modifiedEditor, latest.current);
        // No diff avulso, os editores internos também são standalone (têm `addAction`).
        addAskAction(modifiedEditor as monaco.editor.IStandaloneCodeEditor, asking);
      }}
    />
  );
}

/** Libera o modelo (texto e posição) de um arquivo cuja aba fechou. O mesmo arquivo aberto em outro lugar usa o mesmo modelo: ele só sai
 * quando o último editor o soltar. */
export function disposeModel(uri: string) {
  views.delete(uri);
  for (const path of [uri, `${uri}.base`]) {
    const model = monaco.editor.getModel(monaco.Uri.parse(path));
    if (!model) continue;
    if (!model.isAttachedToEditor()) {
      model.dispose();
      continue;
    }
    const waiting = model.onDidChangeAttached(() => queueMicrotask(() => {
      if (model.isDisposed() || model.isAttachedToEditor()) return;
      waiting.dispose();
      model.dispose();
    }));
  }
}
