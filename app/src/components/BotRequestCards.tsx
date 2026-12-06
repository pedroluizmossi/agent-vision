import { useMemo } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { isSettled, type Task } from "@/api";
import { useBots, useTaskTree } from "@/lib/daemon";
import { EntityAvatar } from "./EntityAvatar";
import { StatusDot } from "./StatusBadge";

/** Quantos pedidos a bots a conversa mostra de uma vez: os mais novos. */
const SHOWN = 3;

/**
 * Os pedidos a bots feitos nesta conversa (`@bot`, issue #57): as execuções que nasceram como subtarefas dela, com o
 * andamento ao vivo e o link da tarefa. O resultado de cada uma volta à conversa pela entrega do daemon (ADR 0022);
 * o cartão só mostra.
 */
export function BotRequestCards({ task }: { task: Task }) {
  const { t } = useTranslation();
  const tree = useTaskTree(task).data;
  const requests = useMemo(
    () =>
      (tree ?? [])
        .filter((other) => other.parent_id === task.id && other.meta?.["bot.id"])
        .sort((a, b) => a.created_at.localeCompare(b.created_at))
        .slice(-SHOWN),
    [tree, task.id],
  );
  const bots = useBots(requests.length > 0).data;
  if (!requests.length) return null;
  return (
    <ul aria-label={t("bots.request.list")} className="flex flex-col gap-1">
      {requests.map((run) => {
        const id = run.meta?.["bot.id"];
        const bot = bots?.find((b) => b.id === id);
        const name = bot?.name ?? run.meta?.["bot.name"] ?? t("botOrigin.unknownBot");
        return (
          <li key={run.id} className="border-line bg-muted flex min-w-0 items-center gap-2 rounded-md border px-2 py-1.5 text-sm">
            <EntityAvatar avatar={bot?.avatar} name={name} size="xs" />
            <span className="min-w-0 flex-1 truncate">
              <span className="font-medium">{t("bots.request.title", { bot: name })}</span>
              {run.title && <span className="text-muted-fg"> · {run.title.replace(`${name}: `, "")}</span>}
            </span>
            <span className="text-muted-fg inline-flex shrink-0 items-center gap-1.5 text-xs">
              <StatusDot status={run.status} />
              {t(isSettled(run.status) ? "bots.request.done" : "bots.request.working", { status: t(`task.status.${run.status}`) })}
            </span>
            <Link to="/tasks/$taskId" params={{ taskId: run.id }} className="text-xs underline-offset-2 hover:underline">
              {t("bots.request.open")}
            </Link>
          </li>
        );
      })}
    </ul>
  );
}
