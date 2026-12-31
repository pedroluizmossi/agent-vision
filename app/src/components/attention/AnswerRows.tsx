import { Suspense, lazy, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { CircleAlertIcon, MessageCircleQuestionIcon, ShieldQuestionIcon, WorkflowIcon } from "lucide-react";
import type { AssistantAction, Task, WorkflowRunItem } from "@/api";
import { AnswerQuestion } from "@/components/AnswerQuestion";
import { AssistantRequestCard } from "@/components/AssistantRequestCard";
import { FailureActions } from "@/components/FailureActions";
import { Ago } from "@/components/LiveTime";
import { PlainButton } from "@/components/PlainButton";
import { TaskFace } from "@/components/TaskFace";
import { panelsAsText } from "@/lib/agent-panel-text";
import { questionsForUser } from "@/lib/asked-question";
import { isPlanProposal, useDecideAssistantAction } from "@/lib/assistant";
import type { AnswerKind } from "@/lib/attention";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { useProjects, useTaskActivity } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { taskName } from "@/lib/task-name";
import { eventsToMessages, openPermission } from "@/lib/transcript";
import { runTitle } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";
import { AttentionLine, DismissButton, Dot } from "./AttentionLine";

// Traz o realce de código: só carrega quando um agent pergunta.
const PermissionCard = lazy(() => import("@/components/PermissionCard").then((m) => ({ default: m.PermissionCard })));

/** Abre a conversa da tarefa e fecha a caixa. */
export function useOpenTask(onOpen: () => void) {
  const navigate = useNavigate();
  return (task: Task) => {
    onOpen();
    void navigate({ to: conversationRoute(task), params: { taskId: task.id } });
  };
}

export function useTaskProject(task: Task) {
  const { data: projects = [] } = useProjects();
  return projectOf(task.origin_dir ?? task.cwd, projects);
}

/** Uma execução parada numa confirmação: responder é na execução, onde está o que revisar. Não dá para dispensar: ela espera. */
export function WorkflowRow({ run, onOpen }: { run: WorkflowRunItem; onOpen: () => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const project = useProjects().data?.find((p) => p.id === run.project);
  const title = runTitle(run);
  return (
    <li>
      <AttentionLine
        icon={<WorkflowIcon aria-hidden className="text-muted-fg mt-0.5 size-4 shrink-0" />}
        title={title}
        label={t("attention.open", { title })}
        onOpen={() => {
          onOpen();
          void navigate({ to: "/workflows", search: (s) => ({ ...validateRootSearch(s), tab: "runs", run: run.id }) });
        }}
        meta={<>
          <MessageCircleQuestionIcon aria-hidden className="text-waiting size-3 shrink-0" />
          <span className="text-waiting shrink-0 font-medium">{t("attention.reason.workflow")}</span>
          {project && <><Dot /><span className="truncate">{project.name}</span></>}
        </>}
      />
    </li>
  );
}

/** Até aqui, os pedidos de uma conversa aparecem de cara: uma só não toma a caixa toda. */
const REQUESTS_SHOWN = 3;

/**
 * O que uma conversa pediu e espera o clique: cada pedido se responde ali mesmo, com o cartão da conversa. A proposta de um plano se lê
 * e se edita inteira na conversa, então aqui ela só abre. Também não se dispensa.
 */
export function ApprovalRow({ task, actions, onOpen }: { task: Task; actions: AssistantAction[]; onOpen: () => void }) {
  const { t } = useTranslation();
  const open = useOpenTask(onOpen);
  const project = useTaskProject(task);
  const decide = useDecideAssistantAction(task.id);
  const [all, setAll] = useState(false);
  const title = taskName(task);
  const plan = actions.find(isPlanProposal);
  const requests = actions.filter((action) => !isPlanProposal(action));
  const shown = all ? requests : requests.slice(0, REQUESTS_SHOWN);
  const detail = plan?.summary ?? project?.name;
  return (
    <li className="flex flex-col gap-1">
      <AttentionLine
        icon={<TaskFace task={task} size="xs" className="mt-0.5 shrink-0" />}
        title={title}
        label={t("attention.openApproval", { title })}
        onOpen={() => open(task)}
        meta={<>
          <ShieldQuestionIcon aria-hidden className="text-waiting size-3 shrink-0" />
          <span className="text-waiting shrink-0 font-medium">{t("attention.reason.approval", { count: actions.length })}</span>
          {detail && <><Dot /><span className="truncate">{detail}</span></>}
        </>}
      />
      {shown.length > 0 && (
        <ul aria-label={t("attention.requestsOf", { title })} className="flex flex-col gap-2 px-2 pb-2">
          {shown.map((action) => (
            <AssistantRequestCard key={action.id} action={action} task={task} busy={decide.isPending} onReview={onOpen}
              onAnswer={(approve) => decide.mutate({ action, approve })} />
          ))}
        </ul>
      )}
      {shown.length < requests.length && (
        <PlainButton onClick={() => setAll(true)} className="text-muted-fg hover:text-fg cursor-pointer self-start px-2 pb-2 text-xs hover:underline">
          {t("attention.more", { count: requests.length - shown.length })}
        </PlainButton>
      )}
    </li>
  );
}

export function AnswerRow({ task, kind, onOpen, onDismiss }: { task: Task; kind: AnswerKind; onOpen: () => void; onDismiss: () => void }) {
  const { t } = useTranslation();
  const open = useOpenTask(onOpen);
  const project = useTaskProject(task);
  const title = taskName(task);
  const blocked = kind === "blocked";
  const Icon = blocked ? CircleAlertIcon : MessageCircleQuestionIcon;
  const tone = blocked ? "text-blocked" : "text-waiting";
  const questions = kind === "question" ? questionsForUser(task) : [];
  return (
    <li className="flex flex-col gap-1">
      <AttentionLine
        icon={<TaskFace task={task} size="xs" className="mt-0.5 shrink-0" />}
        title={title}
        label={t("attention.open", { title })}
        onOpen={() => open(task)}
        meta={<>
          <Icon aria-hidden className={cx("size-3 shrink-0", tone)} />
          <span className={cx("shrink-0 font-medium", tone)}>{t(`attention.reason.${kind}`)}</span>
          {project && <><Dot /><span className="truncate">{project.name}</span></>}
        </>}
      >
        {/* O agent parado no meio do turno espera mesmo: essa pergunta se responde ou se pula. */}
        {kind !== "permission" && <DismissButton label={t("attention.dismiss", { title })} onDismiss={onDismiss} />}
      </AttentionLine>
      {questions.map((question) => (
        <div key={question.number ?? "end"} className="px-2 pb-2"><AnswerQuestion task={task} question={question} /></div>
      ))}
      {kind === "permission" && <div className="px-2 pb-2"><LiveQuestion task={task} /></div>}
    </li>
  );
}

/** A pergunta que o Claude Code faz no meio do turno, com o mesmo cartão da conversa. */
export function LiveQuestion({ task }: { task: Task }) {
  const events = useTaskActivity(task.id, true).data;
  const entry = useMemo(() => (events ? openPermission(eventsToMessages(task, events)) : null), [events, task]);
  return entry && <Suspense><PermissionCard key={entry.requestId} entry={entry} taskId={task.id} /></Suspense>;
}

export function FailedRow({ task, onOpen, onDismiss }: { task: Task; onOpen: () => void; onDismiss: () => void }) {
  const { t } = useTranslation();
  const open = useOpenTask(onOpen);
  const project = useTaskProject(task);
  const title = taskName(task);
  const detail = task.summary ? panelsAsText(task.summary).trim().split("\n")[0] : "";
  // A causa conhecida diz mais que a primeira linha do erro da CLI, que fica na dica.
  const reason = task.failure ? t(`failure.${task.failure}.title`) : detail;
  return (
    <li>
      <AttentionLine
        icon={<TaskFace task={task} size="xs" className="mt-0.5 shrink-0" />}
        title={title}
        label={t("attention.open", { title })}
        onOpen={() => open(task)}
        meta={<>
          <span className="shrink-0"><Ago iso={task.finished_at ?? task.created_at} /></span>
          {project && <><Dot /><span className="max-w-32 shrink-0 truncate">{project.name}</span></>}
          {reason && <><Dot /><span title={detail || reason} className="text-failed truncate">{reason}</span></>}
        </>}
      >
        <FailureActions task={task} compact title={title} className="h-auto shrink-0 px-2 py-1 text-xs [&>svg]:hidden" />
        <DismissButton label={t("attention.dismiss", { title })} onDismiss={onDismiss} />
      </AttentionLine>
    </li>
  );
}
