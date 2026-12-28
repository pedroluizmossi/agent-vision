import { SessionMenu } from "@/components/menus/SessionMenu";
import { DesktopBadge } from "./DesktopBadge";
import { useCallback, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { EllipsisIcon, FolderOpenIcon, PanelRightIcon, SquareTerminalIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuTrigger } from "@ui-sdk/react/menu";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useReadingPoint } from "@/hooks/use-reading-point";
import { useTranscriptWidth } from "@/hooks/use-transcript-width";
import { CommsPanel } from "@/components/CommsPanel";
import type { AgentKind, Project } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { ActionButton, ActionMenuItem } from "@/components/ActionButton";
import { ConversationHeader, HEADER_ICON_BUTTON as iconButton } from "@/components/ConversationHeader";
import { SessionDetails } from "@/components/SessionDetails";
import { MessageDraft } from "./PluginSurfaces";
import { SelectionActions } from "./SelectionActions";
import { ProposalFolder } from "@/components/ServiceProposal";
import { EditorSplit, FilesPanel, FilesSplit, useProjectFiles } from "@/components/TaskFiles";
import { ConversationScroll } from "@/components/ConversationScroll";
import { SessionFileLinks } from "@/components/FileLinks";
import { SessionComposer, SessionOwner } from "@/components/SessionComposer";
import { Transcript } from "@/components/Transcript";
import { TranscriptLevelMenu } from "@/components/TranscriptLevelMenu";
import { agentLinks, useCommsView } from "@/lib/comms";
import { useProjects } from "@/lib/daemon";
import { useSessionDetailsOpen } from "@/lib/layout";
import { projectOf } from "@/lib/projects";
import { useSessionDraftUpdate } from "@/lib/task-workspace";
import { useLocalSession, useSessionConversation } from "@/lib/sessions";

/** Projeto cadastrado que contém `cwd` (o mais específico, se houver projetos aninhados). */
export function projectOfDir(projects: Project[] | undefined, cwd: string | null) {
  return projects ? projectOf(cwd, projects) : undefined;
}

type SessionViewMode = "conversation" | "comms";
const NO_MESSAGES: UIMessage[] = [];

