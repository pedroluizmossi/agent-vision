// Sessões locais das CLIs, com os subagents de cada uma.

import { SessionMenu } from "@/components/menus/SessionMenu";
import { DesktopBadge } from "@/components/DesktopBadge";
import { memo, useEffect, useMemo } from "react";
import { Link, useNavigate, useParams } from "@tanstack/react-router";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { HandIcon, HourglassIcon, MessageSquareIcon } from "lucide-react";
import { AGENT_LABEL, AGENT_SHORT_LABEL, type ActiveSession, type AgentKind, type SessionStats } from "@/api";
import type { ActiveChild } from "@/bindings/core";
import { useNow } from "@/hooks/use-now";
import { useModels } from "@/lib/daemon";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { setSessionAgent, setSubtasksOpen, useSidebarState } from "@/lib/sidebar-state";
import { count, elapsed } from "@/lib/format";
import { sessionKey, useSessionStatsMap, type LocalSession } from "@/lib/sessions";
import { SessionCost } from "@/components/SessionStats";
import { backgroundCount, countPhases, modelLabel, recentSessions, sessionCard, sessionSubagents, sortSessions, type LivePhase } from "@/lib/sidebar-sessions";
import { useUserSettings } from "@/lib/settings-context";
import { SidebarRow } from "@/components/SidebarRow";
import { AgentChip, BrandDot } from "@/components/StatusBadge";
import { EntryMenu, NestedToggle, Section, ShowMore, SidebarDate, SUBTASKS_PREFIX, useLimited } from "./sidebar-parts";

const SESSION_FILTERS = ["all", "claude_code", "codex", "omp", "agy"] as const;

