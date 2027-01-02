import type { UIMessage } from "@tanstack/ai";
import { targetAction } from "@/lib/context-menus/registry";
import { MenuItem } from "@ui-sdk/react/menu";
import { useOpenInEditor } from "./OpenInEditor";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useMutation, useQueries, useQuery, useQueryClient, type QueryClient, type QueryKey, type UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon, FileIcon, FolderIcon, SparklesIcon, XIcon } from "lucide-react";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Resizable, ResizableHandle, ResizablePanel } from "@ui-sdk/react/resizable";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { Tree, TreeGroup, TreeItem, TreeItemIndicator, TreeItemLabel } from "@ui-sdk/react/tree";
import { api, ApiError, type Project, type Task, type TaskFile, type TaskFileListing, type TaskFileSave, type TaskReview } from "@/api";
import { useElementAtLeast } from "@/hooks/use-element-width";
import { useOnScreen } from "@/hooks/use-on-screen";
import { cx } from "@/lib/cx";
import { TAB_BAR_CLASS, TAB_BUTTON_CLASS, TAB_CLOSE_CLASS, TAB_WRAP_CLASS, middleClickClose, wheelSideways } from "./TabStrip";
import { askPrompt, projectRelative, type DelegatePrefill } from "@/lib/ask-agent";
import { isApple } from "@/lib/keymap";
import { runAction, useActionHandler, useWheelShortcuts, type ActionContext } from "@/lib/actions";
import { draftKey, dropDraft, getDraft, setDraft, setEditing, useDraft, useEditing, useHasDraft } from "@/lib/file-drafts";
import { keys, useProjectChanges, useProjects, useTaskReview } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { layoutStorage } from "@/lib/layout";
import { zoomBy } from "@/lib/file-zoom";
import { preloadEditor } from "@/lib/preload-editor";
import { useUserSettings } from "@/lib/settings-context";
import {
  FILES_SCOPE, closeFile, openFile, useCenterWorkspace, useTaskWorkspace, useWorkspaceStore, openCenterFile,
  type FileTab, type Workspace, type WorkspaceUpdate,
} from "@/lib/task-workspace";
import { getActiveCompose } from "@/lib/mcp-apps";
import type { CodeEditorHandle } from "./CodeEditor";
import { FilePatch } from "./FilePatch";
import { basename, folderHints, isWindowsPath, joinPath, relativeTo, samePath } from "@/lib/paths";
import { conversationEdits, type EditedFile } from "@/lib/work-summary";
import { FileLineCounts } from "./FileLineCounts";
import { PlainButton } from "@/components/PlainButton";

// O Monaco só é baixado quando o primeiro arquivo abre.
const CodeEditor = lazy(() => import("./CodeEditor").then((m) => ({ default: m.CodeEditor })));
const FileMarkdown = lazy(() => import("./FileMarkdown"));
const CodeDiff = lazy(() => import("./CodeEditor").then((m) => ({ default: m.CodeDiff })));

/** De onde vêm os arquivos: a pasta (ou worktree) de uma tarefa ou a pasta de um projeto. */
export type FileScope = { kind: "task" | "project"; id: string };

const fileApi = {
  read: (scope: FileScope, path: string) =>
    scope.kind === "task" ? api.taskFile(scope.id, path) : api.projectFile(scope.id, path),
  save: (scope: FileScope, path: string, file: TaskFileSave) =>
    scope.kind === "task" ? api.saveTaskFile(scope.id, path, file) : api.saveProjectFile(scope.id, path, file),
  base: (scope: FileScope, path: string) =>
    scope.kind === "task" ? api.taskFileBase(scope.id, path) : api.projectFileBase(scope.id, path),
};

const fileKey = (scope: FileScope, path: string) => [`${scope.kind}-file`, scope.id, path];
const isStatus = (error: unknown, status: number) => error instanceof ApiError && error.status === status;

/** Grava a edição de um arquivo. Com `create`, ele saiu do disco e é criado de novo. */
async function saveDraft(client: QueryClient, scope: FileScope, path: string, create = false) {
  const key = draftKey(scope, path);
  const draft = getDraft(key);
  if (!draft) return;
  const { revision } = await fileApi.save(scope, path, create ? { text: draft.text } : draft);
  // Uma leitura começada antes de gravar traria o texto antigo.
  await client.cancelQueries({ queryKey: fileKey(scope, path) });
  client.setQueryData<TaskFile>(fileKey(scope, path), { text: draft.text, revision });
  // O que foi digitado enquanto gravava continua por salvar, agora sobre a versão nova.
  const now = getDraft(key);
  setDraft(key, now && now.text !== draft.text ? { ...now, revision } : undefined);
  void client.invalidateQueries({ queryKey: scope.kind === "task" ? keys.review(scope.id) : keys.changes(scope.id) });
}

const REREAD_MS = 4000;

/**
 * Leitura do disco: relê ao reabrir (`staleTime` 0). À vista (`seen`), relê também de tempos em tempos quando nada avisa
 * da mudança (`blind`) ou para sair de uma falha. Um arquivo grande só ao reabrir. O que nunca abriu (binário, grande demais) não entra no intervalo,
 * para não alternar entre o erro e "carregando".
 */
const diskRead = (seen: boolean, blind: boolean) => ({
  retry: false,
  staleTime: 0,
  refetchInterval: ({ state }: { state: { data: unknown; status: string } }) =>
    seen && state.data !== undefined && !(state.data as Partial<TaskFile> | null)?.large && (blind || state.status === "error") ? REREAD_MS : false,
} as const);

/** Relê as consultas em uso que começam por `keys` quando `signature` varia. */
function useRereadOn(signature: string | undefined, ...keys: QueryKey[]) {
  const client = useQueryClient();
  const last = useRef(signature);
  useEffect(() => {
    if (last.current === signature) return;
    last.current = signature;
    for (const queryKey of keys) void client.invalidateQueries({ queryKey });
  });
}

