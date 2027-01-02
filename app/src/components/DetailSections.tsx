// As seções que os painéis de detalhes do chat, da tarefa e da sessão local têm em comum: o git da pasta, o
// contexto usado e os arquivos que a conversa mudou. Cada painel junta as dele em volta destas.
import { useUserSettings } from "@/lib/settings-context";
import { Link, useNavigate } from "@tanstack/react-router";
import { useWorkspaceStore, openCenterFile, openWorkspaceFile, type FileMode } from "@/lib/task-workspace";
import { CopyButton } from "./CopyButton";
import { isWindowsPath, relativeTo, joinPath } from "@/lib/paths";
import { useDetailOpen } from "./DetailGroup";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Meter, MeterIndicator, MeterLabel, MeterTrack, MeterValue } from "@ui-sdk/react/meter";
import { ChevronRightIcon, FileDiffIcon, EyeIcon, TriangleAlertIcon } from "lucide-react";
import { AGENT_LABEL, type FileDiff, type GitInfo, type Project, type Task, type TaskWorktree } from "@/api";
import { conversationRoute } from "@/lib/chats";
import { isStartUnknown, useProjectChanges, useProjectGit, useProjects, useTask, useTaskReview } from "@/lib/daemon";
import { runAction } from "@/lib/actions";
import { contextCeiling, contextFill, limitOrigin, type ContextLevel } from "@/lib/compaction";
import { CONTEXT_TONE } from "@/lib/context-tone";
import { compactCount, count } from "@/lib/format";
import { worktreeDelivery } from "@/lib/worktree-delivery";
import { cx } from "@/lib/cx";
import { useLedChanges, type LedOrchestration } from "@/lib/led-orchestrations";
import { projectOf } from "@/lib/projects";
import { changePath, conversationChanges, type FileChange } from "@/lib/work-summary";
import { ChangeRoots, ChangedFilesList, ChangedFilesTotals } from "./ChangedFiles";
import { FileLineCounts } from "./FileLineCounts";
import { Meta } from "./DetailMeta";
import { PlainButton } from "@/components/PlainButton";

const NO_LED: LedOrchestration[] = [];

/** O projeto da pasta e o git dela. O git só vale quando a conversa roda na pasta do projeto; numa worktree, o branch é o dela. */
export function useFolderGit(cwd: string | null, worktree: TaskWorktree | null = null): { project?: Project; git: GitInfo | null } {
  const projects = useProjects().data ?? [];
  const project = cwd ? projectOf(cwd, projects) : undefined;
  const git = useProjectGit(!worktree && project?.path === cwd ? project.id : undefined).data ?? null;
  return { project, git };
}

export function BranchMeta({ worktree, git }: { worktree: TaskWorktree | null; git: { branch?: string | null } | null }) {
  const { t } = useTranslation();
  const branch = worktree?.branch ?? git?.branch;
  if (!branch) return null;
  const delivery = worktreeDelivery(worktree, t);
  const value = worktree ? t(`task.worktree.${worktree.state}`, { branch }) : branch;
  return (
    <>
      <Meta label={t(worktree ? "task.worktree" : "chat.branch")} value={value} mono wide copy={{ text: branch, label: t("chat.copyBranch") }} />
      {delivery && <Meta label={delivery.label} value={delivery.text} wide wrap />}
      {worktree?.cleanup_pending && <Meta label={t("task.worktree.cleanup")} value={t("task.worktree.cleanupPending")} wide wrap />}
    </>
  );
}

/**
 * O contexto ocupado, até o limite de compactação ou, sem ele, até a janela do modelo. `onLeave`: ao abrir as Configurações. `rest`: os
 * tokens que não são mensagens; com eles, a barra separa as duas partes.
 */
