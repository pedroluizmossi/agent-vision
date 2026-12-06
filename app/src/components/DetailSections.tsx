// As seções que os painéis de detalhes do chat, da tarefa e da sessão local têm em comum: o git da pasta, o
// contexto usado e os arquivos que a conversa mudou. Cada painel junta as dele em volta destas.
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Meter, MeterIndicator, MeterLabel, MeterTrack, MeterValue } from "@ui-sdk/react/meter";
import { ChevronRightIcon, FileDiffIcon } from "lucide-react";
import type { GitInfo, Project, Task, TaskWorktree } from "@/api";
import { useProjectChanges, useProjectGit, useProjects } from "@/lib/daemon";
import { basename, compactCount, count } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { conversationChanges } from "@/lib/work-summary";
import { Meta } from "./DetailMeta";

export const DETAIL_HEADING = "text-muted-fg text-xs font-semibold tracking-wide uppercase";

/** O projeto da pasta e o git dela. O git só vale quando a conversa roda na pasta do projeto; numa worktree, o branch é o dela. */
export function useFolderGit(cwd: string | null, worktree: TaskWorktree | null = null): { project?: Project; git: GitInfo | null } {
  const projects = useProjects().data ?? [];
  const project = cwd ? projectOf(cwd, projects) : undefined;
  const git = useProjectGit(!worktree && project?.path === cwd ? project.id : undefined).data ?? null;
  return { project, git };
}

export function BranchMeta({ worktree, git, copyable }: { worktree: TaskWorktree | null; git: GitInfo | null; copyable?: boolean }) {
  const { t } = useTranslation();
  const branch = worktree?.branch ?? git?.branch;
  if (!branch) return null;
  const value = worktree ? t(`task.worktree.${worktree.state}`, { branch }) : branch;
  return <Meta label={t("chat.branch")} value={value} mono wide copy={copyable ? { text: branch, label: t("chat.copyBranch") } : undefined} />;
}

export function ContextMeter({ context }: { context: Task["context"] }) {
  const { t } = useTranslation();
  if (!context) return <p className="text-muted-fg text-xs">{t("chat.noContext")}</p>;
  const key = context.window ? "chat.contextValue" : "chat.contextUsed";
  const exact = t(key, { used: count(context.used), window: count(context.window ?? 0) });
  const compact = t(key, { used: compactCount(context.used), window: compactCount(context.window ?? 0) });
  const values = exact === compact ? exact : <><span aria-hidden>{compact}</span><span className="sr-only">{exact}</span></>;
  if (!context.window) return <p className="text-sm" title={exact}>{values}</p>;
  return (
    <Meter value={Math.min(100, (context.used / context.window) * 100)} className="flex flex-col gap-1 text-xs">
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
        <MeterLabel>{t("chat.context")}</MeterLabel>
        <span className="text-muted-fg ms-auto inline-flex items-baseline gap-2 whitespace-nowrap tabular-nums" title={exact}>
          {values}
          <MeterValue />
        </span>
      </div>
      <MeterTrack className="bg-muted h-1.5 overflow-hidden rounded-pill">
        <MeterIndicator className="bg-primary h-full rounded-pill" />
      </MeterTrack>
    </Meter>
  );
}

/** Os arquivos que a conversa mudou, contados pelo que o agent mandou às ferramentas, e o estado do git da pasta. */
export function ChangesSection({ messages, git, projectId }: { messages: ReadonlyArray<UIMessage>; git: GitInfo | null; projectId?: string }) {
  const { t } = useTranslation();
  const changes = useMemo(() => conversationChanges(messages), [messages]);
  const knownLines = changes.length > 0 && changes.every((change) => change.added != null && change.removed != null);
  const added = changes.reduce((sum, c) => sum + (c.added ?? 0), 0);
  const removed = changes.reduce((sum, c) => sum + (c.removed ?? 0), 0);
  const pending = git ? git.staged + git.unstaged + git.untracked + git.conflicted : 0;
  const gitSummary = git && [
    pending === 0 ? t("chat.gitClean") : !projectId && t("chat.gitPending", { count: pending }),
    git.ahead > 0 && t("chat.gitAhead", { count: git.ahead }),
    git.behind > 0 && t("chat.gitBehind", { count: git.behind }),
  ].filter(Boolean).join(" · ");

  return (
    <section aria-label={t("chat.changes")}>
      <Collapsible>
        <h3>
          <CollapsibleTrigger className="group hover:bg-muted flex h-auto min-h-7 w-full flex-wrap justify-start gap-x-1.5 gap-y-0.5 border-0 bg-transparent px-0 py-1 text-start text-xs shadow-none [&_svg]:size-3.5 [&_svg]:shrink-0">
            <ChevronRightIcon aria-hidden className="group-aria-expanded:rotate-90" />
            <span className={DETAIL_HEADING}>{t("chat.changes")}</span>
            {changes.length > 0 && <span className="text-muted-fg ms-auto">{t("chat.changed", { count: changes.length })}</span>}
            {knownLines && (
              <span className="whitespace-nowrap font-mono tabular-nums">
                <span className="text-completed">+{count(added)}</span> <span className="text-failed">−{count(removed)}</span>
              </span>
            )}
          </CollapsibleTrigger>
        </h3>
        <CollapsiblePanel className="flex flex-col gap-2 pt-2">
          {changes.length === 0 ? (
            <p className="text-muted-fg text-xs">{t("chat.noChanges")}</p>
          ) : (
            <>
              <ul aria-label={t("chat.changedList")} className="flex flex-col gap-1">
                {changes.map((change) => (
                  <li key={change.path} title={change.path} className="flex min-w-0 items-center gap-2 text-xs">
                    <span className="min-w-0 flex-1 truncate font-mono">{basename(change.path)}</span>
                    {change.added != null && change.removed != null && (
                      <span className="shrink-0 font-mono tabular-nums">
                        <span className="text-completed">+{count(change.added)}</span> <span className="text-failed">−{count(change.removed)}</span>
                      </span>
                    )}
                  </li>
                ))}
              </ul>
              {changes.some((change) => change.added != null && change.removed != null) && (
                <p className="text-muted-fg text-xs">{t("transcript.changedFilesHint")}</p>
              )}
            </>
          )}
          {git && pending > 0 && projectId && <PendingChanges key={projectId} projectId={projectId} pending={pending} />}
          {gitSummary && <p className="text-muted-fg text-xs">{gitSummary}</p>}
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
      <CollapsiblePanel className="border-line mt-1 ms-2 border-s ps-2">
        {changes.isPending && <p role="status" className="text-muted-fg text-xs">{t("review.loading")}</p>}
        {changes.isError && <p role="alert" className="text-failed text-xs">{t("chat.gitChangesError")}</p>}
        {review === null && <p className="text-muted-fg text-xs">{t("projectFiles.noGit")}</p>}
        {review && review.files.length === 0 && <p className="text-muted-fg text-xs">{t("projectFiles.none")}</p>}
        {!!review?.files.length && (
          <ul aria-label={t("chat.gitChangedList")} className="flex flex-col gap-1">
            {review.files.map((file) => (
              <li key={file.path} className="wrap-anywhere font-mono text-xs">{file.path}</li>
            ))}
          </ul>
        )}
        {!!review?.omitted && <p className="text-muted-fg text-xs">{t("review.omitted", { count: review.omitted })}</p>}
      </CollapsiblePanel>
    </Collapsible>
  );
}