/** A lista de mudanças não existe (pasta sem git ou compartilhada) ou parou de responder: não dá para esperar por ela. */
const withoutChanges = (changes: Changes) => "unavailable" in changes || changes.query.isError;

/** Largura a partir da qual os arquivos ficam ao lado da conversa, e não embaixo. */
const SIDE_BY_SIDE = 672;
const PANEL = "grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] p-0";

/**
 * Conteúdo (conversa e editor) e painel de arquivos lado a lado (ou um sobre o outro, se faltar
 * largura), com a divisão ajustável e guardada em `av.layout.files*`. Fechado, o conteúdo ocupa tudo.
 */
export function FilesSplit({ open, main, files }: { open: boolean; main: ReactNode; files: ReactNode }) {
  const { t } = useTranslation();
  const [ref, wide] = useElementAtLeast<HTMLDivElement>(SIDE_BY_SIDE, true);
  return (
    <div ref={ref} className={cx(PANEL, "h-full")}>
      {open ? (
        <Resizable
          key={wide ? "wide" : "narrow"}
          orientation={wide ? "horizontal" : "vertical"}
          autoSaveId={wide ? "files" : "files-narrow"}
          storage={layoutStorage}
          className="h-full min-h-0 rounded-none border-0"
        >
          <ResizablePanel id="conversation" minSize={wide ? "320px" : 20} className={PANEL}>
            {main}
          </ResizablePanel>
          <ResizableHandle aria-label={t("taskFiles.resize")} />
          <ResizablePanel id="files" defaultSize={wide ? 28 : 40} minSize={wide ? "200px" : 15} className={PANEL}>
            {files}
          </ResizablePanel>
        </Resizable>
      ) : (
        <>
          {main}
          {files}
        </>
      )}
    </div>
  );
}

type Changes =
  | { unavailable: string }
  | { query: UseQueryResult<TaskReview | null, Error>; empty: string };

/** Um arquivo editado pela conversa. `path`: a aba dele, relativa à pasta da tarefa ou, fora dela, o caminho inteiro. */
export interface EditedEntry extends EditedFile {
  /** O projeto cadastrado em que ele está, quando não é a pasta da tarefa. */
  elsewhere?: { project: Project; path: string };
  /** Está fora da pasta da tarefa. */
  outside: boolean;
}

const NO_PROJECTS: Project[] = [];
const NO_MESSAGES: readonly UIMessage[] = [];

/** As edições da conversa que o git da tarefa não mostra: sem worktree, todas; com ela, só as de fora. */
function useEdited(messages: readonly UIMessage[], root: string, worktree: boolean, projects: Project[]): EditedEntry[] {
  const edits = useMemo(() => conversationEdits(messages), [messages]);
  return useMemo(() => edits.flatMap((file): EditedEntry[] => {
    const relative = isAbsolute(file.path) ? relativeTo(file.path, root) : file.path.replace(/^\.[\\/]/, "");
    if (relative) return worktree ? [] : [{ ...file, path: relative, outside: false }];
    const project = projectOf(file.path, projects);
    const path = project && relativeTo(file.path, project.path);
    return [{ ...file, outside: true, elsewhere: project && path ? { project, path } : undefined }];
  }), [edits, root, worktree, projects]);
}

const isAbsolute = (path: string) => path.startsWith("/") || isWindowsPath(path);

/** Tudo o que o editor precisa saber dos arquivos de uma tarefa ou de um projeto. */
export interface FilesContext {
  scope: FileScope;
  changes: Changes;
  available: boolean;
  workspace: Omit<Workspace, "message" | "parts">;
  update: WorkspaceUpdate;
  /** O que a conversa editou fora do que `changes` cobre: a pasta compartilhada ou outro repositório. */
  edited?: EditedEntry[];
  /** Sem ele o botão de referenciar some. */
  onReference?: (text: string) => void;
  /** "Pedir ao agent": pasta que escolhe o projeto no Delegar e o caminho relativo a ele. */
  ask?: { cwd: string; path: (path: string) => string };
}

/** O painel de arquivos é só da tarefa: os do projeto ficam nos plugins da Loja. */
export interface TaskFilesContext extends FilesContext {
  subtitle: string;
  subtitleTitle: string;
}

export function useTaskFiles(task: Task, onReference: (text: string) => void, messages: readonly UIMessage[] = NO_MESSAGES): TaskFilesContext {
  const { t } = useTranslation();
  const worktree = task.worktree;
  const { workspace, update } = useTaskWorkspace(task);
  const { data: projects = NO_PROJECTS } = useProjects();
  const projectPath = projectOf(task.origin_dir ?? task.cwd, projects)?.path;
  const used = workspace.filesOpen || workspace.files.length > 0;
  const edited = useEdited(used ? messages : NO_MESSAGES, worktree?.path ?? task.cwd, worktree != null, projects);
  const review = useTaskReview(
    task.id, used && worktree != null && worktree.state !== "discarded", 0, worktree?.state === "active" ? 4000 : false,
  );
  return {
    scope: { kind: "task", id: task.id },
    subtitle: worktree?.branch ?? task.cwd,
    subtitleTitle: worktree?.path ?? task.cwd,
    changes: (!worktree || worktree.state === "discarded")
      ? { unavailable: t(worktree ? "taskFiles.closed" : "taskFiles.shared") }
      : { query: review, empty: t("taskFiles.none") },
    available: worktree == null || worktree.state === "active",
    edited,
    workspace,
    update,
    // Pela regra de caminhos (`lib/paths.ts`): no Windows o separador é `\\` e a comparação ignora maiúsculas e a barra do fim.
    // O que a conversa editou fora da pasta já vem com o caminho inteiro.
    onReference: (path) => onReference(worktree && !isAbsolute(path) && !samePath(worktree.dir, worktree.path) ? joinPath(worktree.path, path) : path),
    // Com worktree os caminhos partem da raiz dela, que corresponde ao repositório do projeto.
    ask: { cwd: task.cwd, path: (path) => (isAbsolute(path) ? path : projectRelative(path, worktree?.repo ?? task.cwd, projectPath)) },
  };
}

