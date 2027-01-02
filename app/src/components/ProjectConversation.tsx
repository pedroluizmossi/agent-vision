import { effectiveProject, useWorkspaces } from "@/lib/workspaces";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ArrowLeftIcon, MessageSquarePlusIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import { api, type Autonomy, type Project, type Task } from "@/api";
import { cx } from "@/lib/cx";
import { clearDraft, hasDraft, useDraftState, useDropEmptyDraft } from "@/lib/drafts";
import { usePresets, useProjectConversations, useProjects, useSubmitTask, useTask, useTaskTree } from "@/lib/daemon";
import { modePresets } from "@/lib/delegate-modes";
import { count, relative } from "@/lib/format";
import {
  CONVERSATION_META,
  groupSubtasks,
  openConversations,
  type SubtaskEntry,
} from "@/lib/project-conversation";
import { useUserSettings } from "@/lib/settings-context";
import { portable, type PastPrompt } from "@/lib/message";
import { taskName, taskRequest } from "@/lib/task-name";
import { useContextDraft } from "./ContextChips";
import { ChatDetails } from "./ChatDetails";
import { ChatView } from "./ChatView";
import { ComposerLine, LineAutonomy, LineSelect } from "./ComposerLine";
import { AttachButton, MESSAGE_FIELD, MessageBox, SendButton, useAttachmentDraft, useFileMention, useHistoryKeys, useOpeningBot } from "./ComposerParts";
import { StatusDot } from "./StatusBadge";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 text-xs shadow-none";

/**
 * A conversa do projeto: no centro, a tarefa coordenadora (preset de **Preset que executa features**) criada na
 * raiz do projeto; à direita, as subtarefas que ela delegou, pelo que esperam. Mostra a conversa aberta mais
 * recente; dá para trocar entre as abertas ou começar outra.
 */
