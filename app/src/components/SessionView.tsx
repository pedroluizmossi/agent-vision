import { Button } from "@ui-sdk/react/button";
import { AgentChip } from "@/components/StatusBadge";
import { OpenTerminalButton } from "@/components/TerminalView";
import { Transcript } from "@/components/Transcript";
import { hasDesktopSessionApi, useProjectSessions, useSessionConversation } from "@/lib/sessions";

const dateFormat = new Intl.DateTimeFormat("pt-BR", { dateStyle: "short", timeStyle: "short" });

export function SessionView({ agent, sessionId }: { agent: string; sessionId: string }) {
  const list = useProjectSessions();
  const session = list.data?.sessions.find((item) => item.id === sessionId && item.agent === agent);
  const conversation = useSessionConversation(session);

  if (!session) {
    const message = !hasDesktopSessionApi()
      ? "Abra o app desktop para consultar a conversa local."
      : list.isLoading
        ? "Carregando sessões…"
        : list.isError
          ? "Não foi possível acessar o histórico local."
          : "Sessão não encontrada no histórico local.";
    return <p role={list.isError ? "alert" : "status"} className="text-muted-fg p-8 text-sm">{message}</p>;
  }

  const updatedAt = new Date(session.updated_at_ms);
  return (
    <section aria-labelledby="session-title" className="min-h-0 min-w-0 overflow-y-auto overscroll-y-contain">
      <header className="border-line space-y-3 border-b px-4 py-4 md:px-8">
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <AgentChip agent={session.agent} />
          <span className="text-muted-fg">{session.archived ? "Sessão arquivada" : "Sessão local"}</span>
          {session.cwd && (
            <span className="ml-auto">
              <OpenTerminalButton target={{ agent: session.agent, cwd: session.cwd, session_id: session.id }} />
            </span>
          )}
        </div>
        <h1 id="session-title" className="text-xl font-semibold wrap-break-word">{session.title || "Sessão sem título"}</h1>
        <dl className="flex flex-wrap gap-x-8 gap-y-2 text-sm">
          <div className="min-w-0">
            <dt className="text-muted-fg text-xs">Diretório</dt>
            <dd className="font-mono wrap-break-word">{session.cwd || "Sem projeto"}</dd>
          </div>
          <div>
            <dt className="text-muted-fg text-xs">Última atividade</dt>
            <dd><time dateTime={updatedAt.toISOString()}>{dateFormat.format(updatedAt)}</time></dd>
          </div>
          <div className="min-w-0">
            <dt className="text-muted-fg text-xs">ID da sessão</dt>
            <dd className="font-mono wrap-break-word">{session.id}</dd>
          </div>
        </dl>
      </header>
      <div className="mx-auto w-full max-w-5xl space-y-4 px-4 py-5 md:px-8">
        <h2 className="text-sm font-semibold">Conversa</h2>
        {conversation.isPending && <p role="status" className="text-muted-fg text-sm">Carregando conversa…</p>}
        {conversation.isError && (
          <div className="flex flex-wrap items-center gap-3">
            <p role="alert" className="text-failed text-sm">Não foi possível ler a conversa desta sessão.</p>
            <Button onClick={() => list.refetch().then(() => conversation.refetch())} disabled={list.isFetching || conversation.isFetching}>
              Tentar novamente
            </Button>
          </div>
        )}
        {conversation.data && (conversation.data.length > 0
          ? <Transcript messages={conversation.data} running={false} showTechnical={false} />
          : <p className="text-muted-fg text-sm">Nenhuma mensagem legível nesta sessão.</p>)}
      </div>
    </section>
  );
}
