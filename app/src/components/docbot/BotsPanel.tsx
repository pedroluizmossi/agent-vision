import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArrowRightIcon, PencilIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { DialogClose } from "@ui-sdk/react/dialog";
import type { Bot } from "@/api";
import { BotDialog } from "@/components/docbot/BotDialog";
import { cx } from "@/lib/cx";
import { useBots, useDeleteBot, useProjects } from "@/lib/daemon";
import { linksSummary } from "@/lib/docbot";

/** Configurações → Bots: os bots de documentação, com os vínculos entre projetos (ADR 0033). */
export function BotsPanel() {
  const { t } = useTranslation();
  const bots = useBots();
  const [editing, setEditing] = useState<Bot | null>(null);
  const [creating, setCreating] = useState(false);
  const list = bots.data ?? [];
  const others = list.filter((b) => b.id !== editing?.id).map((b) => b.name);

  return (
    <section aria-labelledby="bots-title" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id="bots-title" className="text-sm font-medium">{t("docbot.settings.title")}</h3>
          <p className="text-muted-fg text-sm">{t("docbot.settings.description")}</p>
        </div>
        <Button onClick={() => setCreating(true)} className="bg-primary text-primary-fg border-primary shrink-0">
          <PlusIcon aria-hidden className="size-4" /> <span>{t("docbot.settings.new")}</span>
        </Button>
      </div>

      {bots.isError ? (
        <p role="alert" className="text-failed text-sm">{bots.error.message}</p>
      ) : bots.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("docbot.settings.empty")}</p>
      ) : (
        <ul aria-label={t("docbot.settings.list")} className="flex flex-col gap-2">
          {list.map((bot) => <BotCard key={bot.id} bot={bot} onEdit={() => setEditing(bot)} />)}
        </ul>
      )}

      <BotDialog
        open={creating || editing !== null}
        editing={editing}
        others={others}
        onClose={() => { setCreating(false); setEditing(null); }}
      />
    </section>
  );
}

function BotCard({ bot, onEdit }: { bot: Bot; onEdit: () => void }) {
  const { t } = useTranslation();
  const projects = useProjects();
  const remove = useDeleteBot();
  const navigate = useNavigate();
  const [confirming, setConfirming] = useState(false);
  const summary = linksSummary(bot, projects.data);

  return (
    <li aria-label={bot.name} className={cx("border-line flex flex-col gap-1.5 rounded-lg border p-3", bot.paused && "opacity-70")}>
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm font-medium">{bot.name}</span>
        {bot.paused && <span className="bg-muted rounded-pill px-2 py-0.5 text-xs">{t("docbot.paused")}</span>}
        <span className="text-muted-fg text-xs">{t("docbot.settings.links", { count: bot.links.length })}</span>
        <span className="ml-auto flex items-center gap-1">
          <DialogClose onClick={() => void navigate({ to: "/bots/$botId", params: { botId: bot.id } })}>
            <span>{t("docbot.settings.open")}</span> <ArrowRightIcon aria-hidden className="size-4" />
          </DialogClose>
          <Button aria-label={t("docbot.settings.edit", { name: bot.name })} title={t("docbot.settings.edit", { name: bot.name })} onClick={onEdit}>
            <PencilIcon aria-hidden className="size-4" />
          </Button>
          {confirming ? (
            <Button onClick={() => void remove.mutateAsync(bot.id).catch(() => setConfirming(false))} className="text-failed">
              {t("docbot.settings.confirmDelete")}
            </Button>
          ) : (
            <Button aria-label={t("docbot.settings.delete", { name: bot.name })} title={t("docbot.settings.delete", { name: bot.name })} onClick={() => setConfirming(true)}>
              <Trash2Icon aria-hidden className="size-4" />
            </Button>
          )}
        </span>
      </div>
      {summary && <p className="text-muted-fg text-xs break-words">{summary}</p>}
      {remove.error && <p role="alert" className="text-failed text-xs">{remove.error.message}</p>}
    </li>
  );
}