export function SessionView({ agent, sessionId }: { agent: string; sessionId: string }) {
  const { t } = useTranslation();
  const found = useLocalSession(agent as AgentKind, sessionId);
  const { list, session } = found;
  const conversation = useSessionConversation(session);
  const projects = useProjects();
  const project = projectOfDir(projects.data, session?.cwd ?? null);
  // O estado do painel é do projeto: sessões do mesmo projeto veem os mesmos arquivos.
  const files = useProjectFiles(project);
  const { workspace: { filesOpen }, update } = files;
  const filesTrigger = useRef<HTMLButtonElement>(null);
  const detailsTrigger = useRef<HTMLButtonElement>(null);
  const [detailsOpen, setDetailsOpen] = useSessionDetailsOpen();
  const [storedView, setView] = usePersistentState<SessionViewMode>("av.sessionView", "conversation");
  const view: SessionViewMode = storedView === "comms" ? storedView : "conversation";
  // Os nomes de agents na conversa (`delta`, `team-lead`) viram link pela comunicação da sessão.
  const comms = useCommsView({ kind: "session", agent: (session?.agent ?? agent) as AgentKind, id: sessionId });
  const agentLink = useMemo(() => agentLinks(comms.data), [comms.data]);
  const key = `${agent}:${sessionId}`;
  const reading = useReadingPoint(`session:${key}`, conversation.data !== undefined);
  const { host: columnHost, setViewport } = useTranscriptWidth(filesOpen || files.workspace.files.length > 0);
  const setReadingViewport = reading.ref;
  const viewport = useCallback((element: HTMLDivElement | null) => {
    setViewport(element);
    setReadingViewport(element);
  }, [setViewport, setReadingViewport]);
  const updateDraft = useSessionDraftUpdate(agent, sessionId);
  const replying = found.main && !!session?.cwd && !!project && !session.task_id;

  if (!session) {
    const message = found.isLoading
      ? t("session.loading")
      : list.isError
        ? t("session.historyError")
        : t("session.notFound");
    return <p role={list.isError ? "alert" : "status"} className="text-muted-fg p-8 text-sm">{message}</p>;
  }

  const target = { kind: "session" as const, session, projectId: project?.id };
  const conversationView = view === "comms" ? (
    <div className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-y-contain">
      <div className="mx-auto w-full max-w-5xl space-y-4 px-4 py-5 md:px-8">
        <h2 className="sr-only">{t("session.view.comms")}</h2>
        <CommsPanel node={{ kind: "session", agent: session.agent, id: session.id }} />
      </div>
    </div>
  ) : (
    <ConversationScroll key={key} viewportRef={viewport} onScroll={reading.onScroll}>
        {conversation.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("session.conversationLoading")}</p>}
        {conversation.isError && (
          <div className="flex flex-wrap items-center gap-3">
            <p role="alert" className="text-failed text-sm">{t("session.conversationError")}</p>
            <Button onClick={() => list.refetch().then(() => conversation.refetch())} disabled={list.isFetching || conversation.isFetching}>
              {t("session.retry")}
            </Button>
          </div>
        )}
        {conversation.data && (conversation.data.length > 0
          ? (
            <ProposalFolder value={session.cwd}>
              <MessageDraft cwd={session.cwd ?? ""} update={replying ? updateDraft : undefined}>
                <SessionFileLinks cwd={session.cwd} project={project}>
                  <SelectionActions />
                  <Transcript key={key} windowed openAt={reading.openAt} messages={conversation.data} running={false} agentLink={agentLink} roots={[session.cwd]} />
                </SessionFileLinks>
              </MessageDraft>
            </ProposalFolder>
          )
          : <p className="text-muted-fg text-sm">{t("session.empty")}</p>)}
    </ConversationScroll>
  );
  return (
    <section aria-labelledby="session-title" className="grid min-h-0 min-w-0 grid-rows-[minmax(0,max-content)_minmax(min(20%,4rem),1fr)]">
      <ConversationHeader
        lead={session.desktop ? <DesktopBadge desktop={session.desktop} /> : <AgentChip agent={session.agent} />}
        title={
          <SessionMenu session={session}><h1 id="session-title" title={session.title ?? undefined} className="min-w-0 flex-[1_1_10rem] truncate text-base font-semibold">
            {session.title || t("session.untitled")}
          </h1></SessionMenu>
        }
        status={<span className="text-muted-fg text-sm">{t(session.archived ? "session.archived" : "session.local")}</span>}
        actions={<>
          <ActionButton id="session.openTerminal" target={target}>
            <SquareTerminalIcon aria-hidden /> {t("terminal.open")}
          </ActionButton>
          <Menu>
            <MenuTrigger>
              <EllipsisIcon aria-hidden /> {t("task.more")}
            </MenuTrigger>
            <MenuContent className="min-w-60">
              {["session.resume", "session.handoff", "session.copyMarkdown", "session.export", "session.copyId"].map((id) =>
                <ActionMenuItem key={id} id={id} target={target} />)}
            </MenuContent>
          </Menu>
        </>}
        view={<>
          <TranscriptLevelMenu />
          {/* No cabeçalho, fora da rolagem: a troca de vista não some quando a conversa rola nem tira altura do chat. */}
          <SegmentedControl
            aria-label={t("session.view")}
            value={view}
            onValueChange={(value) => value && setView(value as SessionViewMode)}
            className="text-xs"
          >
            <SegmentedControlIndicator />
            <SegmentedControlItem value="conversation">{t("session.view.conversation")}</SegmentedControlItem>
            <SegmentedControlItem value="comms">{t("session.view.comms")}</SegmentedControlItem>
          </SegmentedControl>
          {project && (
            <Button
              ref={filesTrigger}
              aria-expanded={filesOpen}
              aria-controls="task-files"
              aria-label={t("taskFiles.title")}
              title={t("taskFiles.title")}
              onClick={() => update((state) => ({ ...state, filesOpen: !state.filesOpen }))}
              className={iconButton}
            >
              <FolderOpenIcon aria-hidden />
            </Button>
          )}
          <Button
            ref={detailsTrigger}
            aria-expanded={detailsOpen}
            aria-label={t(detailsOpen ? "session.hideDetails" : "session.showDetails")}
            title={t(detailsOpen ? "session.hideDetails" : "session.showDetails")}
            onClick={() => setDetailsOpen(!detailsOpen)}
            className={iconButton}
          >
            <PanelRightIcon aria-hidden />
          </Button>
        </>}
      />
      <div className="relative flex min-h-0 min-w-0">
        <div ref={columnHost} className="av-chat-reading grid min-h-0 min-w-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(min(20%,4rem),1fr)_minmax(0,max-content)]">
          <FilesSplit
            open={filesOpen && !!project}
            main={project ? <EditorSplit files={files}>{conversationView}</EditorSplit> : conversationView}
            files={project && (
              <FilesPanel
                files={files}
                onClose={() => {
                  update((state) => ({ ...state, filesOpen: false }));
                  filesTrigger.current?.focus();
                }}
              />
            )}
          />
          {session.task_id ? <SessionOwner taskId={session.task_id} />
            : replying && <SessionComposer key={key} session={session} project={project} messages={conversation.data ?? NO_MESSAGES} />}
        </div>
        {detailsOpen && (
          <SessionDetails
            session={session}
            messages={conversation.data ?? NO_MESSAGES}
            onClose={() => {
              setDetailsOpen(false);
              detailsTrigger.current?.focus();
            }}
          />
        )}
      </div>
    </section>
  );
}
