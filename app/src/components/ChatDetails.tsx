// O painel de detalhes da tela de chat: onde o agent trabalha, quanto do contexto e do custo a conversa já usou, o
// que ela mudou nos arquivos, os servidores do projeto, o que roda em segundo plano e o que o agent alcança. As seções
// comuns (`DetailSections`) também estão nos detalhes da tarefa e da sessão local; o que é só da tarefa (etiquetas,
// critérios, agenda, linha do tempo) fica em Abrir como tarefa.
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import type { Task } from "@/api";
import { modelBrand } from "@/lib/brands";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { useModelName, useTaskTree } from "@/lib/daemon";
import { cost, count } from "@/lib/format";
import { descendants } from "@/lib/task-tree";
import { ChatBackground } from "./ChatBackground";
import { ChatServers } from "./ChatServers";
import { Meta } from "./DetailMeta";
import { BranchMeta, ChangesSection, ContextMeter, DETAIL_HEADING as HEADING, useFolderGit } from "./DetailSections";
import { TaskModelUsage } from "./TaskModelUsage";
import { TaskNotes } from "./TaskNotes";
import { TaskTools } from "./TaskTools";
import { TaskTree } from "./TaskTree";

export function ChatDetails({ task, messages, onClose }: { task: Task; messages: ReadonlyArray<UIMessage>; onClose: () => void }) {
  const { t } = useTranslation();
  const model = task.model_used ?? task.model;
  const modelName = useModelName(task.agent, model);
  const worktree = task.worktree ?? null;
  const { project, git } = useFolderGit(task.cwd, worktree);
  const tree = useTaskTree(task).data ?? [];
  const below = descendants(tree, task.id);
  const costMode = useCostDisplay();
  const shownCost = costText(taskParts(task), costMode);
  const treeCost = below.reduce((sum, other) => sum + (taskCost(other, costMode) ?? 0), taskCost(task, costMode) ?? 0);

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
            <Meta label={t("task.directory")} value={task.cwd} mono wide copy={{ text: task.cwd, label: t("chat.copyDirectory") }} />
            <BranchMeta worktree={worktree} git={git} copyable />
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
          <ContextMeter context={task.context} />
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

        <ChangesSection messages={messages} git={git} projectId={project?.id} />

        {project && <ChatServers projectId={project.id} taskId={task.id} />}
        <ChatBackground task={task} />
        <TaskTools task={task} />
        <TaskTree task={task} tasks={tree} />
        <TaskNotes task={task} />
      </div>
    </aside>
  );
}
