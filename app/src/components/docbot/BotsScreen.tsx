import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { BookCheckIcon, ScanSearchIcon, SettingsIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { runCommand } from "@/lib/commands";
import { useBots, useProjects } from "@/lib/daemon";
import { linksSummary } from "@/lib/docbot";

/** `#/bots`: os bots de documentação, cada um levando à tela dele. */
export function BotsScreen() {
  const { t } = useTranslation();
  const bots = useBots();
  const projects = useProjects().data;
  const list = bots.data ?? [];
  return (
    <section className="flex min-h-0 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <BookCheckIcon aria-hidden className="text-muted-fg size-5" /> {t("docbot.screen.title")}
          </h1>
          <p className="text-muted-fg text-sm">{t("docbot.screen.subtitle")}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button onClick={() => runCommand("settings", { tab: "bots" })}>
            <SettingsIcon aria-hidden className="size-4" /> <span>{t("docbot.screen.configure")}</span>
          </Button>
          {list.length > 0 && (
            <Button onClick={() => runCommand("docbot-analyze")} className="bg-primary text-primary-fg border-primary">
              <ScanSearchIcon aria-hidden className="size-4" /> <span>{t("docbot.screen.analyze")}</span>
            </Button>
          )}
        </div>
      </header>
      {bots.isError ? (
        <p role="alert" className="text-failed text-sm">{bots.error.message}</p>
      ) : bots.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("docbot.settings.empty")}</p>
      ) : (
        <ul aria-label={t("docbot.settings.list")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(18rem,1fr))]">
          {list.map((bot) => (
            <li key={bot.id} className="border-line flex flex-col gap-1 rounded-lg border p-3">
              <Link to="/bots/$botId" params={{ botId: bot.id }} className="hover:text-primary text-sm font-medium no-underline hover:underline">
                {bot.name}
              </Link>
              {bot.paused && <span className="text-muted-fg text-xs">{t("docbot.paused")}</span>}
              <span className="text-muted-fg text-xs break-words">{linksSummary(bot, projects) || t("docbot.screen.noLinks")}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
