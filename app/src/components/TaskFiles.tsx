import { targetAction } from "@/lib/context-menus/registry";
import { MenuItem } from "@ui-sdk/react/menu";
import { useOpenInEditor } from "./OpenInEditor";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { useMutation, useQueries, useQuery, useQueryClient, type UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ChevronRightIcon, FileIcon, FolderIcon, SparklesIcon, XIcon } from "lucide-react";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Resizable, ResizableHandle, ResizablePanel } from "@ui-sdk/react/resizable";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { Tree, TreeGroup, TreeItem, TreeItemIndicator, TreeItemLabel } from "@ui-sdk/react/tree";
import { api, ApiError, type Project, type Task, type TaskFile, type TaskFileListing, type TaskReview } from "@/api";
import { useElementAtLeast } from "@/hooks/use-element-width";
import { cx } from "@/lib/cx";
import { askPrompt, projectRelative, type DelegatePrefill } from "@/lib/ask-agent";
import { isApple } from "@/lib/keymap";
import { runAction } from "@/lib/actions";
import { keys, useProjectChanges, useProjects, useTaskReview } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { layoutStorage } from "@/lib/layout";
import { useUserSettings } from "@/lib/settings-context";
import {
  closeFile, openFile, projectWorkspaceKey, useDraftVolatile, useProjectWorkspace, useTaskWorkspace,
  type FileTab, type Workspace, type WorkspaceUpdate,
} from "@/lib/task-workspace";
import type { CodeEditorHandle } from "./CodeEditor";
import { FilePatch } from "./FilePatch";
import { joinPath, samePath } from "@/lib/paths";
import { defineControl } from "@/lib/control-actions";

const editorAction = defineControl("taskFiles.editor", "contextMenu.editor");
const closeAction = defineControl("taskFiles.close", "taskFiles.close");
const discardAction = defineControl("taskFiles.discard", "taskFiles.discard");
const saveAction = defineControl("taskFiles.save", "taskFiles.save");
const useDiskAction = defineControl("taskFiles.useDisk", "taskFiles.useDisk");
const keepEditAction = defineControl("taskFiles.keepEdit", "taskFiles.keepEdit");


// O Monaco só é baixado quando o primeiro arquivo abre.
const CodeEditor = lazy(() => import("./CodeEditor").then((m) => ({ default: m.CodeEditor })));
const CodeDiff = lazy(() => import("./CodeEditor").then((m) => ({ default: m.CodeDiff })));

/** De onde vêm os arquivos: a pasta (ou worktree) de uma tarefa ou a pasta de um projeto. */
export type FileScope = { kind: "task" | "project"; id: string };

const fileApi = {
  list: (scope: FileScope, path: string) =>
    scope.kind === "task" ? api.taskFiles(scope.id, path) : api.projectFiles(scope.id, path),
  read: (scope: FileScope, path: string) =>
    scope.kind === "task" ? api.taskFile(scope.id, path) : api.projectFile(scope.id, path),
  save: (scope: FileScope, path: string, file: TaskFile) =>
    scope.kind === "task" ? api.saveTaskFile(scope.id, path, file) : api.saveProjectFile(scope.id, path, file),
  base: (scope: FileScope, path: string) =>
    scope.kind === "task" ? api.taskFileBase(scope.id, path) : api.projectFileBase(scope.id, path),
};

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

/** Tudo o que o painel de arquivos e o editor precisam saber de uma tarefa ou de um projeto. */
export interface FilesContext {
  scope: FileScope;
  /** Chave do workspace (abas e rascunhos) no armazenamento. */
  workspaceKey: string;
  subtitle: string;
  subtitleTitle: string;
  changedLabel: string;
  changes: Changes;
  editable: boolean;
  workspace: Workspace;
  update: WorkspaceUpdate;
  /** Sem ele (sessões locais, que não têm composer) o botão de referenciar some. */
  onReference?: (text: string) => void;
  /** "Pedir ao agent": pasta que escolhe o projeto no Delegar e o caminho relativo a ele. */
  ask?: { cwd: string; path: (path: string) => string };
}