export function ContextMeter({ task, rest, onLeave }: { task: Pick<Task, "agent" | "context">; rest?: number; onLeave?: () => void }) {
  const { context } = task;
  const { t } = useTranslation();
  const { detailMeter } = useUserSettings();
  if (!context) return <p className="text-muted-fg text-xs">{t("chat.noContext")}</p>;
  const ceiling = contextCeiling(context);
  const fill = contextFill(context);
  const key = ceiling ? "chat.contextValue" : "chat.contextUsed";
  const exact = t(key, { used: count(context.used), window: count(ceiling ?? 0) });
  const compact = t(key, { used: compactCount(context.used), window: compactCount(ceiling ?? 0) });
  const values = exact === compact ? exact : <><span aria-hidden>{compact}</span><span className="sr-only">{exact}</span></>;
  if (!fill || !detailMeter) return (
    <div>
      {fill && <ContextWarning task={task} level={fill.level} />}
      <p className="text-sm tabular-nums" title={exact}>{values}</p>
      {!ceiling && <p className="text-muted-fg text-xs">{t("details.limit")}</p>}
      <CompactionNote task={task} onLeave={onLeave} />
    </div>
  );
  const tone = CONTEXT_TONE[fill.level];
  const messages = rest == null ? null : (Math.max(0, context.used - rest) / context.used) * 100;
  return (
    <div className="flex flex-col gap-1">
      <ContextWarning task={task} level={fill.level} />
      <Meter value={Math.min(100, (context.used / ceiling!) * 100)} className="flex flex-col gap-1 text-xs">
        <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
          <MeterLabel className="text-fg font-medium">{t("chat.context")}</MeterLabel>
          <span className="text-muted-fg ms-auto inline-flex items-baseline gap-2 whitespace-nowrap tabular-nums" title={exact}>
            {values}
            <MeterValue className={cx("font-medium", fill.level === "ok" ? "text-fg" : tone.text)} />
          </span>
        </div>
        <MeterTrack className="bg-muted h-1.5 overflow-hidden rounded-pill">
          <MeterIndicator className={cx("flex h-full gap-px rounded-pill transition-[width]", messages == null ? tone.bar : "bg-transparent")}>
            {messages != null && <>
              <span data-part="messages" className={tone.bar} style={{ width: `${messages}%` }} />
              <span data-part="rest" className={cx("min-w-0 flex-1", tone.rest)} />
            </>}
          </MeterIndicator>
        </MeterTrack>
      </Meter>
      <CompactionNote task={task} onLeave={onLeave} />
    </div>
  );
}

/** O aviso escrito de que o contexto está acabando: a cor sozinha não diz o que vai acontecer. */
function ContextWarning({ task, level }: { task: Pick<Task, "agent" | "context">; level: ContextLevel }) {
  const { t } = useTranslation();
  if (level === "ok") return null;
  const kind = task.context?.limit ? "limit" : "window";
  return (
    <p className={cx("mb-1 flex gap-2 text-xs", CONTEXT_TONE[level].text)}>
      <TriangleAlertIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      {t(`task.context.${level}.${kind}`, { agent: AGENT_LABEL[task.agent] })}
    </p>
  );
}

/** Onde a CLI compacta, com o caminho para mudar; a dica diz de onde veio o valor. Sem um limite conhecido, a conta vai até a janela. */
function CompactionNote({ task, onLeave }: { task: Pick<Task, "agent" | "context">; onLeave?: () => void }) {
  const { t } = useTranslation();
  const origin = limitOrigin(task);
  if (!origin) return task.context?.window ? <p className="text-muted-fg text-xs">{t("task.context.untilWindow")}</p> : null;
  const tokens = compactCount(origin.tokens);
  return (
    <p className="text-muted-fg flex items-baseline justify-between gap-2 text-xs">
      <span title={origin.agent ? t("compaction.noteInherited", { tokens, agent: AGENT_LABEL[origin.agent] }) : t("compaction.noteOwn", { tokens })}>
        {t("task.context.compactsAt", { tokens })}
      </span>
      <PlainButton className="text-fg shrink-0 underline-offset-2 hover:underline"
        onClick={() => { onLeave?.(); runAction("app.settings", { field: "compaction", agent: task.agent, solo: true }); }}>
        {t("compaction.change")}
      </PlainButton>
    </p>
  );
}

/**
 * Os arquivos que a conversa mudou, contados pelo que o agent mandou às ferramentas (ou, sem nenhuma edição
 * registrada, pelo diff da worktree), e o estado do git da pasta.
 */