function SessionFilter() {
  const { t } = useTranslation();
  const agent = useSidebarState(s => s.agent);
  return (
    <Select value={agent} onValueChange={(value) => { if (value) setSessionAgent(value); }}
      items={SESSION_FILTERS.map(value => ({ value, label: value === "all" ? t("sidebar.allSessions") : AGENT_SHORT_LABEL[value] }))}>
      <SelectTrigger aria-label={t("sidebar.sessionScope")} title={t("sidebar.sessionScope")}
        className={cx("h-6 min-w-0 max-w-24 gap-1 border-transparent bg-transparent px-1 text-xs shadow-none hover:bg-muted",
          agent === "all" ? "text-muted-fg" : "text-primary bg-primary/10")}>
        <SelectValue className="truncate" />
      </SelectTrigger>
      <SelectContent>
        {SESSION_FILTERS.map(value => (
          <SelectItem key={value} value={value}>
            {value === "all" ? t("sidebar.allSessions") : <><BrandDot brand={AGENT_BRAND[value]} />{AGENT_LABEL[value]}</>}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/**
 * Selo de uma sessão que pertence a uma tarefa do av; leva à tarefa. Fica dentro da opção da
 * sessão, então não deixa o clique escolher a sessão também.
 */
function TaskSessionBadge({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  return (
    <Link
      to="/tasks/$taskId"
      params={{ taskId }}
      search={(s) => s}
      title={t("sidebar.openSessionTask")}
      aria-label={t("sidebar.openSessionTask")}
      onClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => e.stopPropagation()}
      className="border-line text-muted-fg hover:text-fg hover:border-input rounded-pill border px-1.5 no-underline"
    >
      {t("sidebar.taskBadge")}
    </Link>
  );
}

/** Estado de uma sessão viva: bolinha que pulsa rodando, ampulheta em segundo plano, mão levantada aguardando. O texto vai junto. */
function SessionPhaseMark({ phase, background }: { phase: LivePhase; background: number }) {
  const { t } = useTranslation();
  const label = phase === "background"
    ? t("sidebar.sessionPhase.background", { count: background })
    : t(`sidebar.sessionPhase.${phase}`);
  return (
    <span data-phase={phase} title={label} className="inline-flex h-5 w-3.5 shrink-0 items-center justify-center">
      {phase === "running"
        ? <span aria-hidden className="bg-running size-2 animate-pulse rounded-pill motion-reduce:animate-none" />
        : phase === "background"
        ? <HourglassIcon aria-hidden className="text-running size-3.5" />
        : <HandIcon aria-hidden className="text-primary size-3.5" />}
      <span className="sr-only">{label}: </span>
    </span>
  );
}

/** O chip do agent com o nome curto, para sobrar espaço para o modelo na mesma linha. */
function ShortAgentChip({ agent }: { agent: AgentKind }) {
  return (
    <span
      data-brand={AGENT_BRAND[agent]}
      title={AGENT_LABEL[agent]}
      className="text-brand border-brand/40 bg-brand/10 shrink-0 rounded-pill border px-1.5 py-px font-medium"
    >
      {AGENT_SHORT_LABEL[agent]}
    </span>
  );
}

type ModelNames = (agent: AgentKind, id: string) => string;

/**
 * Rótulos dos modelos (`Opus 5.5`, `GPT-6.2-Sol`). Uma consulta por agent, só dos pedidos; o catálogo do
 * Claude Code é por alias e não diz o nome dos ids gravados nas sessões, então nem é consultado.
 */
function useModelNames(agents: ReadonlySet<AgentKind>): ModelNames {
  const codex = useModels("codex", agents.has("codex")).data;
  const omp = useModels("omp", agents.has("omp")).data;
  const agy = useModels("agy", agents.has("agy")).data;
  return useMemo(() => {
    const catalog = { codex, omp, agy } as const;
    return (agent, id) => modelLabel(id, agent === "claude_code" ? undefined : catalog[agent]);
  }, [codex, omp, agy]);
}

function SessionCardBody({ session, live, stats, models }: {
  session: LocalSession;
  live: ActiveSession | undefined;
  stats: SessionStats | undefined;
  models: ModelNames;
}) {
  const { t } = useTranslation();
  const { sessionDetails } = useUserSettings();
  const card = sessionCard(sessionDetails, live, stats);
  const model = card.model ?? (sessionDetails === "full" ? session.desktop?.model : null);
  const modelName = model && models(session.agent, model);
  const date = new Date(session.updated_at_ms).toISOString();
  const tip = card.stats && sessionTip(card.stats, t);
  // A dica repete o modelo e as mensagens, que podem não caber na linha.
  const title = [modelName, card.messages != null && t("sidebar.sessionMessages", { count: card.messages }), tip].filter(Boolean).join(" · ");
  const detailed = model != null || card.messages != null;
  // Parada, a linha de dados é uma só; o que tem estado ou selo pode quebrar, como sempre.
  const oneLine = detailed && !session.desktop && !card.phase && !session.archived && !session.task_id;
  return (
    <span title={title || undefined} className="flex min-w-0 flex-col">
      <SidebarRow
        mark={card.phase && <SessionPhaseMark phase={card.phase} background={backgroundCount(live)} />}
        title={session.title || t("sidebar.untitledSession")}
        metaClassName={cx("gap-x-2 gap-y-1", oneLine ? "whitespace-nowrap" : "flex-wrap")}
        after={<>
          {card.action && <span className="text-muted-fg truncate text-xs" title={card.action}>{card.action}</span>}
          {tip && <span className="sr-only"> {tip}</span>}
        </>}
        meta={<>
        {session.desktop ? <DesktopBadge desktop={session.desktop} /> : detailed ? <ShortAgentChip agent={session.agent} /> : <AgentChip agent={session.agent} />}{" "}
        {session.archived && <span>{t("sidebar.archivedSession")}</span>}
        {session.task_id && <TaskSessionBadge taskId={session.task_id} />}
        {/* Numa linha só, o que não cabe quebra para a linha de baixo da caixa, que é cortada: some inteiro, na
            ordem inversa da prioridade, e o horário (fora da caixa) nunca. O primeiro item, vazio, deixa até o
            item seguinte quebrar. */}
        <span className={oneLine ? "-ms-2 flex h-[1lh] min-w-0 flex-1 flex-wrap content-start gap-x-2 overflow-hidden" : "contents"}>
          {oneLine && <span aria-hidden className="h-[1lh] w-0" />}
          <SessionCost stats={stats} />{" "}
          {card.messages != null && (
            <span className="inline-flex shrink-0 items-center gap-1 tabular-nums">
              <MessageSquareIcon aria-hidden className="size-3" />
              <span aria-hidden>{count(card.messages)}</span>
              <span className="sr-only">{t("sidebar.sessionMessages", { count: card.messages })}</span>
            </span>
          )}{" "}
          {modelName && <span className={oneLine ? "shrink-0" : "min-w-0 truncate"}>{modelName}</span>}
        </span>{" "}
        <span className="ml-auto inline-flex shrink-0 items-center gap-2">
          {card.phase === "background" && <span className="text-running" aria-hidden>{t("sidebar.sessionBackground", { count: backgroundCount(live) })}</span>}
          {card.phase === "waiting" && <span className="text-primary" aria-hidden>{t("sidebar.sessionWaiting")}</span>}
          <SidebarDate iso={date} />
        </span>
        </>}
      />
    </span>
  );
}

/** Um subagent aninhado na sessão que o criou; abre a conversa dele. */
function SubagentOption({ agent, child, models }: { agent: AgentKind; child: ActiveChild; models: ModelNames }) {
  const { t } = useTranslation();
  const title = child.title || t("sidebar.untitledSession");
  const last = child.recent?.at(-1)?.text.trim();
  return (
    <SessionMenu session={{ agent, id: child.id }}><ListboxItem
      value={sessionKey(agent, child.id)}
      data-flip-id={sessionKey(agent, child.id)}
      label={title}
      className="av-sidebar-row ms-4 flex min-w-0 flex-col gap-1 rounded-md text-left"
    >
      <span className="av-sidebar-title text-sm leading-snug font-medium">{title}</span>{" "}
      {last && <span className="text-muted-fg truncate text-xs" title={last}>{last}</span>}{" "}
      <span className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
        {child.model && <span className="min-w-0 truncate" title={child.model}>{models(agent, child.model)}</span>}{" "}
        <SidebarDate iso={child.last_event_at} />
      </span>
    </ListboxItem></SessionMenu>
  );
}

/** Erros de ferramenta, tokens e duração numa linha; `null` sem nenhum deles. */
function sessionTip(stats: SessionStats, t: TFunction): string | null {
  const { input, output, cached = 0, cache_write = 0 } = stats.tokens;
  const span = stats.first_at && stats.last_at ? Date.parse(stats.last_at) - Date.parse(stats.first_at) : NaN;
  const parts = [
    stats.tool_errors > 0 && t("sidebar.sessionToolErrors", { count: stats.tool_errors }),
    input + output + cached + cache_write > 0 &&
      t("sidebar.sessionTokens", { value: `${count(input)} / ${count(cached + cache_write)} / ${count(output)}` }),
    Number.isFinite(span) && t("sidebar.sessionDuration", { value: elapsed(span) }),
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(" · ") : null;
}

const SessionOption = memo(function SessionOption({ session, live, stats, models }: {
  session: LocalSession;
  live: ActiveSession | undefined;
  stats: SessionStats | undefined;
  models: ModelNames;
}) {
  const { t } = useTranslation();
  const title = session.title || t("sidebar.untitledSession");
  const value = sessionKey(session.agent, session.id);
  return (
    <SessionMenu session={session}>
      <div className="av-entry relative min-w-0">
        <ListboxItem
          title={title}
          value={value}
          data-flip-id={value}
          label={title}
          className="av-sidebar-row flex w-full min-w-0 flex-col rounded-md text-left"
        >
          <SessionCardBody session={session} live={live} stats={stats} models={models} />
        </ListboxItem>
        <EntryMenu name={title} />
      </div>
    </SessionMenu>
  );
});

export function SessionItems({ sessions: all, live, label, stateKey }: {
  sessions: LocalSession[];
  live: ReadonlyMap<string, ActiveSession>;
  label: string;
  stateKey: string;
}) {
  const { t: translate } = useTranslation();

  const flip = useFlip<HTMLDivElement>();
  const agent = useParams({ strict: false, select: (p) => p.agent });
  const sessionId = useParams({ strict: false, select: (p) => p.sessionId });
  const navigate = useNavigate();
  // Só para a idade máxima, em dias; os horários das linhas têm relógio próprio.
  const now = useNow(60_000);
  const { sessionMaxAge, sessionDetails } = useUserSettings();
  const maxAge = Number(sessionMaxAge);
  const keep = agent && sessionId ? { agent, id: sessionId } : undefined;
  const { visible: recent, hidden } = recentSessions(all, maxAge, now, keep, live);
  // As vivas vêm antes do corte da página: nenhuma fica atrás de "mostrar mais".
  const sessions = sessionDetails === "compact" ? recent : sortSessions(recent, live);
  const phases = countPhases(sessions, live);
  const expanded = useSidebarState((s) => s.subtasks);
  const childrenOf = (session: LocalSession) => sessionSubagents(sessionDetails, live.get(sessionKey(session.agent, session.id)));
  const isOpen = (session: { agent: string; id: string }) => session.id === sessionId;
  const selected = sessions.findIndex((s) =>
    s.agent === agent && (isOpen(s) || childrenOf(s).some((child) => child.id === sessionId)));
  // Com um subagent aberto na tela, a sessão dele se expande para mostrá-lo.
  const selectedParent = selected >= 0 && !isOpen(sessions[selected]!)
    ? sessionKey(sessions[selected]!.agent, sessions[selected]!.id) : undefined;
  useEffect(() => {
    if (selectedParent) setSubtasksOpen(`session:${selectedParent}`, true);
  }, [selectedParent]);
  const page = useLimited(sessions, selected, phases.running + phases.background + phases.waiting);
  const stats = useSessionStatsMap().data;
  const models = useModelNames(new Set(sessionDetails !== "full" ? [] : page.visible
    .filter((s) => stats?.get(sessionKey(s.agent, s.id))?.models.length || childrenOf(s).some((child) => child.model))
    .map((s) => s.agent)));

  const heading = [
    translate("sidebar.sessionCount", { count: sessions.length }),
    phases.running > 0 && translate("sidebar.sessionsRunning", { count: phases.running }),
    phases.background > 0 && translate("sidebar.sessionsBackground", { count: phases.background }),
    phases.waiting > 0 && translate("sidebar.sessionsWaiting", { count: phases.waiting }),
  ].filter(Boolean).join(" · ");

  return (
    <Section title={heading} stateKey={stateKey} reveal={selected >= 0} action={<SessionFilter />}>
            {sessions.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate("sidebar.noSessions")}</p> : (
              <Listbox
                ref={flip}
                aria-label={translate("sidebar.projectSessions", { name: label })}
                className="task-list"
                value={agent && sessionId ? `${agent}:${sessionId}` : null}
                onValueChange={(value) => {
                  if (typeof value !== "string") return;
                  if (value.startsWith(SUBTASKS_PREFIX)) {
                    const parent = value.slice(SUBTASKS_PREFIX.length);
                    setSubtasksOpen(parent, !expanded[parent]);
                    return;
                  }
                  for (const item of sessions.flatMap((s) => [s, ...childrenOf(s).map((c) => ({ agent: s.agent, id: c.id }))])) {
                    if (sessionKey(item.agent, item.id) !== value) continue;
                    void navigate({ to: "/sessions/$agent/$sessionId", params: { agent: item.agent, sessionId: item.id }, search: (s) => s });
                    return;
                  }
                }}
              >
                {page.visible.flatMap((session) => {
                  const key = sessionKey(session.agent, session.id);
                  const children = childrenOf(session);
                  const open = !!expanded[`session:${key}`];
                  const items = [
                    <SessionOption key={key} session={session} live={live.get(key)} stats={stats?.get(key)} models={models} />,
                  ];
                  if (children.length > 0) {
                    items.push(
                      <NestedToggle
                        key={`${SUBTASKS_PREFIX}${key}`}
                        value={`${SUBTASKS_PREFIX}session:${key}`}
                        name={translate(open ? "sidebar.hideSubagents" : "sidebar.showSubagents", { count: children.length })}
                        total={children.length}
                        text={translate("sidebar.subagentCount", { count: children.length })}
                        open={open}
                      />,
                    );
                    if (open) items.push(...children.map((child) => <SubagentOption key={child.id} agent={session.agent} child={child} models={models} />));
                  }
                  return items;
                })}
              </Listbox>
            )}
            <ShowMore {...page} />
        {hidden > 0 && <p className="text-muted-fg px-1 text-xs">{translate("sidebar.oldSessionsHidden", { count: hidden, days: maxAge })}</p>}
    </Section>
  );
}
