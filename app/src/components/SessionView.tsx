import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { FolderOpenIcon } from "lucide-react";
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
import { SessionStatsPanel } from "@/components/SessionStats";
import { SummaryPanel } from "@/components/SummaryPanel";
import { EditorSplit, FilesPanel, FilesSplit, useProjectFiles } from "@/components/TaskFiles";
import { Transcript } from "@/components/Transcript";
import { agentLinks, useCommsView } from "@/lib/comms";
import { useProjects } from "@/lib/daemon";
import { useLocalSession, useSessionConversation } from "@/lib/sessions";

/** Projeto cadastrado que contém `cwd` (o mais específico, se houver projetos aninhados). */
export function projectOfDir(projects: Project[] | undefined, cwd: string | null) {
  if (!cwd || !projects) return undefined;
  const inside = (path: string) => cwd === path || cwd.startsWith(path.endsWith("/") ? path : `${path}/`);
  return projects.filter((p) => inside(p.path)).sort((a, b) => b.path.length - a.path.length)[0];
}

type SessionViewMode = "conversation" | "comms" | "summary";

export function SessionView({ agent, sessionId }: { agent: string; sessionId: string }) {
  const { t, i18n } = useTranslation();
  const found = useLocalSession(agent as AgentKind, sessionId);
  const { list, session } = found;
  const conversation = useSessionConversation(session);
  const projects = useProjects();
  const project = projectOfDir(projects.data, session?.cwd ?? null);
  // O estado do painel é do projeto: sessões do mesmo projeto veem os mesmos arquivos.
  const files = useProjectFiles(project);
  const { workspace: { filesOpen }, update } = files;
  const filesTrigger = useRef<HTMLButtonElement>(null);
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

  const updatedAt = new Date(session.updated_at_ms);
  const conversationView = (
    <div className="flex min-h-0 min-w-0 flex-col">
    {/* Fica fora da rolagem: a troca de vista não some quando a conversa rola. */}
    <div className="border-line shrink-0 border-b">
      <div className="mx-auto w-full max-w-5xl px-4 py-2 md:px-8">
        <h2 className="sr-only">{t(`session.view.${view}`)}</h2>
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
      </div>
    </div>
    <div ref={setScroller} className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-y-contain">
      <div className="mx-auto w-full max-w-5xl space-y-4 px-4 py-5 md:px-8">
        {view === "summary" ? (
          <SummaryPanel target={{ kind: "session", agent: session.agent, session_id: session.id }} title={session.title || t("session.untitled")} />
        ) : view === "comms" ? (
          <CommsPanel node={{ kind: "session", agent: session.agent, id: session.id }} />
        ) : <>
        {conversation.isPending && <p role="status" className="text-muted-fg text-sm">{t("session.conversationLoading")}</p>}
        {conversation.isError && (
          <div className="flex flex-wrap items-center gap-3">
            <p role="alert" className="text-failed text-sm">{t("session.conversationError")}</p>
            <Button onClick={() => list.refetch().then(() => conversation.refetch())} disabled={list.isFetching || conversation.isFetching}>
              {t("session.retry")}
            </Button>
          </div>
        )}
        {conversation.data && (conversation.data.length > 0
          ? <Transcript key={`${session.agent}:${session.id}`} messages={conversation.data} running={false} showTechnical={false} agentLink={agentLink} />
          : <p className="text-muted-fg text-sm">{t("session.empty")}</p>)}
        </>}
      </div>
    </div>
    </div>
  );
  return (
    <section aria-labelledby="session-title" className="grid min-h-0 min-w-0 grid-rows-[minmax(0,max-content)_minmax(min(20%,4rem),1fr)]">
      <header className="border-line min-h-0 space-y-3 overflow-y-auto overscroll-y-contain border-b px-4 py-4 md:px-8">
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <AgentChip agent={session.agent} />
          <span className="text-muted-fg">{t(session.archived ? "session.archived" : "session.local")}</span>
          <span className="ml-auto flex items-center gap-2">
            {project && (
              <Button
                ref={filesTrigger}
                aria-expanded={filesOpen}
                aria-controls="task-files"
                onClick={() => update((state) => ({ ...state, filesOpen: !state.filesOpen }))}
              >
                <FolderOpenIcon aria-hidden /> {t("taskFiles.title")}
              </Button>
            )}
            <SessionExport session={session} />
            {session.cwd && project && (
              <ContinueSessionDialog agent={session.agent} sessionId={session.id} cwd={session.cwd} />
            )}
            {session.cwd && (
              <OpenTerminalButton target={{ agent: session.agent, cwd: session.cwd, session_id: session.id }} />
            )}
          </span>
        </div>
        <h1 id="session-title" className="text-xl font-semibold wrap-break-word">{session.title || t("session.untitled")}</h1>
        <dl className="flex flex-wrap gap-x-8 gap-y-2 text-sm">
          <div className="min-w-0">
            <dt className="text-muted-fg text-xs">{t("task.directory")}</dt>
            <dd className="font-mono wrap-break-word">{session.cwd || t("session.noProject")}</dd>
          </div>
          <div>
            <dt className="text-muted-fg text-xs">{t("session.lastActivity")}</dt>
            <dd><time dateTime={updatedAt.toISOString()}>{updatedAt.toLocaleString(i18n.resolvedLanguage, { dateStyle: "short", timeStyle: "short" })}</time></dd>
          </div>
          <div className="min-w-0">
            <dt className="text-muted-fg text-xs">{t("session.id")}</dt>
            <dd className="font-mono wrap-break-word">{session.id}</dd>
          </div>
        </dl>
        <SessionStatsPanel agent={session.agent} sessionId={session.id} />
      </header>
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
    </section>
  );
}
