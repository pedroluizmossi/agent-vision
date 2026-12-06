import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import {
  ArrowRightIcon,
  BotIcon,
  CalendarClockIcon,
  ChevronDownIcon,
  CircleHelpIcon,
  LinkIcon,
  ListChecksIcon,
  RepeatIcon,
  TargetIcon,
  UserCogIcon,
  type LucideIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { runCommand } from "@/lib/commands";
import { useBotSummaries, useSchedules } from "@/lib/daemon";
import { ANY_BOT } from "@/lib/task-table";
import { validateRootSearch } from "@/router-search";
import { usePersistentState } from "@/hooks/use-persistent-state";

/** Preferência de UI: `null` enquanto o usuário não abriu nem recolheu a ajuda. */
export const BOTS_GUIDE_KEY = "av.botsGuide.open";
/** A mesma preferência, para a ajuda da Agenda. */
export const AGENDA_GUIDE_KEY = "av.agendaGuide.open";

type Step = { id: string; icon: LucideIcon; action?: ReactNode };

const ACTION = "h-auto w-fit gap-1.5 px-2 py-1 text-xs";

/**
 * "Como funciona" de uma área: o fluxo em passos, cada um com o botão que leva ao lugar. Começa aberto só enquanto a
 * área está vazia (`empty`); depois que o usuário abre ou recolhe, vale a escolha dele.
 */
function AreaGuide({ storageKey, empty, prefix, title, steps }: {
  storageKey: string;
  /** `undefined` enquanto a lista carrega: a ajuda fica fechada até saber. */
  empty: boolean | undefined;
  /** Prefixo das chaves dos textos dos passos (`<prefix>.<id>.title`, `<prefix>.<id>.text`). */
  prefix: string;
  title: string;
  steps: Step[];
}) {
  const { t } = useTranslation();
  const [chosen, setChosen] = usePersistentState<boolean | null>(storageKey, null);
  const open = chosen ?? empty ?? false;
  return (
    <Collapsible open={open} onOpenChange={setChosen} className="border-line rounded-lg border">
      <CollapsibleTrigger className="group flex h-auto w-full items-center justify-start gap-2 border-0 bg-transparent px-4 py-2.5 text-start text-sm font-semibold shadow-none">
        <CircleHelpIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <span className="flex-1">{title}</span>
        <span aria-hidden className="text-muted-fg text-xs font-normal">{open ? t("bots.guide.hide") : t("bots.guide.show")}</span>
        <ChevronDownIcon aria-hidden className="text-muted-fg size-4 shrink-0 transition-transform group-aria-expanded:rotate-180 motion-reduce:transition-none" />
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ol aria-label={t(`${prefix}.steps`)} className="grid gap-3 px-4 pb-4 [grid-template-columns:repeat(auto-fit,minmax(13rem,1fr))]">
          {steps.map(({ id, icon: Icon, action }, i) => (
            <li key={id} className="bg-muted/40 flex flex-col gap-2 rounded-lg p-3">
              <span className="flex items-center gap-2">
                <span aria-hidden className="bg-bg border-line flex size-8 shrink-0 items-center justify-center rounded-pill border">
                  <Icon className="size-4" />
                </span>
                <span className="flex min-w-0 flex-col">
                  <span className="text-muted-fg text-[10px] tracking-wide uppercase tabular-nums">{t("bots.guide.step", { n: i + 1 })}</span>
                  <span className="text-sm font-semibold">{t(`${prefix}.${id}.title`)}</span>
                </span>
                {i < steps.length - 1 && <ArrowRightIcon aria-hidden className="text-muted-fg ms-auto hidden size-3.5 shrink-0 xl:block" />}
              </span>
              <span className="text-muted-fg text-xs leading-relaxed">{t(`${prefix}.${id}.text`)}</span>
              {action && <span className="mt-auto">{action}</span>}
            </li>
          ))}
        </ol>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** A ajuda da área de bots: agent, bot, vínculos, quando age e como acompanhar. */
export function BotsGuide() {
  const { t } = useTranslation();
  const summaries = useBotSummaries();
  const steps: Step[] = [
    {
      id: "agent",
      icon: UserCogIcon,
      action: <Button className={ACTION} render={<Link to="/agents" search={(s) => validateRootSearch(s)} />}>{t("bots.area.agents")}</Button>,
    },
    {
      id: "create",
      icon: BotIcon,
      action: <Button className={ACTION} onClick={() => runCommand("bot-wizard")}>{t("bots.action.new")}</Button>,
    },
    {
      id: "link",
      icon: LinkIcon,
      action: <Button className={ACTION} render={<Link to="/links" search={(s) => validateRootSearch(s)} />}>{t("bots.area.links")}</Button>,
    },
    {
      id: "when",
      icon: CalendarClockIcon,
      action: <Button className={ACTION} render={<Link to="/schedules" search={(s) => validateRootSearch(s)} />}>{t("nav.agenda")}</Button>,
    },
    {
      id: "follow",
      icon: ListChecksIcon,
      action: (
        <Button className={ACTION} render={<Link to="/tasks" search={(s) => ({ ...validateRootSearch(s), bot: ANY_BOT })} />}>
          {t("bots.guide.follow.action")}
        </Button>
      ),
    },
  ];
  return (
    <AreaGuide storageKey={BOTS_GUIDE_KEY} empty={summaries.data ? summaries.data.length === 0 : undefined}
      prefix="bots.guide" title={t("bots.guide.title")} steps={steps} />
  );
}

/** A ajuda da Agenda: o alvo, a recorrência e o acompanhamento. */
export function AgendaGuide() {
  const { t } = useTranslation();
  const schedules = useSchedules();
  const steps: Step[] = [
    {
      id: "target",
      icon: TargetIcon,
      action: <Button className={ACTION} onClick={() => runCommand("schedule-edit")}>{t("agenda.guide.target.action")}</Button>,
    },
    { id: "when", icon: RepeatIcon },
    { id: "follow", icon: ListChecksIcon },
  ];
  return (
    <AreaGuide storageKey={AGENDA_GUIDE_KEY} empty={schedules.data ? schedules.data.length === 0 : undefined}
      prefix="agenda.guide" title={t("agenda.guide.title")} steps={steps} />
  );
}