export function ChangesSection({ messages, git, projectId, projectRoot, cwd, taskId, led = NO_LED, worktree, roots }: {
  messages: ReadonlyArray<UIMessage>;
  git: GitInfo | null;
  projectId?: string;
  projectRoot?: string;
  cwd: string | null;
  taskId?: string;
  /** As orquestrações que a conversa iniciou: o que elas mudaram aparece aqui, separado do que é dela. */
  led?: LedOrchestration[];
  worktree?: TaskWorktree | null;
  /** As pastas conhecidas da conversa, para os caminhos relativos (`ChangedFilesList`). */
  roots: ReadonlyArray<string | null | undefined>;
}) {
  const { t } = useTranslation();
  const changes = useMemo(() => conversationChanges(messages), [messages]);
  const state = useDetailOpen("changes", false);
  const { detailExpand } = useUserSettings();
  const last = useRef(changes);
  useEffect(() => {
    if (last.current === changes) return;
    if (detailExpand && !state.open && changes.length && JSON.stringify(last.current) !== JSON.stringify(changes)) {
      state.onOpenChange(true);
    }
    last.current = changes;
  }, [changes, detailExpand, state]);
  // Edição feita por um comando (script, `sed`) não passa pelas ferramentas de edição: sem nenhuma registrada, vale
  // o diff da worktree, que também conta o que já virou commit. Com a seção fechada, relê com menos frequência.
  const reviewable = !!taskId && !!worktree && worktree.state !== "discarded";
  const fromGit = reviewable && changes.length === 0;
  const review = useTaskReview(taskId ?? "", reviewable && (state.open || fromGit),
    4000, worktree?.state === "active" ? (state.open ? 4000 : 15_000) : false);
  const reviewed = fromGit ? review.data : undefined;
  const reviewError = isStartUnknown(review.error) ? review.error?.message : t("chat.gitChangesError");
  const ledChanges = useLedChanges(led);
  const ledReviews = ledChanges.flatMap(({ review }) => review ?? []);
  const ledFiles = ledReviews.reduce((sum, review) => sum + review.files.length + review.omitted, 0);
  const folder = worktree?.dir ?? cwd;
  const root = worktree?.path ?? projectRoot;
  const destination = worktree ? { taskId } : { projectId };
  const pending = git ? git.staged + git.unstaged + git.untracked + git.conflicted : 0;
  const gitSummary = git && [
    pending === 0 ? t("chat.gitClean") : !projectId && t("chat.gitPending", { count: pending }),
    git.ahead > 0 && t("chat.gitAhead", { count: git.ahead }),
    git.behind > 0 && t("chat.gitBehind", { count: git.behind }),
  ].filter(Boolean).join(" · ");

  return (
    <section aria-label={t("chat.changes")}>
      <Collapsible {...state}>
        <h3>
          <CollapsibleTrigger className="group hover:bg-muted flex h-auto min-h-7 w-full flex-wrap justify-start gap-x-1.5 gap-y-0.5 border-0 bg-transparent px-0 py-1 text-start text-xs shadow-none [&_svg]:size-3.5 [&_svg]:shrink-0">
            <FileDiffIcon aria-hidden className="text-muted-fg" />
            <span className="text-sm font-medium">{t("chat.changes")}</span>
            <span className="text-muted-fg ms-auto flex min-w-0 flex-wrap items-center justify-end gap-x-1 font-normal">
              {changes.length ? <ChangedFilesTotals changes={changes} />
                : reviewed?.files.length ? <ChangedFilesTotals changes={reviewed.files.map(reviewChange)} omitted={reviewed.omitted} />
                : fromGit && !reviewed ? <span title={review.isError ? reviewError : t("review.loading")}>—</span>
                : pending ? <span title={t("chat.gitPending", { count: pending })}>{t("details.pending", { value: count(pending) })}</span>
                : led.length ? (ledReviews.length ? t("orch.led.files", { count: ledFiles, formatted: count(ledFiles) }) : <span title={t("orch.led.unknown")}>—</span>)
                : count(0)}
            </span>
            <ChevronRightIcon aria-hidden className="text-muted-fg group-aria-expanded:rotate-90" />
          </CollapsibleTrigger>
        </h3>
        <CollapsiblePanel>
          <div className="flex flex-col gap-2 pt-2">
            {fromGit && !reviewed ? (
              review.isError
                ? <p role="alert" className="text-failed text-xs">{reviewError}</p>
                : <p role="status" className="text-muted-fg text-xs">{t("review.loading")}</p>
            ) : reviewed?.files.length ? (
              <>
                <ReviewFiles files={reviewed.files} label={t("chat.worktreeChangedList")} taskId={taskId} available={worktree?.state === "active"} />
                {reviewed.omitted > 0 && <p className="text-muted-fg text-xs">{t("review.omitted", { count: reviewed.omitted })}</p>}
                <p className="text-muted-fg text-xs">{t("chat.worktreeChangesHint")}</p>
              </>
            ) : changes.length === 0 ? (
              <p className="text-muted-fg text-xs">{t(led.length ? "orch.led.noOwn" : "chat.noChanges")}</p>
            ) : (
              <ChangeRoots value={roots}>
                <ChangedFilesList changes={changes} label={t("chat.changedList")} renderPath={raw => {
                  const label = changePath(raw, roots);
                  const absolute = /^\//.test(raw) || isWindowsPath(raw) ? raw : folder && joinPath(folder, label);
                  const path = absolute && root ? relativeTo(absolute, root) : null;
                  const file = worktree && review.data?.files.find(item => item.path === path);
                  return <DetailFile {...destination} path={path} label={label} file={file || undefined}
                    available={!worktree || worktree.state === "active"} />;
                }} />
              </ChangeRoots>
            )}
            {ledChanges.length > 0 && (
              <ul aria-label={t("orch.led.changes")} className="flex flex-col gap-1 text-xs">
                {ledChanges.map(({ task, title, review }) => (
                  <li key={task.id} className="flex items-baseline justify-between gap-2">
                    <Link to="/tasks/$taskId" params={{ taskId: task.id }} search={(s) => s} className="text-primary min-w-0 truncate hover:underline">{title}</Link>
                    <span className="text-muted-fg shrink-0 tabular-nums">
                      {review ? t("orch.led.files", { count: review.files.length + review.omitted, formatted: count(review.files.length + review.omitted) }) : t("orch.led.unknown")}
                    </span>
                  </li>
                ))}
              </ul>
            )}
            {git && pending > 0 && projectId && <PendingChanges key={projectId} projectId={projectId} pending={pending} />}
            {gitSummary && <p className="text-muted-fg text-xs">{gitSummary}</p>}
          </div>
        </CollapsiblePanel>
      </Collapsible>
    </section>
  );
}

