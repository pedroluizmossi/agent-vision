// As seções que os painéis de detalhes do chat, da tarefa e da sessão local têm em comum: o git da pasta, o
// contexto usado e os arquivos que a conversa mudou. Cada painel junta as dele em volta destas.
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Meter, MeterIndicator, MeterLabel, MeterTrack, MeterValue } from "@ui-sdk/react/meter";
import type { GitInfo, Project, Task, TaskWorktree } from "@/api";
import { useProjectGit, useProjects } from "@/lib/daemon";
import { basename, count } from "@/lib/format";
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

export function BranchMeta({ worktree, git }: { worktree: TaskWorktree | null; git: GitInfo | null }) {
  const { t } = useTranslation();
  if (worktree) return <Meta label={t("chat.branch")} value={t(`task.worktree.${worktree.state}`, { branch: worktree.branch })} mono wide />;
  if (!git?.branch) return null;
  return <Meta label={t("chat.branch")} value={git.branch} mono wide />;
}

export function ContextMeter({ context }: { context: Task["context"] }) {
  const { t } = useTranslation();
  if (!context) return <p className="text-muted-fg text-xs">{t("chat.noContext")}</p>;
  if (!context.window) return <p className="text-sm">{t("chat.contextUsed", { used: count(context.used) })}</p>;
  return (
    <Meter value={Math.min(100, (context.used / context.window) * 100)} className="flex flex-col gap-1 text-xs">
      <div className="flex items-center justify-between gap-2">
        <MeterLabel>{t("chat.context")}</MeterLabel>
        <MeterValue className="text-muted-fg tabular-nums" />
      </div>
      <MeterTrack className="bg-muted h-1.5 overflow-hidden rounded-pill">
        <MeterIndicator className="bg-primary h-full rounded-pill" />
      </MeterTrack>
      <span className="text-muted-fg tabular-nums">
        {t("chat.contextValue", { used: count(context.used), window: count(context.window) })}
      </span>
    </Meter>
  );
}

/** Os arquivos que a conversa mudou, contados pelo que o agent mandou às ferramentas, e o estado do git da pasta. */
export function ChangesSection({ messages, git }: { messages: ReadonlyArray<UIMessage>; git: GitInfo | null }) {
  const { t } = useTranslation();
  const changes = useMemo(() => conversationChanges(messages), [messages]);
  const added = changes.reduce((sum, c) => sum + (c.added ?? 0), 0);
  const removed = changes.reduce((sum, c) => sum + (c.removed ?? 0), 0);
  const pending = git ? git.staged + git.unstaged + git.untracked : 0;

  return (
    <section aria-label={t("chat.changes")} className="flex flex-col gap-2">
      <h3 className={DETAIL_HEADING}>{t("chat.changes")}</h3>
      {changes.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("chat.noChanges")}</p>
      ) : (
        <>
          <p className="text-sm">
            {t("chat.changed", { count: changes.length })}{" "}
            <span className="font-mono text-xs tabular-nums">
              <span className="text-completed">+{count(added)}</span> <span className="text-failed">−{count(removed)}</span>
            </span>
          </p>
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
          <p className="text-muted-fg text-xs">{t("transcript.changedFilesHint")}</p>
        </>
      )}
      {git && (
        <p className="text-muted-fg text-xs">
          {pending > 0 ? t("chat.gitPending", { count: pending }) : t("chat.gitClean")}
          {git.ahead > 0 && <> · {t("chat.gitAhead", { count: git.ahead })}</>}
          {git.behind > 0 && <> · {t("chat.gitBehind", { count: git.behind })}</>}
        </p>
      )}
    </section>
  );
}
