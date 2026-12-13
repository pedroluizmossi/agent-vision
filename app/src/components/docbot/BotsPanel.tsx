import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { BotMessageSquareIcon, CalendarClockIcon, LinkIcon, PlusIcon } from "lucide-react";
import { DialogClose } from "@ui-sdk/react/dialog";
import { runAction } from "@/lib/actions";
import { useBots } from "@/lib/daemon";
import { defineControl } from "@/lib/control-actions";

const openBotsAction = defineControl("botsPanel.openBots", "bots.settings.openBots");
const openLinksAction = defineControl("botsPanel.openLinks", "bots.settings.openLinks");
const openSchedulesAction = defineControl("botsPanel.openSchedules", "bots.settings.openSchedules");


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
        <DialogClose onClick={() => runAction("bots.new")} className="bg-primary text-primary-fg border-primary">
          <PlusIcon aria-hidden className="size-4" /> <span>{t("bots.action.new")}</span>
        </DialogClose>
        <DialogClose {...openBotsAction.button(() => open("/bots"))}>
          <BotMessageSquareIcon aria-hidden className="size-4" /> <span>{t("bots.settings.openBots")}</span>
        </DialogClose>
        <DialogClose {...openLinksAction.button(() => open("/links"))}>
          <LinkIcon aria-hidden className="size-4" /> <span>{t("bots.settings.openLinks")}</span>
        </DialogClose>
        <DialogClose {...openSchedulesAction.button(() => open("/schedules"))}>
          <CalendarClockIcon aria-hidden className="size-4" /> <span>{t("bots.settings.openSchedules")}</span>
        </DialogClose>
      </div>
    </section>
  );
}
