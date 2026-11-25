import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { CircleXIcon, EyeOffIcon, SendIcon } from "lucide-react";
import { AGENT_LABEL, type AgentMessage } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { messageTime, pendingReason, useCommsPending, type PendingReason } from "@/lib/comms";
import { count, relative, shortId } from "@/lib/format";
import { useProjectSessions } from "@/lib/sessions";
import { useUserSettings } from "@/lib/settings-context";
import { useNow } from "@/hooks/use-now";
import { cx } from "@/lib/cx";
import { BrandDot } from "./StatusBadge";

const ROWS = 5;
const REASON_ICON = { failed: CircleXIcon, undelivered: SendIcon, unread: EyeOffIcon } as const;

/** Bloco da visão geral: mensagens entre agents que falharam, não chegaram ou chegaram sem leitura. */
export function CommsPendingPanel() {
  const { t } = useTranslation();
  const days = Number(useUserSettings().commsPendingDays);
  const pending = useCommsPending(days);
  const now = useNow(60_000);
  const sessions = useProjectSessions().data?.sessions ?? [];
  const titles = new Map(sessions.map((s) => [`${s.agent}:${s.id}`, s.title]));
  const list = (pending.data ?? []).flatMap((m) => {
    const reason = pendingReason(m);
    return reason ? [{ message: m, reason }] : [];
  });
  const title = t("home.commsPending");
  return (
    <section aria-label={title} className="min-w-0">
      <h2 className="flex items-baseline gap-2 text-sm font-semibold">
        {title}
        {list.length > 0 && <span className="text-muted-fg font-normal tabular-nums">{count(list.length)}</span>}
      </h2>
      <p className="text-muted-fg mt-0.5 text-xs">{t("home.commsPendingHint", { count: days })}</p>
      {pending.isError ? (
        <p role="alert" className="text-failed mt-2 text-sm">{t("home.commsPendingError")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg border-line mt-2 rounded-lg border border-dashed px-3 py-4 text-sm">
          {pending.isPending ? t("comms.loading") : t("home.commsPendingEmpty")}
        </p>
      ) : (
        <ul className="mt-2 flex flex-col gap-1.5">
          {list.slice(0, ROWS).map(({ message, reason }) => (
            <PendingRow
              key={message.id}
              message={message}
              reason={reason}
              now={now}
              title={message.from?.kind === "session" ? (titles.get(`${message.from.agent}:${message.from.id}`) ?? null) : null}
            />
          ))}
        </ul>
      )}
    </section>
  );
}

function PendingRow({ message, reason, now, title }: {
  message: AgentMessage;
  reason: PendingReason;
  now: number;
  title: string | null;
}) {
  const { t } = useTranslation();
  const Icon = REASON_ICON[reason];
  const from = message.from;
  const at = messageTime(message);
  const fromText = title || (from
    ? t(from.kind === "task" ? "comms.task" : "comms.session", { id: shortId(from.id) })
    : (message.from_name ?? t("comms.unknown")));
  const to = message.to_name ?? (message.to ? shortId(message.to.id) : t("comms.unknown"));
  return (
    <li className="border-line flex flex-col gap-1 rounded-lg border px-3 py-2 text-sm">
      <div className="flex min-w-0 items-center gap-2">
        <span className={cx("inline-flex shrink-0 items-center gap-1 text-xs font-medium", reason === "failed" ? "text-failed" : "text-queued")}>
          <Icon aria-hidden className="size-3.5" />
          {t(`comms.pending.${reason}`)}
        </span>
        {from?.kind === "session" && <BrandDot brand={AGENT_BRAND[from.agent]} />}
        {from?.kind === "session" ? (
          <Link
            to="/sessions/$agent/$sessionId"
            params={{ agent: from.agent, sessionId: from.id }}
            className="min-w-0 truncate"
          >
            <span className="sr-only">{AGENT_LABEL[from.agent]}: </span>
            {fromText}
          </Link>
        ) : from?.kind === "task" ? (
          <Link to="/tasks/$taskId" params={{ taskId: from.id }} search={(s) => s} className="min-w-0 truncate">{fromText}</Link>
        ) : (
          <span className="min-w-0 truncate">{fromText}</span>
        )}
        <span className="text-muted-fg min-w-0 truncate text-xs">{t("comms.pending.to", { name: to })}</span>
        {at && <span className="text-muted-fg ms-auto shrink-0 text-xs">{relative(at, now)}</span>}
      </div>
      {message.content === "encrypted" ? (
        <p className="text-muted-fg truncate text-xs">{t("comms.encrypted")}</p>
      ) : message.body ? (
        <p className="text-muted-fg truncate text-xs" title={message.body}>{message.body}</p>
      ) : null}
    </li>
  );
}