function PendingChanges({ projectId, pending }: { projectId: string; pending: number }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const changes = useProjectChanges(projectId, open);
  const review = changes.data;

  return (
    <Collapsible open={open} onOpenChange={setOpen}>
      <CollapsibleTrigger className="group hover:bg-muted flex h-auto min-h-7 w-full gap-1.5 border-0 bg-transparent px-1.5 py-1 text-start text-xs shadow-none [&_svg]:size-3.5 [&_svg]:shrink-0">
        <FileDiffIcon aria-hidden />
        <span className="min-w-0 flex-1">{t("chat.gitPending", { count: pending })}</span>
        <ChevronRightIcon aria-hidden className="group-aria-expanded:rotate-90" />
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="pt-1">
          <div className="border-line ms-2 border-s ps-2">
            {changes.isPending && <p role="status" className="text-muted-fg text-xs">{t("review.loading")}</p>}
            {changes.isError && <p role="alert" className="text-failed text-xs">{t("chat.gitChangesError")}</p>}
            {review === null && <p className="text-muted-fg text-xs">{t("projectView.noGit")}</p>}
            {review && review.files.length === 0 && <p className="text-muted-fg text-xs">{t("projectFiles.none")}</p>}
            {!!review?.files.length && (
              <ReviewFiles files={review.files} label={t("chat.gitChangedList")} projectId={projectId} available />
            )}
            {!!review?.omitted && <p className="text-muted-fg text-xs">{t("review.omitted", { count: review.omitted })}</p>}
          </div>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** Um arquivo do diff do git com as contagens no formato da lista da conversa; binário não tem linhas. */
function reviewChange(file: FileDiff): FileChange {
  return { path: file.path, added: file.binary ? null : file.additions, removed: file.binary ? null : file.deletions };
}

/** Os arquivos de um diff do git (da worktree da tarefa ou da pasta do projeto), cada um com o caminho para o diff. */
function ReviewFiles({ files, label, projectId, taskId, available }: {
  files: readonly FileDiff[]; label: string; projectId?: string; taskId?: string; available: boolean;
}) {
  return (
    <ul aria-label={label} className="flex flex-col gap-1">
      {files.map((file) => (
        <li key={file.path} className="flex items-baseline gap-2 font-mono text-xs">
          <DetailFile projectId={projectId} taskId={taskId} path={file.path} label={file.path} file={file} available={available} />
          <FileLineCounts {...reviewChange(file)} />
        </li>
      ))}
    </ul>
  );
}

function DetailFile({ path, label, projectId, taskId, file, available }: {
  path: string | null; label: string; projectId?: string; taskId?: string; file?: FileDiff; available: boolean;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const store = useWorkspaceStore();
  const task = useTask(taskId ?? "").data;
  const valid = path && !path.split(/[\\/]/).includes("..") && (taskId || projectId);
  const view = valid && available && !file?.binary && file?.change !== "deleted";
  const diff = valid && file;
  function open(mode: FileMode) {
    if (!path || !valid) return;
    if (!taskId) return openCenterFile(store, projectId!, path, mode);
    openWorkspaceFile(store, taskId, path, mode);
    void navigate({ to: task ? conversationRoute(task) : "/tasks/$taskId", params: { taskId }, search: s => s });
  }
  return (
    <>
      {file && <span className="text-muted-fg text-xs">{t("review.change." + file.change)}</span>}
      {view || diff ? (
        <PlainButton className="hover:text-primary min-w-0 flex-1 truncate text-start font-mono hover:underline" dir="ltr"
          title={path ?? label} aria-label={t(diff ? "details.diff" : "details.view", { path: label })}
          onClick={() => open(diff ? "diff" : "view")}>{label}</PlainButton>
      ) : <span className="min-w-0 flex-1 truncate font-mono" dir="ltr">{label}</span>}
      {view && diff && <PlainButton className="text-muted-fg hover:text-fg" aria-label={t("details.view", { path: label })}
        onClick={() => open("view")}><EyeIcon aria-hidden className="size-3.5" /></PlainButton>}
      <CopyButton text={label} label={t("details.copy", { path: label })} />
    </>
  );
}
