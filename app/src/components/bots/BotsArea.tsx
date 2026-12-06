import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { BotMessageSquareIcon, CalendarClockIcon, LinkIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { BotsGuide } from "@/components/bots/BotsGuide";
import { validateRootSearch } from "@/router-search";

const SUB_LINK =
  "text-muted-fg no-underline aria-[current=page]:bg-muted aria-[current=page]:text-fg border-transparent bg-transparent shadow-none";

/** As três telas da área de bots (Bots, Vínculos, Agendamentos), com o mesmo cabeçalho, a mesma navegação e a ajuda. */
export function BotsArea({ title, subtitle, actions, children }: {
  title: string;
  subtitle: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <section className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <nav aria-label={t("bots.area.nav")} className="-mx-1 flex flex-wrap items-center gap-0.5">
        <Button render={<Link to="/bots" search={(s) => validateRootSearch(s)} activeOptions={{ exact: true, includeSearch: false }} />} className={SUB_LINK}>
          <BotMessageSquareIcon aria-hidden /> {t("bots.area.bots")}
        </Button>
        <Button render={<Link to="/links" search={(s) => validateRootSearch(s)} />} className={SUB_LINK}>
          <LinkIcon aria-hidden /> {t("bots.area.links")}
        </Button>
        <Button render={<Link to="/schedules" search={(s) => validateRootSearch(s)} />} className={SUB_LINK}>
          <CalendarClockIcon aria-hidden /> {t("bots.area.schedules")}
        </Button>
      </nav>
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h1 className="text-xl font-semibold">{title}</h1>
          <p className="text-muted-fg max-w-3xl text-sm">{subtitle}</p>
        </div>
        {actions && <div className="flex flex-wrap gap-2">{actions}</div>}
      </header>
      <BotsGuide />
      {children}
    </section>
  );
}

/** Ação principal de uma tela (um por área, na cor de destaque). */
export const PRIMARY = "bg-primary text-primary-fg border-primary";