export function ProjectConversation({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const projects = useProjects();
  const project = projects.data?.find((p) => p.id === projectId);
  const conversations = useProjectConversations(projectId);
  const open = useMemo(() => openConversations(conversations.data ?? []), [conversations.data]);
  const history = useMemo(() => (conversations.data ?? []).map((c) => ({ text: c.prompt.trim(), parts: portable(c.parts) })), [conversations.data]);
  const [chosen, setChosen] = useState<string | null>(null);
  const [detailsOpen, setDetailsOpen] = useState(false);
  // Com um rascunho começado, voltar à tela mostra o começo da conversa em que ele está.
  const [starting, setStarting] = useState(() => hasDraft(startScope(projectId)));
  const shownId = starting ? "" : chosen ?? open[0]?.id ?? "";
  const task = useTask(shownId).data ?? null;

  if (projects.isSuccess && !project) return <p className="text-muted-fg p-8 text-sm">{t("projectView.notFound")}</p>;
  if (!project || conversations.isPending) return null;
  const choices = task && !open.some((c) => c.id === task.id) ? [task, ...open] : open;
  const now = Date.now();

  return (
    <div className="grid h-full min-h-0 grid-cols-1 grid-rows-[minmax(0,1fr)_max-content] lg:grid-cols-[minmax(0,1fr)_20rem] lg:grid-rows-1">
      <section aria-labelledby="project-conversation-title" className="grid min-h-0 min-w-0 grid-rows-[max-content_minmax(0,1fr)]">
        <header className="border-line flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 border-b px-4 py-2">
          <h1 id="project-conversation-title" className="min-w-0 truncate text-sm font-semibold">
            {t("projectConversation.title", { project: project.name })}
          </h1>
          {!starting && choices.length > 1 && task && (
            <LineSelect
              label={t("projectConversation.pick")}
              value={task.id}
              items={choices.map((c) => ({ value: c.id, label: `${taskName(c)} · ${relative(c.created_at, now)}` }))}
              onChange={setChosen}
            />
          )}
          <div className="ms-auto flex items-center gap-1">
            {starting && open.length > 0 ? (
              <Button className={ghost} onClick={() => setStarting(false)}>
                <ArrowLeftIcon aria-hidden className="size-3.5" /> {t("projectConversation.back")}
              </Button>
            ) : task && (
              <Button className={ghost} onClick={() => setStarting(true)}>
                <MessageSquarePlusIcon aria-hidden className="size-3.5" /> {t("projectConversation.new")}
              </Button>
            )}
          </div>
        </header>
        {task ? (
          <ChatView
            key={task.id}
            task={task}
            details={{
              open: detailsOpen,
              toggle: () => setDetailsOpen((was) => !was),
              render: (messages, events) => (
                <ChatDetails task={task} messages={messages} events={events} onClose={() => setDetailsOpen(false)} />
              ),
            }}
          />
        ) : (
          <StartConversation
            project={project}
            history={history}
            onStarted={(started) => {
              setChosen(started.id);
              setStarting(false);
            }}
          />
        )}
      </section>
      <SubtaskPanel root={task} />
    </div>
  );
}

const startScope = (projectId: string) => `conversation:${projectId}`;

/** O começo: a primeira mensagem abre a tarefa coordenadora na pasta do projeto, marcada como conversa. */
function StartConversation({ project, history, onStarted }: {
  project: Project;
  history: PastPrompt[];
  onStarted: (task: Task) => void;
}) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const presets = usePresets().data ?? [];
  const coordinator = modePresets(presets, settings.coordinatorPreset).coordinator;
  const effective = effectiveProject(project, useWorkspaces().data ?? []);
  const agent = coordinator?.agent ?? effective.defaults?.agent ?? settings.agent;
  const scope = startScope(project.id);
  const [chosenAutonomy, setAutonomy] = useDraftState<Autonomy | null>(scope, "autonomy", null);
  const autonomy = chosenAutonomy ?? coordinator?.autonomy ?? effective.defaults?.autonomy ?? settings.autonomy;
  const [prompt, setPrompt] = useDraftState(scope, "prompt", "");
  const [error, setError] = useState<string | null>(null);
  const submit = useSubmitTask();
  // Vai até o pedido ao bot voltar: a conversa já existe, e enviar de novo abriria outra.
  const [sending, setSending] = useDraftState(scope, "sending", false);
  const draft = useAttachmentDraft((file) => api.uploadPendingAttachment(file), false, scope, { text: prompt, setText: setPrompt });
  // `@bot` na primeira mensagem: a conversa abre e o pedido vai ao bot (`useOpeningBot`).
  const bot = useOpeningBot(prompt);
  const context = useContextDraft({ projectId: project.id, scope });
  const keys = useHistoryKeys(history, prompt, setPrompt, context.recall);
  useDropEmptyDraft(scope, prompt !== "" || draft.pending.length > 0 || context.hasItems);
  const mention = useFileMention(project.id, prompt, setPrompt, undefined, bot.bots, context);
  const canSend = (prompt.trim() !== "" || context.hasItems) && !context.over && !context.busy && !sending && !draft.uploading;

  const send = async () => {
    if (!canSend) return;
    setError(null);
    if (bot.asked && draft.ready.length > 0) {
      setError(t("bots.mention.noAttachments"));
      return;
    }
    setSending(true);
    try {
      const parts = await context.resolve();
      const task = await submit.mutateAsync({
        agent,
        prompt: bot.opening,
        // Com o `@bot`, o que foi citado vai no pedido a ele.
        ...(parts.length && !bot.asked && { parts }),
        cwd: project.path,
        autonomy,
        // A coordenadora roda na pasta do projeto: quem trabalha isolado são as subtarefas.
        isolated: false,
        meta: { ...CONVERSATION_META },
        // Modelo, esforço e conta saem do preset, do projeto e dos padrões, no daemon.
        ...(coordinator ? { preset_id: coordinator.id } : {}),
        ...(draft.ready.length ? { attachments: draft.ready.map((a) => a.name) } : {}),
      });
      context.clear();
      await bot.ask(task, parts);
      clearDraft(scope);
      onStarted(task);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSending(false);
    }
  };

  return (
    <form
      aria-label={t("projectConversation.start")}
      className="mx-auto flex h-full w-full max-w-4xl flex-col gap-2 overflow-y-auto p-4"
      onSubmit={(e) => {
        e.preventDefault();
        void send();
      }}
      onDragOver={draft.onDragOver}
      onDrop={draft.onDrop}
    >
      <div className="text-muted-fg my-auto flex flex-col gap-1 text-center text-sm">
        <p className="text-fg font-medium">{t("projectConversation.startTitle")}</p>
        <p>{coordinator ? t("projectConversation.startHint", { name: coordinator.name }) : t("projectConversation.noCoordinator")}</p>
      </div>
      <MessageBox
        draft={draft}
        label={t("projectConversation.prompt")}
        error={error ?? draft.error}
        start={
          <>
            <AttachButton draft={draft} />
            {mention.picker}
          </>
        }
        end={<SendButton disabled={!canSend} label={t("projectConversation.send")} title={t("task.composer.sendHint")} />}
      >
        {context.chips}
        <Textarea
          readOnly={context.busy}
          autoResize
          submitShortcut="enter"
          value={prompt}
          ref={mention.ref}
          onValueChange={(value) => {
            mention.detect(value);
            keys.onChange(value);
          }}
          onBlur={mention.onBlur}
          onKeyDown={keys.onKeyDown}
          onPaste={draft.onPaste}
          placeholder={t("projectConversation.placeholder")}
          className={MESSAGE_FIELD}
        />
      </MessageBox>
      {bot.hint}
      <ComposerLine>
        <span>{coordinator ? t("projectConversation.coordinator", { name: coordinator.name }) : t("projectConversation.noPreset")}</span>
        <LineAutonomy value={autonomy} onChange={setAutonomy} />
      </ComposerLine>
    </form>
  );
}