export function useTaskFiles(task: Task, onReference: (text: string) => void): FilesContext {
  const { t } = useTranslation();
  const worktree = task.worktree;
  const { workspace, update } = useTaskWorkspace(task);
  const { data: projects = [] } = useProjects();
  const projectPath = projectOf(task.cwd, projects)?.path;
  const used = workspace.filesOpen || workspace.files.length > 0;
  const review = useTaskReview(
    task.id, used && worktree != null && worktree.state !== "discarded", 0, worktree?.state === "active" ? 4000 : false,
  );
  return {
    scope: { kind: "task", id: task.id },
    workspaceKey: task.id,
    subtitle: worktree?.branch ?? task.cwd,
    subtitleTitle: worktree?.path ?? task.cwd,
    changedLabel: t("taskFiles.changed"),
    changes: (!worktree || worktree.state === "discarded")
      ? { unavailable: t(worktree ? "taskFiles.closed" : "taskFiles.shared") }
      : { query: review, empty: t("taskFiles.none") },
    editable: worktree == null || worktree.state === "active",
    workspace,
    update,
    // Pela regra de caminhos (`lib/paths.ts`): no Windows o separador é `\\` e a comparação ignora maiúsculas e a barra do fim.
    onReference: (path) => onReference(worktree && !samePath(worktree.dir, worktree.path) ? joinPath(worktree.path, path) : path),
    // Com worktree os caminhos partem da raiz dela, que corresponde ao repositório do projeto.
    ask: { cwd: task.cwd, path: (path) => projectRelative(path, worktree?.repo ?? task.cwd, projectPath) },
  };
}

/** Arquivos do projeto de uma sessão local: mudanças desde o HEAD e a pasta inteira. */
export function useProjectFiles(project: Project | undefined): FilesContext {
  const { t } = useTranslation();
  const { workspace, update } = useProjectWorkspace(project?.id ?? "");
  const used = !!project && (workspace.filesOpen || workspace.files.length > 0);
  const changes = useProjectChanges(project?.id ?? "", used);
  return {
    scope: { kind: "project", id: project?.id ?? "" },
    workspaceKey: projectWorkspaceKey(project?.id ?? ""),
    subtitle: project?.path ?? "",
    subtitleTitle: project?.path ?? "",
    changedLabel: t("projectFiles.changed"),
    changes: changes.data === null
      ? { unavailable: t("projectFiles.noGit") }
      : { query: changes, empty: t("projectFiles.none") },
    editable: true,
    workspace,
    update,
    ask: project && { cwd: project.path, path: (path) => path },
  };
}

function fileActions(files: FilesContext, path: string) {
  const change = "query" in files.changes && files.changes.query.data?.files.find((file) => file.path === path);
  const select = (mode: FileTab["mode"]) => files.update((state) => openFile(state, path, mode));
  return {
    kind: "file" as const, scope: files.scope, path, copy: copyText, ask: askAbout(files, path),
    reference: files.onReference && (() => files.onReference?.(path)),
    edit: files.editable && (!change || (!change.binary && change.change !== "deleted")) ? () => select("edit") : undefined,
    diff: change ? () => select("diff") : undefined,
  };
}

function ExternalEditor({ scope }: { scope: FileScope }) {
  const { t } = useTranslation();
  const open = useOpenInEditor(scope.kind === "task" ? { task: scope.id } : { project: scope.id });
  return <MenuItem {...editorAction.item(() => void open())}>{t("contextMenu.editor")}</MenuItem>;
}

function askAbout(files: FilesContext, path: string) {
  const target = files.ask;
  if (!target) return;
  return () => runAction("tasks.delegate", {
    kind: "prefill", cwd: target.cwd, prompt: "@" + target.path(path) + " ",
  } satisfies DelegatePrefill);
}

