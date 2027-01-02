import { TaskMenu } from "./menus/TaskMenu";
import { ActionButton, ActionMenuItem } from "./ActionButton";
import { runAction } from "@/lib/actions";
import { MessageActions, MessageDraft, PluginChat, PluginChatBanner, PluginChatHeader } from "./PluginSurfaces";
import { PluginMenuItems } from "./PluginActions";
import { useCallback, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import {
  ArrowDownIcon,
  EllipsisIcon,
  FileTextIcon,
  FolderOpenIcon,
  PanelRightIcon,
  SearchIcon,
  SquareIcon,
} from "lucide-react";
import { Menu, MenuContent, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger } from "@ui-sdk/react/menu";
import { Button } from "@ui-sdk/react/button";
import { isIdle, isSettled, succeeded, type Task, type TaskEvent, type TaskPartial } from "@/api";
import { childProgress, openDeliveries } from "@/lib/task-tree";
import { useDeliveries, useTaskTree } from "@/lib/daemon";
import { useKeptWork } from "@/lib/daemon/workflows";
import { terminalsQuery } from "@/lib/terminals";
import { useTaskChat } from "@/lib/task-chat";
import { splitScreen } from "@/lib/screen-line";
import { taskHeading, taskName } from "@/lib/task-name";
import { cx } from "@/lib/cx";
import { CallInStatusLine } from "@/lib/turn-status";
import { useCallInLine, useTurnLine } from "@/hooks/use-turn-line";
import { useConversationDetailsOpen } from "@/lib/layout";
import { useContextAsk } from "@/lib/context-details";
import { useReadingPoint } from "@/hooks/use-reading-point";
import { useScrollToEnd } from "@/hooks/use-scroll-to-end";
import { useTranscriptWidth } from "@/hooks/use-transcript-width";
import { agentDir } from "@/lib/agent-folder";
import { basename } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { useLedOrchestrations } from "@/lib/led-orchestrations";
import { ConversationState } from "./ConversationState";
import { subtaskFace, TaskCli, TaskFace, TaskFaceLine } from "./TaskFace";
import { McpAppConversation, useMcpAppConversation } from "@/lib/mcp-apps";
import { TaskWorkTrail } from "./WorkTrail";
import { ClosedBadge, ClosedNotice, CloseTaskButton } from "./TaskClose";
import { ExportItems } from "./TaskExport";
import { Confirm, ReviewDialog } from "./ReviewDialog";
import { OpenTerminalButton } from "./OpenTerminalButton";
import { TaskFileLinks } from "./FileLinks";
import { EditorSplit, FilesPanel, FilesSplit, useTaskFiles } from "./TaskFiles";
import { TaskSidePanel } from "./TaskSidePanel";
import { descendants } from "@/lib/task-tree";
import { PinButton } from "./TaskNotes";
import { StartNowButton, WaitReason } from "./WaitReason";
import { ConversationNotices } from "./ConversationNotices";
import { ConversationNavigator } from "./ConversationNavigator";
import { SelectionActions } from "./SelectionActions";
import { SubtaskPanel, SubtaskScope } from "./SubtaskPanel";
import { useUserSettings } from "@/lib/settings-context";
import { keys } from "@/lib/daemon/cache";
import { useNewSince } from "@/lib/last-seen";
import { useNoticePlace } from "@/lib/notice-open";
import { withPartialText } from "@/lib/transcript";
import { ConversationScroll } from "./ConversationScroll";
import { EarlierConversation } from "./EarlierConversation";
import { StallBadge } from "./StallBadge";
import { QuestionBadge } from "./QuestionBadge";
import { ConversationHeader, HEADER_ICON_BUTTON } from "./ConversationHeader";
import { BotOriginBadge } from "./bots/BotOrigin";
import { KeptWorkNotice } from "./workflows/RemoteStep";
import { WorkflowOriginBadge } from "./workflows/WorkflowOrigin";
import { RESULT_ID, LiveTranscript, type TaskResult } from "./Transcript";
import { RewindScope } from "./RewindMessage";
import { taskRoots } from "./ChangedFiles";
import { runDir } from "@/lib/run-command";
import { Composer } from "./Composer";
import { RenameTaskButton } from "./ConversationActions";
import { SubagentPanel } from "./SubagentPanel";
import { SubagentScope, useSubagents, type SubagentRoute } from "./SubagentScope";
import { TranscriptLevelMenu } from "./TranscriptLevelMenu";
import { useBotRequests } from "./BotRequestCards";

/**
 * A conversa inteira de uma tarefa ou de um chat: a mesma tela para os dois. "Estar no quadro" é só um atributo; o
 * que muda no chat é o que não faz sentido numa conversa que continua, como o cartão do resultado e "Concluída" a
 * cada resposta. O painel de baixo e a ajuda usam a versão estreita (`ChatView`).
 */
export function TaskView({ task, events, subagent }: { task: Task; events: TaskEvent[]; subagent?: SubagentRoute }) {
  const { t } = useTranslation();
  const chat = useTaskChat(task, events);
  const subagents = useSubagents(task, chat.messages, events, subagent);
  const setFilesOpen = (open: boolean) => update((state) => ({ ...state, filesOpen: open }));
  const filesTrigger = useRef<HTMLButtonElement>(null);
  const detailsTrigger = useRef<HTMLButtonElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const reading = useReadingPoint(task.id, true);
  const { controller: scrollController, scrollToEnd } = useScrollToEnd();
  const [answering, setAnswering] = useState<{ number: number | null }>();
  useNoticePlace(task.id, (question) => {
    scrollToEnd();
    if (question !== undefined) setAnswering({ number: question });
  });
  const { subtaskOpen, newMessagesLine } = useUserSettings();
  const navigate = useNavigate();
  const referenceFile = (reference: string) => {
    update((state) => ({
      ...state,
      message: state.message.trim() ? `${state.message.trimEnd()}\n${reference} ` : `${reference} `,
    }));
    composer.current?.focus();
  };
  const files = useTaskFiles(task, referenceFile, chat.messages);
  const { workspace: { filesOpen }, update } = files;
  const { host: columnHost, setViewport } = useTranscriptWidth(filesOpen || files.workspace.files.length > 0);
  const setReadingViewport = reading.ref;
  const [scroller, setScroller] = useState<HTMLDivElement | null>(null);
  const client = useQueryClient();
  // Lida só na hora de marcar: seguir a resposta parcial redesenharia a tela a cada pedaço.
  const news = useNewSince(task.id, chat.messages, scroller, () => withPartialText(
    chat.messages, isIdle(task.status) ? null : client.getQueryData<TaskPartial | null>(keys.partial(task.id)),
  ));
  const newFrom = newMessagesLine ? news.from : undefined;
  const transcriptViewport = useCallback((element: HTMLDivElement | null) => {
    setScroller(element);
    setViewport(element);
    setReadingViewport(element);
  }, [setViewport, setReadingViewport]);
  // Aqui, e não no componente: abrir um arquivo divide a coluna e remonta a conversa.
  const [earlierOpen, setEarlierOpen] = useState(false);

  // Recolher o painel deixa mais espaço para a conversa; vale para todas as conversas.
  const [detailsOpen, setDetailsOpen] = useConversationDetailsOpen();
  const running = !isIdle(task.status);
  const liveRunning = running || chat.optimisticRunning;
  const settled = isSettled(task.status);
  // Encerrada pelo usuário: a tela só deixa reabrir, até uma mensagem por fora (CLI, API) reabrir sozinha.
  const archived = settled && task.closed_at != null;
  // O que a linha do `Composer` mostra; arquivada, a conversa não tem essa linha.
  const turnLine = useTurnLine(task, chat.messages, chat.partialMode);
  const callInLine = useCallInLine(archived ? null : turnLine);
  // Turno aberto no terminal (ADR 0019): a tarefa roda pela CLI interativa, e a conversa entra na fila.
  const terminals = useQuery({ ...terminalsQuery, enabled: running, refetchInterval: running ? 5_000 : false });
  const inTerminal = running && !!terminals.data?.some((term) => term.task_id === task.id && term.exit_code == null);
  const worktree = task.worktree ?? null;
  // Sem a worktree não existe mais a pasta onde a sessão do agent foi gravada.
  const worktreeClosed = worktree != null && worktree.state !== "active";
  // Um passo feito em outra máquina: esta tarefa só guarda os commits, e a conversa é a de lá. Enquanto não se sabe, sem campo.
  const kept = useKeptWork(task);
  const readOnly = archived || worktreeClosed || kept !== null;
  const apps = useMcpAppConversation(task, readOnly ? null : (text) => {
    update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }));
    composer.current?.focus();
  });
  // Os pedidos a bots desta conversa: no histórico, pelo horário; "Responder ao bot" vai ao campo.
  const bots = useBotRequests(task, readOnly, (text) => update((state) => ({ ...state, message: text })));
  const treeQuery = useTaskTree(task);
  const tree = useMemo(() => treeQuery.data ?? [], [treeQuery.data]);
  const below = descendants(tree, task.id);
  const led = useLedOrchestrations(task, tree);

  // A subtarefa aberta ao lado da conversa. O subagente aberto pela URL tem a vez no mesmo lugar.
  const [beside, setBeside] = useState<string>();
  const { close: closeSubagent } = subagents;
  const openBeside = useCallback((id: string) => {
    closeSubagent();
    setBeside(id);
  }, [closeSubagent]);
  // O painel Detalhes divide o lugar com a subtarefa e o subagente abertos ao lado.
  useContextAsk(task.id, "view", () => {
    setBeside(undefined);
    if (subagents.opened) closeSubagent();
  });
  const openSubtask = (id: string) => {
    if (subtaskOpen === "beside") openBeside(id);
    else void navigate({ to: "/tasks/$taskId", params: { taskId: id }, search: (s) => s });
  };
  const subtask = beside ? tree.find((other) => other.id === beside) : undefined;
  const focusComposer = () => requestAnimationFrame(() => {
    const field = composer.current;
    field?.focus();
    field?.setSelectionRange(field.value.length, field.value.length);
  });

  // No chat a última resposta já é o resultado: sem o cartão que fecha uma tarefa.
  const result: TaskResult | null = !running && !task.chat && task.summary
    ? { text: task.summary, failed: settled && !succeeded(task.status), reply: !settled }
    : null;
  const progress = childProgress(tree).get(task.id);
  // O que falta chegar são as entregas em aberto; até elas carregarem, as filhas que não acabaram.
  const deliveries = useDeliveries(task.id, task.status === "waiting").data;
  const pending = deliveries ? openDeliveries(deliveries) : progress ? progress.total - progress.settled : 0;
  const labels = useMemo(() => new Map(tree.map((other) => [other.id, taskName(other)])), [tree]);
  const activeBelow = below.filter((other) => !isSettled(other.status)).length;
  const showResult = () => {
    const smooth = !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    requestAnimationFrame(() =>
      document.getElementById(RESULT_ID)?.scrollIntoView({ block: "start", behavior: smooth ? "smooth" : "auto" }),
    );
  };
  const spent = costText(taskParts(task), useCostDisplay());
  const target = { kind: "task" as const, task };
  // A rota de cancelar alcança as subtarefas: com alguma ativa, o botão diz isso e pergunta antes.
  const cancelButton = activeBelow > 0 || (!running && !settled) ? (
    <Confirm
      trigger={<><SquareIcon aria-hidden /> {t("task.cancelAll")}</>}
      triggerClassName="text-failed"
      disabled={false}
      title={t("task.cancelAllTitle")}
      // Sem subtarefa ativa, "0 subtarefas ativas também são interrompidas" não diz nada.
      description={activeBelow > 0 ? t("task.cancelAllDescription", { count: activeBelow }) : t("task.cancelAllNoActive")}
      confirm={t("task.cancelAll")}
      destructive
      onConfirm={() => runAction("task.cancel", target, "button")}
    />
  ) : (
    <ActionButton id="task.cancel" target={target} className="text-failed">
      <SquareIcon aria-hidden /> {t("task.cancel")}
    </ActionButton>
  );
  const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none";
  const iconButton = HEADER_ICON_BUTTON;

  return (
    <SubtaskScope value={openBeside}>
    <SubagentScope scope={subagents.scope} moved={subagents.moved}>
    <McpAppConversation value={apps}>
    <section aria-label={task.chat ? t("chat.screen") : undefined} className="flex h-full min-h-0 min-w-0 flex-1 flex-col">
      <div className="av-chat-layout relative flex h-full min-h-0 min-w-0">
      {/* Coluna `minmax(0,1fr)`: o campo segue a largura do transcript via `--av-transcript-w` sem redesenhar no arrasto. */}
      <div ref={columnHost} className="av-chat-reading grid min-h-0 min-w-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,max-content)_minmax(min(20%,4rem),1fr)_minmax(0,max-content)]">
      {/*
        Uma linha só: título, estado e ações. Quem é o agent, o id e de onde veio a tarefa ficam no painel de
        detalhes; linha do tempo, comunicação e resumo, nas abas dele. A conversa ganha a altura.
      */}
      <ConversationHeader
        top={<TaskWorkTrail task={task} />}
        lead={<span className="flex items-center gap-1.5"><TaskFace task={task} size="md" status={task.status} /><TaskCli task={task} /></span>}
        title={<>
          <TaskMenu task={task}><h1 title={splitScreen(task.prompt).text} className="min-w-0 flex-[1_1_10rem] truncate text-base font-semibold">
            {taskHeading(task)}
          </h1></TaskMenu>
          <RenameTaskButton task={task} />
        </>}
        status={<>
            <span className="inline-flex items-center gap-1.5">
              {/* Entre um turno e outro, um chat não está "concluído": está à espera da próxima mensagem. */}
              <ConversationState task={task} led={led} quiet={archived || task.chat} className="text-sm" />
              {task.status === "waiting" && progress && (
                <span className="text-waiting text-sm tabular-nums">{t("task.childProgress", { done: progress.settled, total: progress.total })}</span>
              )}
            </span>
            <ClosedBadge task={task} />
            <PinButton task={task} />
            <BotOriginBadge task={task} />
            <WorkflowOriginBadge task={task} />
            <WaitReason task={task} className="text-sm" />
            <StartNowButton task={task} />
            <StallBadge task={task} className="text-sm" />
            <QuestionBadge task={task} className="text-sm" />
            <span className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
              <code className="min-w-0 truncate font-mono" title={agentDir(task)}>{basename(agentDir(task))}</code>
              <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>
              {spent && <span className="tabular-nums">{spent}</span>}
            </span>
            {result && !result.reply && (
              <Button onClick={showResult} className={cx(ghost, result.failed ? "text-failed" : "text-completed")}>
                <ArrowDownIcon aria-hidden /> {t(result.failed ? "task.goToReason" : "task.goToResult")}
              </Button>
            )}
        </>}
        // Ações e botões de exibição num grupo só (o do cabeçalho): quebram juntos, sem uma linha a mais.
        actions={<>
          <PluginChat key={task.id} task={task.id}
            insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
            submit={readOnly ? undefined : chat.send} />
          <PluginChatHeader key={`hdr-${task.id}`} task={task.id}
            insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
            submit={readOnly ? undefined : chat.send} />
          {worktree && <ReviewDialog task={task} worktree={worktree} />}
          {(running ? inTerminal : !archived && task.session_id && !worktreeClosed) && (
            <OpenTerminalButton
              target={{ agent: task.agent, cwd: worktree?.dir ?? task.cwd, session_id: task.session_id, task_id: task.id }}
            />
          )}
          {inTerminal && <span className="text-muted-fg text-sm" role="status">{t("task.inTerminal")}</span>}
          {/* Rodando sem subtarefas ativas, parar fica ao lado de Enviar (Esc); aqui só o "Cancelar tudo", que pergunta. */}
          {(running ? activeBelow > 0 : !archived && !settled) && cancelButton}
          {/* Encerrar fica no "Mais"; reabrir ou desfazer continua à vista. */}
          {task.closed_at && <CloseTaskButton key={task.id} task={task} />}
          {/* As menos usadas ficam no "Mais"; cada uma só aparece quando vale para a conversa. */}
          <MoreActions task={task} kept={!!kept} />
        </>}
        // O que a tela mostra: detalhe da conversa, arquivos e o painel ao lado.
        view={<>
            <TranscriptLevelMenu />
            <Button aria-label={t("conversationNav.find")} title={t("conversationNav.find")}
              onClick={() => runAction("conversation.find", undefined, "button")} className={iconButton}>
              <SearchIcon aria-hidden />
            </Button>
            <Button
              ref={filesTrigger}
              aria-expanded={filesOpen}
              aria-controls="task-files"
              aria-label={t("taskFiles.title")}
              title={t("taskFiles.title")}
              onClick={() => setFilesOpen(!filesOpen)}
              className={iconButton}
            >
              <FolderOpenIcon aria-hidden />
            </Button>
            <Button
              ref={detailsTrigger}
              aria-expanded={detailsOpen}
              aria-controls="task-details"
              aria-label={t(detailsOpen ? "layout.hideDetails" : "layout.showDetails")}
              title={t(detailsOpen ? "layout.hideDetails" : "layout.showDetails")}
              onClick={() => setDetailsOpen(!detailsOpen)}
              className={iconButton}
            >
              <PanelRightIcon aria-hidden />
            </Button>
        </>}
      >
        {kept && <KeptWorkNotice remote={kept} />}
        <ConversationNotices task={task} />
        <PluginChatBanner task={task.id}
          insert={(text) => update((state) => ({ ...state, message: [state.message, text].filter(Boolean).join("\n\n") }))}
          submit={readOnly ? undefined : chat.send} />
      </ConversationHeader>

      <FilesSplit
        open={filesOpen}
        main={<EditorSplit files={files}>
          <ConversationScroll viewportRef={transcriptViewport} onScroll={reading.onScroll} controller={scrollController}
            overlay={<ConversationNavigator task={task} tree={tree} messages={chat.messages} running={liveRunning}
              viewport={scroller} newFrom={newFrom} notice={news.notice} onDismissNotice={news.dismiss} onSubtask={openSubtask} />}>
            <EarlierConversation task={task} open={earlierOpen} onOpenChange={setEarlierOpen} />
            <MessageDraft cwd={task.cwd} update={readOnly ? undefined : update}>
              <RewindScope task={readOnly ? undefined : task} update={update}>
              <MessageActions key={task.id} task={task.id}>
                <TaskFileLinks task={task}>
                  <SelectionActions task={task} onQuoted={focusComposer} />
                  <CallInStatusLine value={callInLine}>
                  <LiveTranscript windowed newFrom={newFrom} openAt={reading.openAt} streaming={running} seq={chat.seq} messages={chat.messages} running={liveRunning} result={result} taskId={task.id} roots={taskRoots(task)} runDir={runDir(task)}
                    taskLabel={(id) => labels.get(id)} taskFace={(id) => subtaskFace(tree, id)} face={<TaskFaceLine task={task} />} awaiting={task.status === "waiting" ? pending : 0}
                    permissionDock={!archived} extras={bots.extras} />
                  </CallInStatusLine>
                </TaskFileLinks>
              </MessageActions>
              </RewindScope>
            </MessageDraft>
          </ConversationScroll>
        </EditorSplit>}
        files={
          <FilesPanel
            files={files}
            onClose={() => {
              setFilesOpen(false);
              filesTrigger.current?.focus();
            }}
          />
        }
      />

      {archived ? <ClosedNotice /> : kept === null && <Composer
        task={task}
        // Arquivos e editor podem remontar a conversa. O formulário fica fora das divisórias.
        columnWidth="var(--av-transcript-w, 100%)"
        inputRef={composer}
        answering={answering}
        startup={chat.startup}
        line={turnLine}
        history={chat.history}
        lastRequest={chat.lastRequest}
        closed={worktreeClosed}
        onSend={(...args) => {
          news.caughtUp();
          scrollToEnd();
          return chat.send(...args);
        }}
        messages={chat.messages}
        continuing={bots.continuing}
        onContinuingChange={bots.setContinuing}
      />}
      </div>

      {subagents.opened ? (
        <SubagentPanel key={subagents.opened.key} task={task} row={subagents.opened} onClose={subagents.close} />
      ) : subtask ? (
        <SubtaskPanel key={subtask.id} task={subtask} onClose={() => { setBeside(undefined); scroller?.focus({ preventScroll: true }); }} />
      ) : detailsOpen && (
        <TaskSidePanel
          id="task-details"
          label={t("chat.details")}
          task={task}
          messages={chat.messages}
          events={events}
          tree={tree}
          onClose={() => {
            setDetailsOpen(false);
            detailsTrigger.current?.focus();
          }}
        />
      )}
      </div>
    </section>
    </McpAppConversation>
    </SubagentScope>
    </SubtaskScope>
  );
}

