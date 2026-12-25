// Os subagentes da CLI na tela de uma tarefa ou chat: quem a conversa e o painel de detalhes consultam para mostrar cada
// um e abrir a conversa dele. Na sessão local não há escopo, e a conversa segue como antes.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import type { UIMessage } from "@tanstack/ai";
import { ChevronRightIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { isIdle, type CliSubagent, type Task, type TaskEvent } from "@/api";
import { useNow } from "@/hooks/use-now";
import { runningBackground } from "@/lib/background";
import { SUBAGENT_DOT, subagentDuration, subagentRows, subagentsOf, useCliSubagents, type SubagentRow } from "@/lib/cli-subagents";
import { COMMS_KEY } from "@/lib/comms";
import { elapsed } from "@/lib/format";
import { conversationSubagents } from "@/lib/subagents";
import { StatusDot } from "./StatusBadge";

export interface Subagents {
  list: CliSubagent[];
  rows: SubagentRow[];
  open: (id: string) => void;
}

const Scope = createContext<Subagents | null>(null);
/** As chamadas cujo trabalho saiu da conversa para os detalhes do subagente, separadas por `\n`. Um texto: só muda com elas. */
const Moved = createContext("");

export const useSubagentScope = () => useContext(Scope);

/** Diz se uma chamada foi feita dentro de um subagente que tem a própria tela, por qualquer nível de `parents`. */
export function useMovedWork(): (id: string, parents: Record<string, string>) => boolean {
  const text = useContext(Moved);
  return useMemo(() => {
    const moved = new Set(text ? text.split("\n") : []);
    return (id, parents) => {
      const seen = new Set<string>();
      for (let parent = parents[id]; parent && !seen.has(parent); parent = parents[parent]) {
        if (moved.has(parent)) return true;
        seen.add(parent);
      }
      return false;
    };
  }, [text]);
}

/** Na URL (`?subagent=`), quando a tela é a da rota: o voltar fecha, e o Ao vivo abre direto. */
export interface SubagentRoute {
  id: string | undefined;
  /** `replace`: sem criar uma volta no histórico. */
  set: (id: string | undefined, replace?: boolean) => void;
}

/** O escopo da conversa de `task` e o subagente aberto. Sem `route`, a escolha fica só nesta tela. */
export function useSubagents(task: Task, messages: ReadonlyArray<UIMessage>, events: TaskEvent[], route?: SubagentRoute) {
  const { list, loaded } = useCliSubagents(task);
  const [local, setLocal] = useState<string>();
  const opened = route ? route.id : local;
  const set: SubagentRoute["set"] = route ? route.set : setLocal;
  // A função da rota é nova a cada desenho; quem lê o escopo não precisa saber.
  const latest = useRef(set);
  latest.current = set;
  const origin = useRef<{ el: Element | null; id: string } | null>(null);
  const open = useCallback((id: string) => {
    origin.current = { el: document.activeElement?.closest("[data-opens-subagent]") ?? null, id };
    latest.current(id);
  }, []);
  const returning = useRef(false);
  const close = useCallback(() => {
    returning.current = true;
    latest.current(undefined);
  }, []);
  // Um id que não é desta tarefa: os links levam a busca de uma tela para a outra. O que já apareceu aqui é dela, mesmo que
  // uma leitura falhe.
  const known = useRef<string>(undefined);
  if (route?.id && list.some((subagent) => subagent.id === route.id)) known.current = route.id;
  const stray = !!route?.id && loaded && known.current !== route.id;
  useEffect(() => { if (stray) latest.current(undefined, true); }, [stray]);
  // Quem criou quem mudou: a aba Comunicação relê.
  const qc = useQueryClient();
  const ids = list.map((subagent) => subagent.id).join(" ");
  useEffect(() => {
    if (ids) void qc.invalidateQueries({ queryKey: [COMMS_KEY], predicate: (q) => String(q.queryKey[2]).startsWith("task:") });
  }, [qc, ids]);

  const { status } = task;
  const running = !isIdle(status);
  const alive = useMemo(() => new Set(runningBackground({ status }, events).map((item) => item.task_id)), [status, events]);
  const calls = useMemo(() => conversationSubagents(messages, running, alive), [messages, running, alive]);
  const scope = useMemo<Subagents>(() => ({ list, rows: subagentRows(calls, list), open }), [calls, list, open]);
  const moved = useMemo(() => calls.filter((call) => subagentsOf(call, list).length > 0).map((call) => call.id).join("\n"), [calls, list]);
  const shown = scope.rows.find((row) => row.subagent && row.subagent.id === opened);
  // Depois que o painel saiu, o foco volta à linha que o abriu. A da lista do painel é outra: acha a nova pelo id.
  const closed = !shown;
  useEffect(() => {
    if (!closed || !returning.current) return;
    returning.current = false;
    const from = origin.current;
    const row = from?.el?.isConnected ? from.el : [...document.querySelectorAll<HTMLElement>("[data-opens-subagent]")]
      .find((el) => el.dataset.opensSubagent === from?.id);
    (row as HTMLElement | undefined)?.focus();
  }, [closed]);
  return { scope, moved, close, opened: shown };
}

export function SubagentScope({ scope, moved = "", children }: { scope: Subagents; moved?: string; children: ReactNode }) {
  return <Scope value={scope}><Moved value={moved}>{children}</Moved></Scope>;
}

/** Tempo de trabalho, andando enquanto ele roda. */
export function SubagentTime({ row, className }: { row: SubagentRow; className?: string }) {
  const now = useNow(row.status === "running" ? 1000 : 60_000);
  const ms = row.subagent && subagentDuration(row.subagent, row.status, now);
  return ms == null ? null : <span className={className}>{elapsed(ms)}</span>;
}

/** Um subagente numa linha: estado, o que foi fazer, tempo e a última ação. O clique abre a conversa dele. */
export function SubagentButton({ row, onOpen }: { row: SubagentRow; onOpen: (id: string) => void }) {
  const { t } = useTranslation();
  const status = SUBAGENT_DOT[row.status];
  const kind = [row.agentType, ...row.names].filter((text) => text && text !== row.title).join(" · ");
  const last = row.subagent?.last?.text;
  return (
    <Button
      data-opens-subagent={row.subagent!.id}
      aria-label={t("subagent.open", { name: row.title })}
      onClick={() => onOpen(row.subagent!.id)}
      className="hover:bg-muted flex h-auto w-full min-w-0 items-start justify-start gap-2 border-transparent bg-transparent px-1 py-1 text-start text-sm font-normal shadow-none"
    >
      <span className="mt-1.5 shrink-0"><StatusDot status={status} /></span>
      <span className="sr-only">{t(`subagent.status.${row.status}`)}: </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex min-w-0 items-baseline gap-2">
          <span className="min-w-0 truncate" title={row.title}>{row.title}</span>
          {kind && <span className="text-muted-fg min-w-0 shrink-[2] truncate font-mono text-xs">{kind}</span>}
          <SubagentTime row={row} className="text-muted-fg ms-auto shrink-0 text-xs tabular-nums" />
        </span>
        {last && <span className="text-muted-fg truncate text-xs" title={last}>{last}</span>}
      </span>
      <ChevronRightIcon aria-hidden className="text-muted-fg mt-1 size-3.5 shrink-0" />
    </Button>
  );
}
