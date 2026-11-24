import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { AgentChip } from "@/components/StatusBadge";
import { OpenTerminalButton } from "@/components/TerminalView";
import { Transcript } from "@/components/Transcript";
import { hasDesktopSessionApi, useProjectSessions, useSessionConversation } from "@/lib/sessions";

export function SessionView({ agent, sessionId }: { agent: string; sessionId: string }) {
  const { t, i18n } = useTranslation();
  const list = useProjectSessions();
  const session = list.data?.sessions.find((item) => item.id === sessionId && item.agent === agent);
  const conversation = useSessionConversation(session);

  if (!session) {
    const message = !hasDesktopSessionApi()
      ? t("session.desktopRequired")
      : list.isLoading
        ? t("session.loading")
        : list.isError
          ? t("session.historyError")
          : t("session.notFound");
    return <p role={list.isError ? "alert" : "status"} className="text-muted-fg p-8 text-sm">{message}</p>;
  }

  const updatedAt = new Date(session.updated_at_ms);
  return (
    <section aria-labelledby="session-title" className="min-h-0 min-w-0 overflow-y-auto overscroll-y-contain">
      <header className="border-line space-y-3 border-b px-4 py-4 md:px-8">
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <AgentChip agent={session.agent} />
          <span className="text-muted-fg">{t(session.archived ? "session.archived" : "session.local")}</span>
          {session.cwd && (
            <span className="ml-auto">
              <OpenTerminalButton target={{ agent: session.agent, cwd: session.cwd, session_id: session.id }} />
            </span>
          )}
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
      </header>
      <div className="mx-auto w-full max-w-5xl space-y-4 px-4 py-5 md:px-8">
        <h2 className="text-sm font-semibold">{t("task.conversation")}</h2>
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
          ? <Transcript messages={conversation.data} running={false} showTechnical={false} />
          : <p className="text-muted-fg text-sm">{t("session.empty")}</p>)}
      </div>
    </section>
  );
}
