// Editor de código (Monaco, o editor do VS Code). Carregado sob demanda: o pacote é grande e só
// entra quando o usuário abre um arquivo. Os testes trocam este módulo por um campo de texto.
import { useEffect, useImperativeHandle, useRef, type Ref } from "react";
import * as monaco from "monaco-editor";
import { DiffEditor, Editor, loader } from "@monaco-editor/react";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import JsonWorker from "monaco-editor/language/json/json.worker?worker";
import CssWorker from "monaco-editor/language/css/css.worker?worker";
import HtmlWorker from "monaco-editor/language/html/html.worker?worker";
import TsWorker from "monaco-editor/language/typescript/ts.worker?worker";
import { codeFont, colorResolver, subscribeAppearance } from "@/lib/appearance";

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
      "editorGutter.background": bg.hex,
      "editorLineNumber.foreground": mutedFg.hex,
      "editorLineNumber.activeForeground": fg.hex,
      "editorCursor.foreground": primary.hex,
      "editor.selectionBackground": `${primary.hex}55`,
      "editor.inactiveSelectionBackground": `${primary.hex}30`,
      "editor.lineHighlightBackground": `${muted.hex}99`,
      "editor.lineHighlightBorder": "#00000000",
      "editorWidget.background": bg.hex,
      "editorWidget.border": line.hex,
      "editorSuggestWidget.background": bg.hex,
      "editorSuggestWidget.border": line.hex,
      "editorHoverWidget.background": bg.hex,
      "editorHoverWidget.border": line.hex,
      "input.background": bg.hex,
      "input.border": line.hex,
      "focusBorder": primary.hex,
      "scrollbarSlider.background": `${mutedFg.hex}33`,
      "scrollbarSlider.hoverBackground": `${mutedFg.hex}55`,
      "editorIndentGuide.background1": `${line.hex}`,
    },
  });
  monaco.editor.setTheme(THEME);
  const font = codeFont();
  for (const editor of [...monaco.editor.getEditors(), ...monaco.editor.getDiffEditors()]) editor.updateOptions(font);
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
}

interface Common {
  /** Identifica o modelo: desfazer e posição sobrevivem à troca de aba. */
  uri: string;
  label: string;
  readOnly: boolean;
  onChange: (text: string) => void;
  onSave: () => void;
  ref?: Ref<CodeEditorHandle>;
}

function useLatest<T>(value: T) {
  const ref = useRef(value);
  useEffect(() => { ref.current = value; });
  return ref;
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

export function CodeEditor({ uri, label, value, readOnly, onChange, onSave, ref }: Common & { value: string }) {
  const editor = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const save = useLatest(onSave);
  useImperativeHandle(ref, () => ({ selectedLines: () => selectionOf(editor.current) }), []);
  return (
    <Editor
      path={uri}
      language={languageOf(uri)}
      value={value}
      theme={THEME}
      keepCurrentModel
      loading={null}
      options={{ ...baseOptions(), readOnly, ariaLabel: label }}
      onChange={(text) => { if (text !== undefined) onChange(text); }}
      onMount={(instance) => {
        editor.current = instance;
        instance.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => save.current());
      }}
    />
  );
}

export function CodeDiff({ uri, label, original, modified, readOnly, onChange, onSave, ref }: Common & {
  original: string;
  modified: string;
}) {
  const editor = useRef<monaco.editor.IStandaloneDiffEditor | null>(null);
  const save = useLatest(onSave);
  const change = useLatest(onChange);
  useImperativeHandle(ref, () => ({ selectedLines: () => selectionOf(editor.current?.getModifiedEditor() ?? null) }), []);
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
        readOnly,
        originalEditable: false,
        renderSideBySideInlineBreakpoint: 700,
        ariaLabel: label,
      }}
      onMount={(instance) => {
        editor.current = instance;
        const modifiedEditor = instance.getModifiedEditor();
        modifiedEditor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => save.current());
        modifiedEditor.onDidChangeModelContent(() => change.current(modifiedEditor.getValue()));
      }}
    />
  );
}

/** Libera o modelo (texto e histórico de desfazer) de um arquivo cuja aba fechou. */
export function disposeModel(uri: string) {
  for (const path of [uri, `${uri}.base`]) monaco.editor.getModel(monaco.Uri.parse(path))?.dispose();
}
