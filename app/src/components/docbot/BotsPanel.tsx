import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { BotMessageSquareIcon, CalendarClockIcon, LinkIcon, PlusIcon } from "lucide-react";
import { DialogClose } from "@ui-sdk/react/dialog";
import { runCommand } from "@/lib/commands";
import { useBots } from "@/lib/daemon";

/**
 * Configurações → Bots: os bots, os vínculos e os agendamentos têm telas próprias (ADR 0034); aqui fica o caminho
 * até elas e o "Novo bot".
 */
export function BotsPanel() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const bots = useBots();
  const count = bots.data?.length ?? 0;
  const open = (to: "/bots" | "/links" | "/schedules") => void navigate({ to });
  return (
    <section aria-labelledby="bots-title" className="flex flex-col gap-4">
      <div className="flex min-w-0 flex-col gap-0.5">
        <h3 id="bots-title" className="text-sm font-medium">{t("docbot.settings.title")}</h3>
        <p className="text-muted-fg text-sm">{t("docbot.settings.description")}</p>
        {bots.isSuccess && <p className="text-muted-fg text-sm">{t("bots.settings.count", { count })}</p>}
      </div>
      <div className="flex flex-wrap gap-2">
        <DialogClose onClick={() => runCommand("bot-wizard")} className="bg-primary text-primary-fg border-primary">
          <PlusIcon aria-hidden className="size-4" /> <span>{t("bots.action.new")}</span>
        </DialogClose>
        <DialogClose onClick={() => open("/bots")}>
          <BotMessageSquareIcon aria-hidden className="size-4" /> <span>{t("bots.settings.openBots")}</span>
        </DialogClose>
        <DialogClose onClick={() => open("/links")}>
          <LinkIcon aria-hidden className="size-4" /> <span>{t("bots.settings.openLinks")}</span>
        </DialogClose>
        <DialogClose onClick={() => open("/schedules")}>
          <CalendarClockIcon aria-hidden className="size-4" /> <span>{t("bots.settings.openSchedules")}</span>
        </DialogClose>
      </div>
    </section>
  );
}
