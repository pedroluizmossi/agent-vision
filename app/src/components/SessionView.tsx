import { SessionMenu } from "@/components/menus/SessionMenu";
import { DesktopBadge } from "./DesktopBadge";
import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { FolderOpenIcon, PanelRightIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useStickToBottom } from "@/hooks/use-stick-to-bottom";
import { CommsPanel } from "@/components/CommsPanel";
import type { AgentKind, Project } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { OpenTerminalButton } from "@/components/OpenTerminalButton";
import { ContinueSessionDialog } from "@/components/ContinueSessionDialog";
import { SessionExport } from "@/components/SessionExport";
import { ConversationHeader, HEADER_ICON_BUTTON as iconButton } from "@/components/ConversationHeader";
import { SessionDetails } from "@/components/SessionDetails";
import { MessageDraft } from "./PluginSurfaces";
import { ProposalFolder } from "@/components/ServiceProposal";
import { SummaryPanel } from "@/components/SummaryPanel";
import { EditorSplit, FilesPanel, FilesSplit, useProjectFiles } from "@/components/TaskFiles";
import { Transcript } from "@/components/Transcript";
import { agentLinks, useCommsView } from "@/lib/comms";
import { useProjects } from "@/lib/daemon";
import { useSessionDetailsOpen } from "@/lib/layout";
import { projectOf } from "@/lib/projects";
import { useLocalSession, useSessionConversation } from "@/lib/sessions";
import { defineControl } from "@/lib/control-actions";

const retryAction = defineControl("sessionView.retry", "session.retry");
const titleAction = defineControl("sessionView.title", "taskFiles.title");
const detailsAction = defineControl("sessionView.details", "contextMenu.actions");


/** Projeto cadastrado que contém `cwd` (o mais específico, se houver projetos aninhados). */
export function projectOfDir(projects: Project[] | undefined, cwd: string | null) {
  return projects ? projectOf(cwd, projects) : undefined;
}

type SessionViewMode = "conversation" | "comms" | "summary";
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
  const view: SessionViewMode = storedView === "comms" || storedView === "summary" ? storedView : "conversation";
  // Os nomes de agents na conversa (`delta`, `team-lead`) viram link pela comunicação da sessão.
  const comms = useCommsView({ kind: "session", agent: (session?.agent ?? agent) as AgentKind, id: sessionId });
  const agentLink = useMemo(() => agentLinks(comms.data), [comms.data]);
  // A conversa se atualiza sozinha (aviso `sessions_changed`): quem está no fim continua no fim.
  const [scroller, setScroller] = useState<HTMLDivElement | null>(null);
  useStickToBottom(scroller, view === "conversation" ? conversation.data : undefined);

  if (!session) {
    const message = found.isLoading
      ? t("session.loading")
      : list.isError
        ? t("session.historyError")
        : t("session.notFound");
    return <p role={list.isError ? "alert" : "status"} className="text-muted-fg p-8 text-sm">{message}</p>;
  }

  const conversationView = (
    <div ref={setScroller} className="min-h-0 min-w-0 overflow-y-auto overscroll-y-contain">
      <div className="mx-auto w-full max-w-5xl space-y-4 px-4 py-5 md:px-8">
        <h2 className="sr-only">{t(`session.view.${view}`)}</h2>
        {view === "summary" ? (
          <SummaryPanel target={{ kind: "session", agent: session.agent, session_id: session.id }} title={session.title || t("session.untitled")} />
        ) : view === "comms" ? (
          <CommsPanel node={{ kind: "session", agent: session.agent, id: session.id }} />
        ) : <>
        {conversation.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("session.conversationLoading")}</p>}
        {conversation.isError && (
          <div className="flex flex-wrap items-center gap-3">
            <p role="alert" className="text-failed text-sm">{t("session.conversationError")}</p>
            <Button {...retryAction.button(() => list.refetch().then(() => conversation.refetch()), { disabled: list.isFetching || conversation.isFetching })}>
              {t("session.retry")}
            </Button>
          </div>
        )}
        {conversation.data && (conversation.data.length > 0
          ? (
            <ProposalFolder value={session.cwd}>
              <MessageDraft cwd={session.cwd ?? ""}>
                <Transcript key={`${session.agent}:${session.id}`} messages={conversation.data} running={false} agentLink={agentLink} roots={[session.cwd]} />
              </MessageDraft>
            </ProposalFolder>
          )
          : <p className="text-muted-fg text-sm">{t("session.empty")}</p>)}
        </>}
      </div>
    </div>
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
          <SessionExport session={session} />
          {session.cwd && project && (
            <ContinueSessionDialog agent={session.agent} sessionId={session.id} cwd={session.cwd} />
          )}
          {session.cwd && (
            <OpenTerminalButton target={{ agent: session.agent, cwd: session.cwd, session_id: session.id }} />
          )}
        </>}
        view={<>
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
            <SegmentedControlItem value="summary">{t("session.view.summary")}</SegmentedControlItem>
          </SegmentedControl>
          {project && (
            <Button
              ref={filesTrigger}
              aria-expanded={filesOpen}
              aria-controls="task-files"
              aria-label={t("taskFiles.title")}
              title={t("taskFiles.title")}
              {...titleAction.button(() => update((state) => ({ ...state, filesOpen: !state.filesOpen })))}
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
            {...detailsAction.button(() => setDetailsOpen(!detailsOpen))}
            className={iconButton}
          >
            <PanelRightIcon aria-hidden />
          </Button>
        </>}
      />
      <div className="relative flex min-h-0 min-w-0">
        <div className="grid min-h-0 min-w-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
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
