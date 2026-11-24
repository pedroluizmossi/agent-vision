import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { RotateCwIcon } from "lucide-react";
import { AGENT_LABEL } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { hasDesktopSessionApi, listSessions } from "@/lib/sessions";

const filters = [
  { value: "all", label: "Todas" },
  { value: "claude_code", label: AGENT_LABEL.claude_code },
  { value: "codex", label: AGENT_LABEL.codex },
] as const;

const dateFormat = new Intl.DateTimeFormat("pt-BR", { dateStyle: "short", timeStyle: "short" });

export function SessionsPage() {
  const [filter, setFilter] = useState("all");
  const desktop = hasDesktopSessionApi();
  const query = useQuery({
    queryKey: ["local-sessions"],
    queryFn: listSessions,
    enabled: desktop,
    staleTime: 15_000,
    refetchOnWindowFocus: true,
  });
  const sessions = query.data?.sessions ?? [];
  const visible = sessions.filter((session) => filter === "all" || session.agent === filter);
  const unreadable = query.data?.unreadable ?? 0;

  return (
    <main className="min-h-0 flex-1 overflow-y-auto">
      <section className="mx-auto w-full max-w-5xl px-4 py-6 md:px-8" aria-labelledby="sessions-title">
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <h1 id="sessions-title" className="text-xl font-semibold">Sessões locais</h1>
          {desktop && (
            <Button onClick={() => query.refetch()} disabled={query.isFetching}>
              <RotateCwIcon aria-hidden className="size-4" />
              Atualizar sessões
            </Button>
          )}
        </div>

        {desktop ? (
          <>
            <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
              <SegmentedControl
                aria-label="Filtrar sessões"
                value={filter}
                onValueChange={(value) => value && setFilter(value)}
              >
                <SegmentedControlIndicator />
                {filters.map(({ value, label }) => (
                  <SegmentedControlItem key={value} value={value}>{label}</SegmentedControlItem>
                ))}
              </SegmentedControl>
              {query.data && (
                <p role="status" className="text-muted-fg text-sm tabular-nums">
                  {visible.length} {visible.length === 1 ? "sessão" : "sessões"}
                </p>
              )}
            </div>

            {query.isPending && <p role="status" className="text-muted-fg text-sm">Carregando sessões…</p>}
            {query.isError && <p role="alert" className="text-danger text-sm">Não foi possível carregar o histórico local.</p>}
            {unreadable > 0 && (
              <p role="status" className="mb-4 text-muted-fg text-sm">
                Alguns arquivos ou diretórios do histórico não puderam ser lidos ({unreadable}).
              </p>
            )}
            {query.data && visible.length === 0 && (
              <p className="text-muted-fg rounded-lg border border-line px-4 py-8 text-center text-sm">
                Nenhuma sessão encontrada.
              </p>
            )}
            {visible.length > 0 && (
              <ul aria-label="Sessões encontradas" className="divide-line divide-y rounded-lg border border-line">
                {visible.map((session) => {
                  const updatedAt = new Date(session.updated_at_ms);
                  return (
                    <li key={`${session.agent}:${session.id}`} className="px-4 py-3">
                      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                        <AgentChip agent={session.agent} />
                        {session.archived && <span className="text-muted-fg text-xs">Arquivada</span>}
                        <time className="text-muted-fg ml-auto text-xs tabular-nums" dateTime={updatedAt.toISOString()}>
                          {dateFormat.format(updatedAt)}
                        </time>
                      </div>
                      <p className="mt-1.5 text-sm font-medium break-words">{session.title || "Sessão sem título"}</p>
                      <div className="text-muted-fg mt-1 flex flex-wrap gap-x-3 gap-y-1 text-xs">
                        {session.cwd && <span className="min-w-0 break-all">{session.cwd}</span>}
                        <span className="min-w-0 break-all font-mono">{session.id}</span>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </>
        ) : (
          <p className="text-muted-fg text-sm">Abra o app desktop para consultar o histórico local.</p>
        )}
      </section>
    </main>
  );
}