/** Os arquivos do editor do centro. Citar um deles põe o caminho inteiro no rascunho da conversa aberta,
 * que pode ser de outro projeto. */
function useCenterFiles(project: Project | undefined): FilesContext {
  const { t } = useTranslation();
  const { workspace, update } = useCenterWorkspace(project?.id ?? "");
  const changes = useProjectChanges(project?.id ?? "", !!project && workspace.files.length > 0);
  return {
    scope: { kind: "project", id: project?.id ?? "" },
    changes: changes.data === null
      ? { unavailable: t("projectView.noGit") }
      : { query: changes, empty: t("projectFiles.none") },
    available: true,
    workspace,
    update,
    onReference: project && ((path) => getActiveCompose()?.insert(joinPath(project.path, path))),
    ask: project && { cwd: project.path, path: (path) => path },
  };
}

/** Os arquivos abertos no editor do centro, para `CenterEditorSplit`. */
export function CenterFiles({ projectId }: { projectId: string }) {
  const project = useProjects().data?.find((p) => p.id === projectId);
  return <OpenFiles files={useCenterFiles(project)} />;
}

function fileActions(files: FilesContext, path: string) {
  const change = "query" in files.changes && files.changes.query.data?.files.find((file) => file.path === path);
  const select = (mode: FileTab["mode"]) => files.update((state) => openFile(state, path, mode));
  return {
    kind: "file" as const, scope: files.scope, path, copy: copyText, ask: askAbout(files, path),
    reference: files.onReference && (() => files.onReference?.(path)),
    view: files.available && (!change || (!change.binary && change.change !== "deleted")) ? () => select("view") : undefined,
    diff: change ? () => select("diff") : undefined,
  };
}

function ExternalEditor({ scope }: { scope: FileScope }) {
  const { t } = useTranslation();
  const open = useOpenInEditor(scope.kind === "task" ? { task: scope.id } : { project: scope.id });
  return <MenuItem onSelect={() => void open()}>{t("contextMenu.editor")}</MenuItem>;
}

function askAbout(files: FilesContext, path: string) {
  const target = files.ask;
  if (!target) return;
  return () => runAction("tasks.delegate", {
    kind: "prefill", cwd: target.cwd, prompt: "@" + target.path(path) + " ",
  } satisfies DelegatePrefill);
}

/** Painel lateral: o que mudou e a árvore da pasta. Escolher um arquivo abre uma aba no editor. */
export function FilesPanel({ files, onClose }: { files: TaskFilesContext; onClose: () => void }) {
  const { t } = useTranslation();
  const { changes, workspace: { filesOpen, tab, active }, update } = files;
  const review = "query" in changes ? changes.query : null;
  const open = (path: string, mode: FileTab["mode"]) => update((state) => openFile(state, path, mode));

  useEffect(() => { if (filesOpen) preloadEditor(); }, [filesOpen]);

  if (!filesOpen) return <aside id="task-files" hidden />;

  return (
    <aside
      id="task-files"
      aria-label={t("taskFiles.title")}
      className="bg-bg flex h-full min-h-0 min-w-0 flex-col overflow-y-auto overscroll-contain"
    >
      <header className="border-line flex items-center justify-between gap-2 border-b px-3 py-2">
        <div className="min-w-0">
          <h2 className="text-sm font-semibold">{t("taskFiles.title")}</h2>
          <p title={files.subtitleTitle} className="text-muted-fg truncate font-mono text-xs">{files.subtitle}</p>
        </div>
        <Button aria-label={t("taskFiles.close")} onClick={onClose}><XIcon aria-hidden /></Button>
      </header>
      <Tabs
        value={tab}
        onValueChange={(value) => { if (value) update((state) => ({ ...state, tab: value })); }}
        className="flex min-h-0 flex-1 flex-col px-3 py-2"
      >
        <TabsList aria-label={t("taskFiles.scope")} className="mb-2 shrink-0">
          <TabsTab value="changed">{t("taskFiles.changed")}</TabsTab>
          <TabsTab value="all">{t("taskFiles.all")}</TabsTab>
        </TabsList>
        <TabsPanel value="changed" className="min-h-0 flex-1 overflow-auto">
          {!review ? (
            !files.edited?.length && <p className="text-muted-fg text-sm">{"unavailable" in changes && changes.unavailable}</p>
          ) : (
            <>
              {review.isPending && <p role="status" className="av-shimmer">{t("review.loading")}</p>}
              {review.isError && <p role="alert" className="text-failed text-sm">{review.error.message}</p>}
              {review.data?.files.length === 0 && <p className="text-muted-fg text-sm">{"empty" in changes && changes.empty}</p>}
              {!!review.data?.files.length && (
                <p className="text-muted-fg px-2 pb-1 text-xs">
                  {t("review.summary", { count: review.data.files.length + review.data.omitted })}{" "}
                  <FileLineCounts added={review.data.additions} removed={review.data.deletions} />
                </p>
              )}
              <ul>
                {review.data?.files.map((file) => {
                  const target = {
                    ...fileActions(files, file.path),
                    open: () => open(file.path, file.change === "added" && files.available ? "view" : "diff"),
                  };
                  return (
                  <li key={file.path}>
                    <ActionMenu extra={<ExternalEditor scope={files.scope} />} target={target}>
                      <Button
                        aria-pressed={active === file.path}
                        // Arquivo novo abre direto se a worktree ainda estiver disponível.
                        {...targetAction(target, "open").button}
                        className="hover:bg-muted data-pressed:bg-muted h-auto w-full justify-between gap-2 border-0 bg-transparent px-2 py-1 text-start shadow-none"
                      >
                        <span title={file.path} className="min-w-0 flex-1 truncate font-mono text-xs">{file.path}</span>
                        {!file.binary && (
                          <span className="shrink-0 text-xs tabular-nums">
                            <span className="text-completed">+{file.additions}</span>{" "}
                            <span className="text-failed">−{file.deletions}</span>
                          </span>
                        )}
                        <span className="text-muted-fg shrink-0 text-xs">{t(`review.change.${file.change}`)}</span>
                      </Button>
                    </ActionMenu>
                  </li>
                  );
                })}
              </ul>
              {!!review.data?.omitted && <p className="text-muted-fg text-sm">{t("review.omitted", { count: review.data.omitted })}</p>}
            </>
          )}
          {!!files.edited?.length && <EditedFiles files={files} edited={files.edited} separate={!!review} />}
        </TabsPanel>
        <TabsPanel value="all" keepMounted className="min-h-0 flex-1 overflow-auto">
          {files.available ? (
            <FileTree
              files={files}
              active={filesOpen && tab === "all"}
              selected={active ?? undefined}
              onSelect={(path) => open(path, "view")}
            />
          ) : <p className="text-muted-fg text-sm">{t("taskFiles.closed")}</p>}
        </TabsPanel>
      </Tabs>
    </aside>
  );
}

