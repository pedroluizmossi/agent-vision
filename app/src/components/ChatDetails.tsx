// O painel de detalhes da tela de chat: onde o agent trabalha, quanto do contexto e do custo a conversa já usou, o
// que ela mudou nos arquivos, os servidores do projeto, o que roda em segundo plano e o que o agent alcança. É o recorte do painel da tarefa que serve a quem conversa; o
// resto (etiquetas, critérios, agenda, linha do tempo) fica em Abrir como tarefa.
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import { Meter, MeterIndicator, MeterLabel, MeterTrack, MeterValue } from "@ui-sdk/react/meter";
import { XIcon } from "lucide-react";
import type { Task } from "@/api";
import { modelBrand } from "@/lib/brands";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { useModelName, useProjectGit, useProjects, useTaskTree } from "@/lib/daemon";
import { basename, cost, count } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { descendants } from "@/lib/task-tree";
import { conversationChanges } from "@/lib/work-summary";
import { ChatBackground } from "./ChatBackground";
import { ChatServers } from "./ChatServers";
import { Meta } from "./DetailMeta";
import { TaskModelUsage } from "./TaskModelUsage";
import { TaskNotes } from "./TaskNotes";
import { TaskTools } from "./TaskTools";
import { TaskTree } from "./TaskTree";

const HEADING = "text-muted-fg text-xs font-semibold tracking-wide uppercase";

export function ChatDetails({ task, messages, onClose }: { task: Task; messages: ReadonlyArray<UIMessage>; onClose: () => void }) {
  const { t } = useTranslation();
  const model = task.model_used ?? task.model;
  const modelName = useModelName(task.agent, model);
  const projects = useProjects().data ?? [];
  const project = projectOf(task.cwd, projects);
  const worktree = task.worktree ?? null;
  // O git da pasta só vale quando o chat roda nela; numa worktree, o branch é o dela.
  const git = useProjectGit(!worktree && project?.path === task.cwd ? project.id : undefined).data ?? null;
  const tree = useTaskTree(task).data ?? [];
  const below = descendants(tree, task.id);
  const costMode = useCostDisplay();
  const shownCost = costText(taskParts(task), costMode);
  const treeCost = below.reduce((sum, other) => sum + (taskCost(other, costMode) ?? 0), taskCost(task, costMode) ?? 0);
  const changes = useMemo(() => conversationChanges(messages), [messages]);
  const added = changes.reduce((sum, c) => sum + (c.added ?? 0), 0);
  const removed = changes.reduce((sum, c) => sum + (c.removed ?? 0), 0);
  const pending = git ? git.staged + git.unstaged + git.untracked : 0;
  const context = task.context;

  return (
    <aside
      aria-label={t("chat.details")}
      className="border-line bg-bg absolute inset-y-0 end-0 z-10 flex w-[min(22rem,100%)] flex-col border-s shadow-lg lg:static lg:w-80 lg:shadow-none xl:w-88"
    >
      <div className="border-line flex items-center justify-between gap-2 border-b px-3 py-2">
        <h2 className="text-sm font-medium">{t("chat.details")}</h2>
        <Button aria-label={t("task.closeDetails")} title={t("task.closeDetails")} onClick={onClose}
          className="text-muted-fg size-7 border-transparent bg-transparent p-0 shadow-none">
          <XIcon aria-hidden />
        </Button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto overscroll-y-contain px-4 py-4">
        <section aria-label={t("chat.env")} className="flex flex-col gap-2">
          <h3 className={HEADING}>{t("chat.env")}</h3>
          <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
            <Meta label={t("task.directory")} value={task.cwd} mono wide />
            {(worktree || git?.branch) && (
              <Meta
                label={t("chat.branch")}
                value={worktree ? t(`task.worktree.${worktree.state}`, { branch: worktree.branch }) : git!.branch!}
                mono
                wide
              />
            )}
            {task.account && <Meta label={t("chat.account")} value={task.account} wide />}
            <Meta
              label={t("task.model")}
              value={modelName ? (modelName !== model ? `${modelName} (${model})` : modelName) : model || t("task.defaultModel")}
              brand={modelBrand(task.agent, model)}
              wide
            />
            <TaskModelUsage task={task} />
          </dl>
        </section>

        <section aria-label={t("chat.contextCost")} className="flex flex-col gap-2">
          <h3 className={HEADING}>{t("chat.contextCost")}</h3>
          {context?.window ? (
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
          ) : context ? (
            <p className="text-sm">{t("chat.contextUsed", { used: count(context.used) })}</p>
          ) : (
            <p className="text-muted-fg text-xs">{t("chat.noContext")}</p>
          )}
          <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
            {shownCost && <Meta label={t("task.cost")} value={shownCost} />}
            {below.some((other) => taskCost(other, costMode) != null) && <Meta label={t("task.treeCost")} value={cost(treeCost)} />}
            {task.tokens && (
              <Meta
                label={t("task.tokens")}
                value={t("task.tokensValue", { input: count(task.tokens.input), output: count(task.tokens.output) })}
                wide
              />
            )}
          </dl>
        </section>

        <section aria-label={t("chat.changes")} className="flex flex-col gap-2">
          <h3 className={HEADING}>{t("chat.changes")}</h3>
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

        {project && <ChatServers projectId={project.id} taskId={task.id} />}
        <ChatBackground task={task} />
        <TaskTools task={task} />
        <TaskTree task={task} tasks={tree} />
        <TaskNotes task={task} />
      </div>
    </aside>
  );
}