/** As subtarefas da conversa, pelo que esperam; cada linha abre a tarefa, que tem a própria caixa de mensagem. */
function SubtaskPanel({ root }: { root: Task | null }) {
  const { t } = useTranslation();
  return (
    <aside
      aria-labelledby="project-conversation-subtasks"
      className="border-line flex max-h-[40vh] min-h-0 flex-col gap-3 overflow-y-auto border-t p-4 lg:max-h-none lg:border-s lg:border-t-0"
    >
      <h2 id="project-conversation-subtasks" className="text-sm font-medium">{t("projectConversation.subtasks")}</h2>
      {root ? <SubtaskGroups root={root} /> : <p className="text-muted-fg text-sm">{t("projectConversation.subtasksEmpty")}</p>}
    </aside>
  );
}

function SubtaskGroups({ root }: { root: Task }) {
  const { t } = useTranslation();
  const tree = useTaskTree(root).data;
  const groups = useMemo(() => groupSubtasks(tree ?? [], root.id), [tree, root.id]);
  if (groups.length === 0) return <p className="text-muted-fg text-sm">{t("projectConversation.subtasksEmpty")}</p>;
  return groups.map(({ group, entries }) => (
    <section key={group} aria-labelledby={`subtasks-${group}`} className="flex flex-col gap-1">
      <h3 id={`subtasks-${group}`} className="text-muted-fg flex items-center gap-2 text-xs font-medium">
        {t(`projectConversation.group.${group}`)}
        <span className="bg-muted rounded-pill px-1.5 tabular-nums">{count(entries.length)}</span>
      </h3>
      <ul className="flex flex-col">
        {entries.map((entry) => <SubtaskRow key={entry.task.id} entry={entry} />)}
      </ul>
    </section>
  ));
}

function SubtaskRow({ entry: { task, reason } }: { entry: SubtaskEntry }) {
  const { t } = useTranslation();
  const state = reason ? t(`projectConversation.reason.${reason}`) : t(`task.status.${task.status}`);
  return (
    <li>
      <Link
        to="/tasks/$taskId"
        params={{ taskId: task.id }}
        search={(s) => s}
        title={taskRequest(task)}
        className="hover:bg-muted flex min-w-0 items-center gap-2 rounded-md px-2 py-1 text-sm"
      >
        <StatusDot status={task.status} />
        <span className="min-w-0 flex-1 truncate">{taskName(task)}</span>
        <span className={cx("shrink-0 text-xs", reason ? "text-fg font-medium" : "text-muted-fg")}>{state}</span>
      </Link>
    </li>
  );
}