/** O que a conversa editou, agrupado pelo repositório ou pasta, cada arquivo com o diff das edições. */
function EditedFiles({ files, edited, separate }: { files: FilesContext; edited: EditedEntry[]; separate: boolean }) {
  const { t } = useTranslation();
  const groups = new Map<string, EditedEntry[]>();
  for (const file of edited) {
    const group = !file.outside ? "" : file.elsewhere?.project.name ?? t("taskFiles.editedOutside");
    groups.set(group, [...(groups.get(group) ?? []), file]);
  }
  return (
    <div className={cx("flex flex-col gap-2", separate && "border-line mt-3 border-t pt-2")}>
      {[...groups].map(([group, entries]) => (
        <section key={group} aria-label={group || t("taskFiles.edited")}>
          {(group || separate) && <h3 className="text-muted-fg px-2 py-1 text-xs font-medium">{group || t("taskFiles.edited")}</h3>}
          <ul>
            {entries.map((file) => (
              <li key={file.path}>
                <Button
                  aria-pressed={files.workspace.active === file.path}
                  onClick={() => files.update((state) => openFile(state, file.path, "diff"))}
                  className="hover:bg-muted data-pressed:bg-muted h-auto w-full justify-between gap-2 border-0 bg-transparent px-2 py-1 text-start shadow-none"
                >
                  <span title={file.path} className="min-w-0 flex-1 truncate font-mono text-xs">{file.elsewhere?.path ?? file.path}</span>
                  <FileLineCounts {...file} />
                </Button>
              </li>
            ))}
          </ul>
        </section>
      ))}
      <p className="text-muted-fg px-2 text-xs">{t("taskFiles.editedHint")}</p>
    </div>
  );
}

/** Largura mínima para o editor ficar ao lado da conversa; abaixo disso, empilha. */
const EDITOR_SIDE_BY_SIDE = 760;

/**
 * Divide o conteúdo entre os arquivos abertos e a conversa, empilhados (editor em cima) ou lado a
 * lado, conforme a configuração. Sem arquivo aberto, só a conversa.
 */
export function EditorSplit({ files, children }: { files: FilesContext; children: ReactNode }) {
  const { t } = useTranslation();
  const { editorSplit } = useUserSettings();
  const [ref, fits] = useElementAtLeast<HTMLDivElement>(EDITOR_SIDE_BY_SIDE, true);
  const side = editorSplit === "horizontal" && fits;
  if (files.workspace.files.length === 0) return children;
  const editor = (
    <ResizablePanel id="editor" defaultSize={side ? 55 : 60} minSize={side ? "320px" : 15} className={PANEL}>
      <OpenFiles files={files} />
    </ResizablePanel>
  );
  const conversation = (
    <ResizablePanel id="conversation" minSize={side ? "280px" : 10} className={PANEL}>
      {children}
    </ResizablePanel>
  );
  return (
    <div ref={ref} className={cx(PANEL, "h-full")}>
      <Resizable
        key={side ? "side" : "stacked"}
        orientation={side ? "horizontal" : "vertical"}
        autoSaveId={side ? "editor-side" : "editor"}
        storage={layoutStorage}
        className="h-full min-h-0 min-w-0 rounded-none border-0"
      >
        {/* Lado a lado, o editor fica junto da árvore de arquivos, à direita da conversa. */}
        {side ? conversation : editor}
        <ResizableHandle aria-label={t("editor.resize")} />
        {side ? editor : conversation}
      </Resizable>
    </div>
  );
}

function modelUri(scope: FileScope, path: string) {
  return `inmemory://${scope.kind}-${scope.id}/${path}`;
}

/** Onde o usuário mexeu por último, quando há arquivos abertos em dois lugares. */
let lastFiles: Element | null = null;