/** Painel lateral: o que mudou e a árvore da pasta. Escolher um arquivo abre uma aba no editor. */
export function FilesPanel({ files, onClose }: { files: FilesContext; onClose: () => void }) {
  const { t } = useTranslation();
  const { changes, workspace: { filesOpen, tab, active }, update } = files;
  const review = "query" in changes ? changes.query : null;
  const open = (path: string, mode: FileTab["mode"]) => update((state) => openFile(state, path, mode));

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
        <Button aria-label={t("taskFiles.close")} {...closeAction.button(onClose)}><XIcon aria-hidden /></Button>
      </header>
      <Tabs
        value={tab}
        onValueChange={(value) => { if (value) update((state) => ({ ...state, tab: value })); }}
        className="flex min-h-0 flex-1 flex-col px-3 py-2"
      >
        <TabsList aria-label={t("taskFiles.scope")} className="mb-2 shrink-0">
          <TabsTab value="changed">{files.changedLabel}</TabsTab>
          <TabsTab value="all">{t("taskFiles.all")}</TabsTab>
        </TabsList>
        <TabsPanel value="changed" className="min-h-0 flex-1 overflow-auto">
          {!review ? (
            <p className="text-muted-fg text-sm">{"unavailable" in changes && changes.unavailable}</p>
          ) : (
            <>
              {review.isPending && <p role="status" className="av-shimmer">{t("review.loading")}</p>}
              {review.isError && <p role="alert" className="text-failed text-sm">{review.error.message}</p>}
              {review.data?.files.length === 0 && <p className="text-muted-fg text-sm">{"empty" in changes && changes.empty}</p>}
              <ul>
                {review.data?.files.map((file) => {
                  const target = {
                    ...fileActions(files, file.path),
                    open: () => open(file.path, file.change === "added" && files.editable ? "edit" : "diff"),
                  };
                  return (
                  <li key={file.path}>
                    <ActionMenu extra={<ExternalEditor scope={files.scope} />} target={target}>
                      <Button
                        aria-pressed={active === file.path}
                        // Arquivo novo não tem com o que comparar: abre direto para editar (se a worktree ainda dá
                        // para editar; encerrada, o arquivo não está no disco e fica o patch).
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
        </TabsPanel>
        <TabsPanel value="all" keepMounted className="min-h-0 flex-1 overflow-auto">
          {files.editable ? (
            <FileTree
              files={files}
              active={filesOpen && tab === "all"}
              selected={active ?? undefined}
              onSelect={(path) => open(path, "edit")}
            />
          ) : <p className="text-muted-fg text-sm">{t("taskFiles.closed")}</p>}
        </TabsPanel>
      </Tabs>
    </aside>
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

function OpenFiles({ files }: { files: FilesContext }) {
  const { t } = useTranslation();
  const { scope, workspace: { files: tabs, active, drafts }, update } = files;
  const current = tabs.find((tab) => tab.path === active) ?? tabs[0];
  const [confirm, setConfirm] = useState<string | null>(null);
  const discard = (path: string) => {
    update((state) => closeFile(state, path));
    void import("./CodeEditor").then((m) => m.disposeModel(modelUri(scope, path)), () => {});
  };
  // Fechar a aba descarta o rascunho: com edição pendente, pergunta antes.
  const close = (path: string) => (Object.hasOwn(drafts, path) ? setConfirm(path) : discard(path));
  return (
    <section aria-label={t("editor.title")} className="bg-bg flex min-h-0 min-w-0 flex-col">
      <div role="tablist" aria-label={t("editor.tabs")} className="border-line flex shrink-0 overflow-x-auto border-b">
        {tabs.map((tab) => {
          const name = tab.path.slice(tab.path.lastIndexOf("/") + 1);
          const selected = tab.path === current?.path;
          const target = {
            ...fileActions(files, tab.path),
            open: () => update((state) => ({ ...state, active: tab.path })),
            close: () => close(tab.path),
          };
          return (
            <ActionMenu key={tab.path} extra={<ExternalEditor scope={files.scope} />} target={target}>
              <div
                className={cx(
                  "border-line flex shrink-0 items-center border-e",
                  selected ? "text-fg shadow-[inset_0_-2px_0_var(--color-primary)]" : "bg-muted/50 text-muted-fg",
                )}
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  title={tab.path}
                  {...targetAction(target, "open").button}
                  onAuxClick={(event) => { if (event.button === 1) close(tab.path); }}
                  className="flex items-center gap-1.5 py-1.5 ps-3 pe-1 font-mono text-xs"
                >
                  <FileIcon aria-hidden className="size-3.5" />
                  {name}
                  {tab.mode === "diff" && <span className="text-muted-fg">{t("editor.diffTag")}</span>}
                  {Object.hasOwn(drafts, tab.path) && <DraftMark workspaceKey={files.workspaceKey} path={tab.path} />}
                </button>
                <button
                  type="button"
                  aria-label={t("editor.close", { name })}
                  title={t("editor.close", { name })}
                  {...targetAction(target, "close").button}
                  className="hover:bg-muted me-1 rounded p-0.5 opacity-60 hover:opacity-100"
                >
                  <XIcon aria-hidden className="size-3.5" />
                </button>
              </div>
            </ActionMenu>
          );
        })}
      </div>
      {current && <OpenFile key={current.path} files={files} tab={current} />}
      <CloseDraftDialog
        files={files}
        path={confirm}
        onClose={() => setConfirm(null)}
        onDiscard={(path) => {
          setConfirm(null);
          discard(path);
        }}
      />
    </section>
  );
}

/** Rascunho não salvo; o anel indica que ele não coube no armazenamento e some se o app fechar. */
function DraftMark({ workspaceKey, path }: { workspaceKey: string; path: string }) {
  const { t } = useTranslation();
  const volatile = useDraftVolatile(workspaceKey, path);
  return <span title={t(volatile ? "taskFiles.unsavedVolatile" : "taskFiles.unsaved")}>{volatile ? "○" : "●"}</span>;
}

function CloseDraftDialog({ files, path, onClose, onDiscard }: {
  files: FilesContext;
  path: string | null;
  onClose: () => void;
  onDiscard: (path: string) => void;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const draft = path ? files.workspace.drafts[path] : undefined;
  const save = async () => {
    if (!path || !draft) return;
    setSaving(true);
    setError(null);
    try {
      const saved = await fileApi.save(files.scope, path, draft);
      client.setQueryData([`${files.scope.kind}-file`, files.scope.id, path], saved);
      void client.invalidateQueries({
        queryKey: files.scope.kind === "task" ? keys.review(files.scope.id) : keys.changes(files.scope.id),
      });
      onDiscard(path);
    } catch (e) {
      setError(e instanceof ApiError && e.status === 409 ? t("taskFiles.conflict") : e instanceof Error ? e.message : "");
    } finally {
      setSaving(false);
    }
  };
  return (
    <AlertDialog open={path !== null} onOpenChange={(open) => {
      if (!open) {
        setError(null);
        onClose();
      }
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("taskFiles.closeDraftTitle")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          {t("taskFiles.closeDraftDescription", { path: path ?? "" })}
        </AlertDialogDescription>
        {error !== null && <p role="alert" className="text-failed text-sm">{error || t("taskFiles.saveFailed")}</p>}
        <div className="flex flex-wrap justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <Button className="text-failed" {...discardAction.button(() => path && onDiscard(path))}>{t("taskFiles.discard")}</Button>
          {files.editable && (
            <Button className="bg-primary text-primary-fg border-primary" {...saveAction.button(() => void save(), { disabled: saving })}>
              {t("taskFiles.save")}
            </Button>
          )}
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function OpenFile({ files, tab }: { files: FilesContext; tab: FileTab }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const { scope, editable, update, workspace: { drafts } } = files;
  const { path, mode } = tab;
  const editor = useRef<CodeEditorHandle>(null);
  const review = "query" in files.changes ? files.changes.query.data : undefined;
  const change = review?.files.find((file) => file.path === path);
  const deleted = change?.change === "deleted";
  const draft = Object.hasOwn(drafts, path) ? drafts[path] : undefined;
  const queryKey = [`${scope.kind}-file`, scope.id, path];
  const [disk, setDisk] = useState<TaskFile>();
  const [compareError, setCompareError] = useState<string>();
  const query = useQuery({
    queryKey, queryFn: () => fileApi.read(scope, path), enabled: editable && !deleted, retry: false,
  });
  const richDiff = mode === "diff" && editable && !!change && !change.binary;
  const basePath = change?.old_path ?? path;
  const base = useQuery({
    queryKey: [`${scope.kind}-base`, scope.id, basePath],
    queryFn: () => fileApi.base(scope, basePath),
    enabled: richDiff && change?.change !== "added",
    retry: false,
  });
  const setDraft = (next?: TaskFile) => update((state) => {
    const drafts = { ...state.drafts };
    if (next) return { ...state, drafts: { ...drafts, [path]: next } };
    delete drafts[path];
    return { ...state, drafts };
  });
  const save = useMutation({
    mutationFn: (file: TaskFile) => fileApi.save(scope, path, file),
    onSuccess: (file) => {
      client.setQueryData(queryKey, file);
      setDraft();
      setDisk(undefined);
      void client.invalidateQueries({ queryKey: scope.kind === "task" ? keys.review(scope.id) : keys.changes(scope.id) });
    },
    onError: (error) => {
      if (error instanceof ApiError && error.status === 409) {
        void fileApi.read(scope, path).then(setDisk, (err: Error) => setCompareError(err.message));
      }
    },
  });
  const content = draft ?? query.data;
  // Rascunho de antes (restaurado ou anterior a uma mudança no disco) sobre outra versão do arquivo:
  // mostra o que está no disco, como no conflito ao salvar, em vez de gravar por cima sem aviso.
  const stale = !!draft && !!query.data && draft.revision !== query.data.revision;
  useEffect(() => {
    if (stale && !disk && query.data) setDisk(query.data);
  }, [stale, disk, query.data]);
  const submit = () => {
    if (draft && !save.isPending && !disk) {
      setCompareError(undefined);
      save.mutate(draft);
    }
  };
  const onChange = (text: string) => {
    if (!content) return;
    if (text === query.data?.text && content.revision === query.data.revision) {
      if (draft) setDraft();
    } else if (text !== content.text) {
      setDraft({ revision: content.revision, text });
    }
  };
  const acceptDisk = (keepEdit: boolean) => {
    if (!disk) return;
    client.setQueryData(queryKey, disk);
    setDraft(keepEdit && draft ? { ...draft, revision: disk.revision } : undefined);
    setDisk(undefined);
    save.reset();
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
  const label = t("taskFiles.editor", { path });
  const readOnly = !editable || save.isPending || deleted;

  const fileTarget = { ...fileActions(files, path), open: () => setMode(mode), reference, ask: askAgent };
  const ask = askAgent && { label: t("taskFiles.ask"), run: targetAction(fileTarget, "ask").run };
  const saveFile = saveAction.bind(submit, {
    disabled: readOnly || !draft || !!disk || stale,
    confirm: t("taskFiles.saveConfirm", { path }),
  });

  let body: ReactNode;
  if (mode === "diff" && !change) {
    body = <p className="text-muted-fg p-3 text-sm">{t("taskFiles.noDiff")}</p>;
  } else if (mode === "diff" && change?.binary) {
    body = <p className="p-3 text-sm">{t("review.binary")}</p>;
  } else if (mode === "diff" && change && (!richDiff || base.isError)) {
    // Worktree encerrada (sem arquivo no disco) ou original ilegível: fica o patch do git.
    body = (
      <div className="h-full overflow-auto">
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
        original={base.data ?? ""}
        modified={deleted ? "" : content!.text}
        readOnly={readOnly}
        onChange={onChange}
        onSave={saveFile.run}
        ask={ask}
      />
    );
  } else if (!editable && !content) {
    // Worktree encerrada: a leitura do disco nem roda, e o editor ficaria carregando para sempre.
    body = change ? (
      <div className="h-full overflow-auto">
        <FilePatch text={change.patch} />
        {change.truncated && <p className="p-2 text-sm">{t("review.truncated")}</p>}
      </div>
    ) : <p className="text-muted-fg p-3 text-sm">{t("taskFiles.noDiff")}</p>;
  } else {
    body = !content ? <Loading error={query.error} /> : (
      <CodeEditor
        ref={editor}
        uri={modelUri(scope, path)}
        label={label}
        goto={tab.goto}
        value={content.text}
        readOnly={readOnly}
        onChange={onChange}
        onSave={saveFile.run}
        ask={ask}
      />
    );
  }

  return (
    <div role="tabpanel" aria-label={path} className="flex min-h-0 flex-1 flex-col">
      <ActionMenu target={fileTarget} extra={<>
        <ExternalEditor scope={scope} />
        {editable && !deleted && <MenuItem {...saveFile.item}>{t("taskFiles.save")}</MenuItem>}
      </>}><div className="border-line flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-1.5">
        <p title={path} className="text-muted-fg min-w-0 flex-1 truncate font-mono text-xs">{path}</p>
        {save.isSuccess && !draft && <span role="status" className="text-completed text-xs">{t("taskFiles.saved")}</span>}
        {change && mode === "edit" && <Button {...targetAction(fileTarget, "diff").button}>{t("taskFiles.diff")}</Button>}
        {editable && mode === "diff" && change && !deleted && !change.binary && (
          <Button {...targetAction(fileTarget, "edit").button}>{t("taskFiles.edit")}</Button>
        )}
        {reference && <Button {...targetAction(fileTarget, "reference").button}>{t("taskFiles.reference")}</Button>}
        {askAgent && (
          <Button {...targetAction(fileTarget, "ask").button} title={t("taskFiles.askHint", { keys: isApple() ? "⌘⇧A" : "Ctrl+Shift+A" })}>
            <SparklesIcon aria-hidden /> {t("taskFiles.ask")}
          </Button>
        )}
        {editable && !deleted && (
          <Button
            {...saveFile.button}
          >{t("taskFiles.save")}</Button>
        )}
      </div></ActionMenu>
      {save.isError && (
        <p role="alert" className="text-failed px-3 py-1 text-sm">
          {save.error instanceof ApiError && save.error.status === 409 ? t("taskFiles.conflict") : save.error.message}
          {compareError && ` ${compareError}`}
        </p>
      )}
      {disk && (
        <section aria-label={t("taskFiles.onDisk")} className="border-line mx-3 my-1 rounded border p-2">
          <h3 className="text-sm font-medium">{t("taskFiles.onDisk")}</h3>
          <pre className="my-2 max-h-40 overflow-auto font-mono text-xs">{disk.text}</pre>
          <div className="flex flex-wrap gap-2">
            <Button {...useDiskAction.button(() => acceptDisk(false))}>{t("taskFiles.useDisk")}</Button>
            <Button {...keepEditAction.button(() => acceptDisk(true))}>{t("taskFiles.keepEdit")}</Button>
          </div>
        </section>
      )}
      <div className="relative min-h-0 flex-1">
        <Suspense fallback={<Loading />}>{body}</Suspense>
      </div>
    </div>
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
  const paths = ["", ...expanded];
  const dirs = useQueries({
    queries: paths.map((path) => ({
      queryKey: [`${scope.kind}-files`, scope.id, path],
      queryFn: () => fileApi.list(scope, path),
      enabled: active,
      retry: false,
    })),
  });
  const listings = new Map(paths.map((path, index) => [path, dirs[index].data]));
  const error = dirs.find((dir) => dir.isError)?.error;
  return (
    <>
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
    </>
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
              <TreeItemIndicator><ChevronRightIcon aria-hidden /></TreeItemIndicator>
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
