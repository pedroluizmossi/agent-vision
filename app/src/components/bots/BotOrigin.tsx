// Quem abriu a tarefa, quando foi um bot ou um agendamento (ADR 0034). Tudo sai da `meta` da tarefa, que já vem no
// cache; o rosto do bot vem da lista de bots (`useBots`, uma consulta só para o app inteiro), e só é pedida quando
// alguma tarefa na tela é de um bot.
import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { CalendarClockIcon } from "lucide-react";
import type { Avatar, Task } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { Meta } from "@/components/DetailMeta";
import { originLabel, taskOrigin, type TaskOrigin } from "@/lib/bot-origin";
import { cx } from "@/lib/cx";
import { useBots } from "@/lib/daemon";
import { validateRootSearch } from "@/router-search";

/** O bot da origem no cache, com o nome gravado na tarefa enquanto a lista não chega (ou se o bot foi apagado). */
function useBotFace(origin: TaskOrigin | null) {
  const { t } = useTranslation();
  const bots = useBots(!!origin?.botId).data;
  const bot = origin?.botId ? bots?.find((b) => b.id === origin.botId) : undefined;
  return { bot, name: bot?.name ?? origin?.botName ?? t("botOrigin.unknownBot") };
}

function Face({ origin, avatar, name, className }: { origin: TaskOrigin; avatar?: Avatar | null; name: string; className?: string }) {
  if (origin.botId) return <EntityAvatar avatar={avatar} name={name} size="xs" className={className} />;
  return (
    <span aria-hidden className={cx("bg-muted text-muted-fg inline-flex size-5 shrink-0 items-center justify-center rounded-sm", className)}>
      <CalendarClockIcon aria-hidden className="size-3" />
    </span>
  );
}

/** A frase de quem abriu ("Aberta pelo bot Revisor: PR #12 aberto"), para o `title` e leitores de tela. */
function useOriginText(origin: TaskOrigin | null) {
  const { t } = useTranslation();
  const face = useBotFace(origin);
  if (!origin) return { ...face, label: "", full: "" };
  const label = originLabel(t, origin, face.name);
  const full = origin.botId ? t("botOrigin.byBot", { bot: face.name, origin: label }) : t("botOrigin.bySchedule", { origin: label });
  return { ...face, label, full };
}

/**
 * As execuções do bot: a aba dele quando ele está na lista carregada; senão (apagado, ou a lista ainda não veio), as
 * tarefas dele em Todas as tarefas, que continuam existindo depois que o bot é apagado.
 */
function BotRunsLink({ botId, known, title, className, children }: {
  botId: string;
  known: boolean;
  title?: string;
  className?: string;
  children: ReactNode;
}) {
  if (known) {
    return <Link to="/bots/$botId" params={{ botId }} search={{ tab: "runs" }} title={title} className={className}>{children}</Link>;
  }
  return <Link to="/tasks" search={(s) => ({ ...validateRootSearch(s), bot: botId })} title={title} className={className}>{children}</Link>;
}

/** Para onde a origem leva: a agenda, para quem veio de um agendamento; senão, as execuções do bot. */
function OriginLink({ origin, known, title, className, children }: { origin: TaskOrigin; known: boolean; title: string; className?: string; children: ReactNode }) {
  if (origin.kind === "schedule" || !origin.botId) {
    return <Link to="/schedules" title={title} className={className}>{children}</Link>;
  }
  return <BotRunsLink botId={origin.botId} known={known} title={title} className={className}>{children}</BotRunsLink>;
}

/** O selo no cabeçalho da tarefa: o rosto do bot e de onde veio, com link para o bot ou para os agendamentos. */
export function BotOriginBadge({ task, className }: { task: Pick<Task, "meta">; className?: string }) {
  const origin = taskOrigin(task);
  if (!origin) return null;
  return <Badge origin={origin} className={className} />;
}

function Badge({ origin, className }: { origin: TaskOrigin; className?: string }) {
  const { bot, name, label, full } = useOriginText(origin);
  return (
    <OriginLink origin={origin} known={!!bot} title={full}
      className={cx(
        "border-line text-muted-fg hover:text-fg hover:border-input inline-flex max-w-72 min-w-0 items-center gap-1.5 rounded-pill border py-0.5 ps-0.5 pe-2 text-xs no-underline",
        className,
      )}>
      <Face origin={origin} avatar={bot?.avatar} name={name} className="rounded-pill" />
      <span className="sr-only">{full}</span>
      <span aria-hidden className="truncate">{label}</span>
    </OriginLink>
  );
}

/**
 * Só o rosto do bot, para linhas e cartões densos (lateral, quadro, mural). O nome e a origem ficam no `title` e para
 * leitores de tela; não é link, para não competir com o link da tarefa na mesma linha.
 */
export function BotMark({ task, className, face }: {
  task: Pick<Task, "meta">;
  className?: string;
  /** Outro rosto no lugar do do bot (o `TaskFace`), mantendo o `title` e o texto para leitores de tela. */
  face?: ReactNode;
}) {
  const origin = taskOrigin(task);
  if (!origin) return null;
  return <Mark origin={origin} className={className} face={face} />;
}

function Mark({ origin, className, face }: { origin: TaskOrigin; className?: string; face?: ReactNode }) {
  const { bot, name, full } = useOriginText(origin);
  return (
    <span title={full} data-bot-mark="" className={cx("inline-flex shrink-0 items-center", className)}>
      {face ?? <Face origin={origin} avatar={bot?.avatar} name={name} />}
      <span className="sr-only">{full}</span>
    </span>
  );
}

/** As linhas de origem no painel de detalhes: o bot e o agendamento, cada um com o link da tela dele. */
export function BotOriginMeta({ task }: { task: Pick<Task, "meta"> }) {
  const origin = taskOrigin(task);
  if (!origin) return null;
  return <OriginMeta origin={origin} />;
}

function OriginMeta({ origin }: { origin: TaskOrigin }) {
  const { t } = useTranslation();
  const { bot, name, label } = useOriginText(origin);
  const link = "hover:text-fg inline-flex min-w-0 items-center gap-1.5 no-underline hover:underline";
  return (
    <>
      {origin.botId && (
        <Meta label={t("botOrigin.bot")} wide value={
          <BotRunsLink botId={origin.botId} known={!!bot} className={link}>
            <EntityAvatar avatar={bot?.avatar} name={name} size="xs" />
            <span className="truncate">{name}</span>
          </BotRunsLink>
        } />
      )}
      <Meta label={t("botOrigin.origin")} wide value={
        origin.kind === "schedule"
          ? <Link to="/schedules" className={link}><span className="truncate">{label}</span></Link>
          : label
      } />
    </>
  );
}