function OpenFiles({ files }: { files: FilesContext }) {
  const { t } = useTranslation();
  const { scope, workspace: { files: tabs, active }, update } = files;
  const current = tabs.find((tab) => tab.path === active) ?? tabs[0];
  const dirty = useHasDraft(scope);
  /** Abas com alterações por salvar que o usuário pediu para fechar. */
  const [asking, setAsking] = useState<string[]>([]);
  const discard = (path: string) => {
    dropDraft(draftKey(scope, path));
    update((state) => closeFile(state, path));
    void import("./CodeEditor").then((m) => m.disposeModel(modelUri(scope, path)), () => {});
  };
  const closeMany = (paths: string[]) => {
    for (const path of paths) if (!dirty(path)) discard(path);
    setAsking(paths.filter(dirty));
  };
  const close = (path: string) => closeMany([path]);
  const folders = useMemo(() => folderHints(tabs.map((tab) => tab.path)), [tabs]);
  const use = (event: { currentTarget: Element }) => { lastFiles = event.currentTarget; };
  return (
    <section onFocusCapture={use} onPointerDownCapture={use} aria-label={t("editor.title")} data-scope={FILES_SCOPE} className="av-own-zoom bg-bg flex min-h-0 min-w-0 flex-col">
      <Tabs value={current?.path ?? null} activation="manual" className="min-h-0 min-w-0 flex-1"
        onValueChange={(path) => path && update((state) => ({ ...state, active: path }))}>
        <TabsList ref={wheelSideways} aria-label={t("editor.tabs")} className={cx(TAB_BAR_CLASS, "gap-0.5 overflow-x-auto")}>
          {tabs.map((tab, index) => {
            const folder = folders.get(tab.path);
            const name = basename(tab.path);
            const others = tabs.filter((other) => other.path !== tab.path).map((other) => other.path);
            const right = tabs.slice(index + 1).map((other) => other.path);
            const target = {
              ...fileActions(files, tab.path),
              open: () => update((state) => ({ ...state, active: tab.path })),
              close: () => close(tab.path),
              closeOthers: others.length > 0 ? () => closeMany(others) : undefined,
              closeRight: right.length > 0 ? () => closeMany(right) : undefined,
            };
            return (
              <ActionMenu key={tab.path} extra={<ExternalEditor scope={files.scope} />} target={target}>
                <div className={TAB_WRAP_CLASS}>
                  <TabsTab
                    value={tab.path}
                    title={tab.path}
                    {...middleClickClose(() => close(tab.path))}
                    className={cx(TAB_BUTTON_CLASS, "mb-0 h-auto border-0 font-mono font-normal")}
                  >
                    <FileIcon aria-hidden className="size-3.5 shrink-0" />
                    <span className="truncate">{name}{folder && <span className="text-muted-fg"> {folder}</span>}</span>
                    {dirty(tab.path) && <span role="img" aria-label={t("taskFiles.unsaved")} title={t("taskFiles.unsaved")} className="bg-primary rounded-pill size-2 shrink-0" />}
                    {tab.mode === "diff" && <span className="text-muted-fg shrink-0">{t("editor.diffTag")}</span>}
                  </TabsTab>
                  <PlainButton
                    aria-label={t("editor.close", { name: folder ? `${name} ${folder}` : name })}
                    title={t("editor.close", { name })}
                    {...targetAction(target, "close").button}
                    onClick={(e) => {
                      e.stopPropagation();
                      targetAction(target, "close").button.onClick();
                    }}
                    className={TAB_CLOSE_CLASS}
                  >
                    <XIcon aria-hidden className="size-3" />
                  </PlainButton>
                </div>
              </ActionMenu>
            );
          })}
        </TabsList>
        {/* O escopo entra na chave: no editor do centro, o mesmo caminho em outro projeto é outro arquivo. */}
        {current && <OpenFile key={`${scope.kind}:${scope.id}:${current.path}`} files={files} tab={current} />}
      </Tabs>
      <CloseDraftsDialog files={files} paths={asking} onClose={() => setAsking([])} onDiscard={discard} />
    </section>
  );
}