/** Ações menos usadas da conversa, num menu só; quem executa (e abre os diálogos) é o `TaskActionHost`. */
function MoreActions({ task, kept }: { task: Task; /** Sem conversa aqui, as ações que a continuam ou repetem não fazem sentido. */ kept: boolean }) {
  const { t } = useTranslation();
  const target = { kind: "task" as const, task };
  return (
    <Menu>
      <MenuTrigger aria-label={t("task.more")} title={t("task.more")} className={HEADER_ICON_BUTTON}>
        <EllipsisIcon aria-hidden />
      </MenuTrigger>
      <MenuContent className="min-w-60">
        <PluginMenuItems source={{ task: task.id }} />
        {!task.closed_at && <ActionMenuItem id="task.toggleClosed" target={target} className=""
          hint={task.status === "review" ? t("taskClose.reviewFirst") : undefined} />}
        {[...(kept ? [] : ["task.promote", "task.retry", "task.edit", "task.continue", "task.handoff", "task.aside", "task.fork", "task.compare"]), "task.comment", "task.openEditor", "task.copyPrompt", "task.copyId"].map((id) =>
          <ActionMenuItem key={id} id={id} target={target} className="" />)}
        <MenuSub>
          <MenuSubTrigger>
            <FileTextIcon aria-hidden className="size-3.5" /> {t("export.menu")}
          </MenuSubTrigger>
          <MenuSubContent className="min-w-56">
            <ExportItems task={task} />
          </MenuSubContent>
        </MenuSub>
        <MenuSeparator />
        <ActionMenuItem id="task.delete" target={target} />
      </MenuContent>
    </Menu>
  );
}