/** Fechar uma aba com alterações por salvar: salvar, descartar ou voltar. */
function CloseDraftsDialog({ files, paths, onClose, onDiscard }: {
  files: FilesContext; paths: string[]; onClose: () => void; onDiscard: (path: string) => void;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const save = useMutation({
    mutationFn: async () => {
      for (const path of paths) {
        try {
          await saveDraft(client, files.scope, path);
        } catch (error) {
          throw isStatus(error, 409) ? new Error(t("taskFiles.conflictClosing", { path })) : error;
        }
        onDiscard(path);
      }
    },
    onSuccess: onClose,
  });
  const close = () => {
    save.reset();
    onClose();
  };
  return (
    <AlertDialog open={paths.length > 0} onOpenChange={(open) => { if (!open) close(); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("taskFiles.closeDraftTitle")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm break-words">
          {t("taskFiles.closeDraftDescription", { paths: paths.join(", ") })}
        </AlertDialogDescription>
        {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
        <div className="flex flex-wrap justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          {/* Com a gravação em curso, descartar não a desfaria: o arquivo iria ao disco assim mesmo. */}
          <Button className="text-failed" disabled={save.isPending} onClick={() => { paths.forEach(onDiscard); close(); }}>{t("taskFiles.discard")}</Button>
          {files.available && (
            <Button className="bg-primary text-primary-fg border-primary" disabled={save.isPending} onClick={() => save.mutate()}>{t("taskFiles.saveShort")}</Button>
          )}
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function OpenFile({ files, tab }: { files: FilesContext; tab: FileTab }) {
  const { t } = useTranslation();
  const { scope, available, update } = files;
  const { path } = tab;
  const editor = useRef<CodeEditorHandle>(null);
  const review = "query" in files.changes ? files.changes.query.data : undefined;
  const change = review?.files.find((file) => file.path === path);
  // Editado pela conversa e fora do diff do git: valem os trechos das edições. De outra pasta, a tarefa nem o lê.
  const edit = change ? undefined : files.edited?.find((file) => file.path === path);
  const outside = edit?.outside ?? isAbsolute(path);
  const store = useWorkspaceStore();
  const key = draftKey(scope, path);
  const draft = useDraft(key);
  const client = useQueryClient();
  // Apagado com uma edição por salvar: ela continua à vista, e salvar cria o arquivo de novo.
  const deleted = change?.change === "deleted" && !draft;
  // Apagado com a aba aberta: não há mais o que ver, só o que saiu.
  const mode = deleted || outside ? "diff" : tab.mode;
  const [ref, seen] = useOnScreen<HTMLDivElement>();
  // O patch inteiro muda com qualquer edição, mesmo com as mesmas contagens de linhas. Sem ele (arquivo fora da lista,
  // que pode ser um ignorado pelo git, ou patch cortado), a mudança só aparece relendo.
  const patched = !!change && !change.truncated;
  const blind = !patched || withoutChanges(files.changes);
  const queryKey = fileKey(scope, path);
  const query = useQuery({
    queryKey, queryFn: () => fileApi.read(scope, path), enabled: available && !deleted && !outside, ...diskRead(seen, blind),
  });
  const richDiff = mode === "diff" && available && !!change && !change.binary;
  const basePath = change?.old_path ?? path;
  const baseKey = [`${scope.kind}-base`, scope.id, basePath];
  const base = useQuery({
    queryKey: baseKey,
    queryFn: () => fileApi.base(scope, basePath),
    enabled: richDiff && change?.change !== "added",
    ...diskRead(seen, blind),
  });
  useRereadOn(change && JSON.stringify([change.change, change.additions, change.deletions, change.patch]), queryKey, baseKey);
  const content = query.data;
  const { editFiles, markdownPreview } = useUserSettings();
  const wantsEdit = useEditing(key) || editFiles;
  const large = !!content?.large && !draft;
  const editable = available && !deleted && !outside && !change?.binary && !large;
  const editing = editable && (wantsEdit || !!draft);
  const gone = !!draft && isStatus(query.error, 404);
  const stale = !!draft && !gone && !!content && content.revision !== draft.revision;
  const panel = useRef<HTMLDivElement>(null);
  const shown = draft?.text ?? content?.text;
  const isMarkdown = /\.(md|markdown)$/i.test(path);
  const markdown = isMarkdown && mode === "view" && !large && !stale && shown !== undefined;
  // Aberto numa linha (uma busca, um stack trace) ou para editar, o que se quer é o código.
  const preview = markdown && (tab.preview ?? (markdownPreview && !tab.goto && !editing));
  const setTab = (change: (file: FileTab) => FileTab) => update((state) => ({
    ...state, files: state.files.map((file) => (file.path === path ? change(file) : file)),
  }));
  const setPreview = (on: boolean) => setTab((file) => ({ ...file, preview: on }));
  const zoom = tab.zoom ?? 100;
  const zoomTo = (steps: number) => setTab(({ zoom: now, ...file }) => {
    const next = steps ? zoomBy(now, steps) : 100;
    return next === 100 ? file : { ...file, zoom: next };
  });
  // Com arquivos abertos em dois lugares, vale o que está sob o mouse ou com o foco.
  const here = ({ wheel }: ActionContext) => {
    if (wheel) return !!panel.current?.contains(wheel.target as Node);
    // O foco nas abas ou nos botões do arquivo também conta. Fora dos arquivos (a paleta), vale o último usado.
    const files = document.activeElement?.closest(`[data-scope="${FILES_SCOPE}"]`) ?? lastFiles;
    return !!files?.contains(panel.current);
  };
  useActionHandler("files.zoomIn", () => zoomTo(1), undefined, undefined, here);
  useActionHandler("files.zoomOut", () => zoomTo(-1), undefined, undefined, here);
  useActionHandler("files.zoomReset", () => zoomTo(0), undefined, undefined, here);
  useWheelShortcuts(panel, { scope: FILES_SCOPE });
  const [confirming, setConfirming] = useState(false);
  const save = useMutation({
    mutationFn: () => saveDraft(client, scope, path, gone),
    // No conflito, a nova leitura mostra as duas versões.
    onError: (error) => { if (isStatus(error, 409)) void query.refetch(); },
  });
  const canSave = editing && !!draft && !stale && !save.isPending;
  useActionHandler("files.save", () => { if (canSave) save.mutate(); }, () => editing, undefined,
    () => !!document.activeElement?.closest(`[data-scope="${FILES_SCOPE}"]`)?.contains(panel.current));
  // O editor não mostra a marca de ordem de bytes; quem a tinha continua com ela.
  const bom = content?.text.startsWith("\uFEFF") ? "\uFEFF" : "";
  const type = (next: string) => {
    if (!content && !draft) return;
    const text = bom + next;
    const saved = content && (!draft || draft.revision === content.revision) ? content.text : undefined;
    // O editor iguala as quebras de linha misturadas ao abrir: isso sozinho não é uma edição.
    const same = saved !== undefined && text.replaceAll("\r\n", "\n") === saved.replaceAll("\r\n", "\n");
    setDraft(key, same ? undefined : { text, revision: draft?.revision ?? content!.revision });
    if (save.isSuccess || save.isError) save.reset();
  };
  const onReference = files.onReference;
  const reference = onReference && (() => {
    const lines = editor.current?.selectedLines();
    onReference(path + (!lines ? "" : lines[0] === lines[1] ? `:${lines[0]}` : `:${lines[0]}-${lines[1]}`));
  });
  const target = files.ask;
  const askAgent = target && (() => {
    const prompt = askPrompt(target.path(path), editor.current?.snippet() ?? null, {
      header: (reference) => t("taskFiles.askHeader", { reference }),
      truncated: (shown, total) => t("taskFiles.askTruncated", { shown, total }),
    });
    runAction("tasks.delegate", { kind: "prefill", prompt, cwd: target.cwd } satisfies DelegatePrefill);
  });
  const setMode = (next: FileTab["mode"]) => update((state) => openFile(state, path, next));
  const label = t(editing && mode === "view" ? "taskFiles.editing" : "taskFiles.editor", { path });

  const fileTarget = { ...fileActions(files, path), open: () => setMode(mode), reference, ask: askAgent };
  const ask = askAgent && { label: t("taskFiles.ask"), run: targetAction(fileTarget, "ask").run };

  let body: ReactNode;
  if (mode === "diff" && edit?.patch) {
    body = (
      <div className="h-full overflow-auto [&>*]:[zoom:var(--av-file-zoom)]">
        <p className="text-muted-fg border-line border-b px-3 py-1.5 text-xs">{t("taskFiles.editedHint")}</p>
        <FilePatch text={edit.patch} />
      </div>
    );
  } else if (mode === "diff" && !change) {
    body = <p className="text-muted-fg p-3 text-sm">{t("taskFiles.noDiff")}</p>;
  } else if (mode === "diff" && change?.binary) {
    body = <p className="p-3 text-sm">{t("review.binary")}</p>;
  } else if (mode === "diff" && change && (!richDiff || base.isError)) {
    // Worktree encerrada (sem arquivo no disco) ou original ilegível: fica o patch do git.
    body = (
      <div className="h-full overflow-auto [&>*]:[zoom:var(--av-file-zoom)]">
        <FilePatch text={change.patch} />
        {change.truncated && <p className="p-2 text-sm">{t("review.truncated")}</p>}
      </div>
    );
  } else if (mode === "diff") {
    const waiting = (change?.change !== "added" && base.isPending) || (!deleted && !content);
    body = waiting ? <Loading error={query.error} /> : (
      <CodeDiff
        ref={editor}
        uri={modelUri(scope, path)}
        label={label}
        zoom={zoom}
        original={base.data ?? ""}
        modified={deleted ? "" : content!.text}
        ask={ask}
      />
    );
  } else if (!available && !content) {
    // Worktree encerrada: a leitura do disco nem roda, e o editor ficaria carregando para sempre.
    body = change ? (
      <div className="h-full overflow-auto [&>*]:[zoom:var(--av-file-zoom)]">
        <FilePatch text={change.patch} />
        {change.truncated && <p className="p-2 text-sm">{t("review.truncated")}</p>}
      </div>
    ) : <p className="text-muted-fg p-3 text-sm">{t("taskFiles.noDiff")}</p>;
  } else if (stale) {
    body = <CodeDiff ref={editor} uri={modelUri(scope, path)} label={label} zoom={zoom} original={content.text} modified={draft.text} ask={ask} />;
  } else {
    body = preview ? (
      <FileMarkdown scope={scope} path={path} text={shown} zoom={zoom} label={t("taskFiles.previewOf", { path })}
        open={(target, line) => update((state) => openFile(state, target, "view", line))} />
    ) : shown === undefined ? <Loading error={query.error} /> : (
      <CodeEditor
        ref={editor}
        uri={modelUri(scope, path)}
        label={label}
        zoom={zoom}
        goto={tab.goto}
        value={shown.replace(/^\uFEFF/, "")}
        file
        light={large}
        onChange={editing ? type : undefined}
        ask={ask}
      />
    );
  }

  return (
    <TabsPanel ref={ref} value={path} className="flex min-h-0 flex-1 flex-col p-0">
      <ActionMenu target={fileTarget} extra={<>
        <ExternalEditor scope={scope} />
      </>}><div className="border-line flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-1.5">
        <p title={path} className="text-muted-fg min-w-0 flex-1 truncate font-mono text-xs">{path}</p>
        {edit && !outside && available && (
          <Button onClick={() => setMode(mode === "diff" ? "view" : "diff")}>{t(mode === "diff" ? "taskFiles.view" : "taskFiles.diff")}</Button>
        )}
        {edit?.elsewhere && (
          <Button onClick={() => openCenterFile(store, edit.elsewhere!.project.id, edit.elsewhere!.path, "view")}>{t("taskFiles.view")}</Button>
        )}
        {save.isSuccess && !draft && <span role="status" className="text-completed text-xs">{t("taskFiles.saved")}</span>}
        {large && mode === "view" && <span className="text-muted-fg text-xs">{t("taskFiles.large")}</span>}
        {zoom !== 100 && (
          <Button aria-label={t("taskFiles.zoomReset", { zoom })} title={t("taskFiles.zoomReset", { zoom })}
            onClick={() => zoomTo(0)}>{zoom}%</Button>
        )}
        {markdown && <Button onClick={() => setPreview(!preview)}>{t(preview ? "taskFiles.source" : "taskFiles.preview")}</Button>}
        {editable && !editing && (
          <Button onClick={() => { setEditing(key, true); setMode("view"); if (isMarkdown) setPreview(false); }}>{t("taskFiles.edit")}</Button>
        )}
        {editing && mode === "view" && (
          <Button disabled={!canSave} title={isApple() ? "⌘S" : "Ctrl+S"} onClick={() => save.mutate()}>{t("taskFiles.saveShort")}</Button>
        )}
        {editing && mode === "view" && (draft
          ? !stale && <Button onClick={() => setConfirming(true)}>{t("taskFiles.discard")}</Button>
          : !editFiles && <Button onClick={() => setEditing(key, false)}>{t("taskFiles.stopEditing")}</Button>)}
        {change && mode === "view" && <Button {...targetAction(fileTarget, "diff").button}>{t("taskFiles.diff")}</Button>}
        {available && mode === "diff" && change && !deleted && !change.binary && (
          <Button {...targetAction(fileTarget, "view").button}>{t("taskFiles.view")}</Button>
        )}
        {reference && <Button {...targetAction(fileTarget, "reference").button}>{t("taskFiles.reference")}</Button>}
        {askAgent && (
          <Button {...targetAction(fileTarget, "ask").button} title={t("taskFiles.askHint", { keys: isApple() ? "⌘⇧A" : "Ctrl+Shift+A" })}>
            <SparklesIcon aria-hidden /> {t("taskFiles.ask")}
          </Button>
        )}
      </div></ActionMenu>
      {/* A nova leitura falhou: o texto abaixo é o da última que deu certo. */}
      {save.isError && !stale && !gone && <p role="alert" className="text-failed border-line shrink-0 border-b px-3 py-1.5 text-sm">{save.error.message}</p>}
      {gone && <p role="alert" className="border-line shrink-0 border-b px-3 py-1.5 text-sm">{t("taskFiles.gone")}</p>}
      {stale && (
        <div role="alert" className="border-line flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-1.5 text-sm">
          <p className="min-w-60 flex-1">{t("taskFiles.conflict")}</p>
          <Button onClick={() => setDraft(key, undefined)}>{t("taskFiles.useDisk")}</Button>
          <Button onClick={() => setDraft(key, { ...draft, revision: content.revision })}>{t("taskFiles.keepEdit")}</Button>
        </div>
      )}
      {available && !deleted && !gone && content && query.isError && (
        <p role="alert" className="text-failed border-line shrink-0 border-b px-3 py-1.5 text-sm">{query.error.message}</p>
      )}
      <div ref={panel} className="relative min-h-0 flex-1" style={{ "--av-file-zoom": zoom / 100 } as CSSProperties}>
        <Suspense fallback={<Loading />}>{body}</Suspense>
      </div>
      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">{t("taskFiles.discardTitle")}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm break-words">{t("taskFiles.discardDescription", { path })}</AlertDialogDescription>
          <div className="flex flex-wrap justify-end gap-2">
            <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
            <Button className="text-failed" onClick={() => { dropDraft(key); setConfirming(false); }}>{t("taskFiles.discard")}</Button>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </TabsPanel>
  );
}

function Loading({ error }: { error?: Error | null }) {
  const { t } = useTranslation();
  if (error) return <p role="alert" className="text-failed p-3 text-sm">{error.message}</p>;
  return <p role="status" className="av-shimmer text-muted-fg p-3 text-sm">{t("taskFiles.loading")}</p>;
}

function FileTree({ active, selected, onSelect, files }: {
  files: FilesContext;
  active: boolean;
  selected?: string;
  onSelect: (path: string) => void;
}) {
  const { t } = useTranslation();
  const { scope } = files;
  const [expanded, setExpanded] = useState<string[]>([]);
  const [ref, seen] = useOnScreen<HTMLDivElement>();
  const paths = ["", ...expanded];
  const dirs = useQueries({
    queries: paths.map((path) => ({
      queryKey: ["task-files", scope.id, path],
      queryFn: () => api.taskFiles(scope.id, path),
      enabled: active,
      ...diskRead(seen, withoutChanges(files.changes)),
    })),
  });
  // Só o que entra, sai ou muda de nome altera a árvore.
  const review = "query" in files.changes ? files.changes.query.data : undefined;
  const moved = review?.files.filter((file) => file.change !== "modified").map((file) => [file.change, file.path, file.old_path]);
  useRereadOn(JSON.stringify(moved ?? []), ["task-files", scope.id]);
  const listings = new Map(paths.map((path, index) => [path, dirs[index].data]));
  // Uma pasta expandida que foi apagada falha na nova leitura, mas já saiu da listagem de quem a continha.
  const listed = (path: string) => {
    if (!path) return true;
    const cut = path.lastIndexOf("/", path.length - 2) + 1;
    return !!listings.get(path.slice(0, cut))?.entries.some((entry) => entry.directory && entry.name === path.slice(cut, -1));
  };
  const error = dirs.find((dir, index) => dir.isError && listed(paths[index]))?.error;
  return (
    <div ref={ref}>
      {active && dirs.some((dir) => dir.isPending) && <p role="status" className="av-shimmer">{t("taskFiles.loading")}</p>}
      {error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
      {dirs.some((dir) => dir.data?.truncated) && <p className="text-muted-fg text-sm">{t("taskFiles.limited")}</p>}
      <Tree
        aria-label={t("taskFiles.all")}
        value={selected ?? null}
        onValueChange={(value) => { if (value && !value.endsWith("/")) onSelect(value); }}
        onAction={(value) => { if (!value.endsWith("/")) onSelect(value); }}
        activation="manual"
        expandOnPress
        expanded={expanded}
        onExpandedChange={setExpanded}
      >
        <FileTreeItems parent="" listings={listings} files={files} open={onSelect} />
      </Tree>
    </div>
  );
}

function FileTreeItems({ parent, listings, ...actions }: {
  files: FilesContext;
  open: (path: string) => void;
  parent: string;
  listings: Map<string, TaskFileListing | undefined>;
}) {
  return listings.get(parent)?.entries.map(({ name, directory }) => {
    const path = parent + name + (directory ? "/" : "");
    const item = (
      <TreeItem key={path} value={path}>
        <TreeItemLabel title={name} className="min-w-0">
          {directory ? (
            <>
              {/* Fechada, o tema gira a seta para o lado. */}
              <TreeItemIndicator><ChevronDownIcon aria-hidden /></TreeItemIndicator>
              <FolderIcon aria-hidden />
            </>
          ) : <FileIcon aria-hidden />}
          <span className="truncate font-mono text-xs">{name}</span>
        </TreeItemLabel>
        {directory && <TreeGroup><FileTreeItems parent={path} listings={listings} {...actions} /></TreeGroup>}
      </TreeItem>
    );
    // O conteúdo do menu fica fora do TreeItem para o clique não selecionar também o arquivo.
    if (directory) return item;
    return <ActionMenu key={path} extra={<ExternalEditor scope={actions.files.scope} />} target={{
      ...fileActions(actions.files, path),
      open: () => actions.open(path),
    }}>{item}</ActionMenu>;
  });
}
