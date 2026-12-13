import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckCircle2Icon, CircleIcon, WandSparklesIcon, XIcon } from "lucide-react";
import type { AgentInfo, Project, Task } from "@/api";
import { runAction } from "@/lib/actions";
import { useCliLinks, useConnections } from "@/lib/connections";
import { pendingItems, updateSetupState, useSetupState, type SetupStep } from "@/lib/setup-wizard";
import { defineControl } from "@/lib/control-actions";

const openWizardAction = defineControl("onboarding.openWizard", "onboarding.openWizard");
const hideAction = defineControl("onboarding.hide", "onboarding.hide");
const openAction = defineControl("onboarding.open", "contextMenu.actions");


/**
 * Primeiros passos: o que falta do assistente de configuração (CLI, projeto, padrões, ligações opcionais e a
 * primeira tarefa), cada linha com o atalho para o passo dele. Some quando tudo está feito ou ao esconder.
 */
export function Onboarding({ agents, projects, tasks }: { agents: AgentInfo[]; projects: Project[]; tasks: Task[] }) {
  const { t } = useTranslation();
  const state = useSetupState();
  const visible = !state.cardHidden;
  const links = useCliLinks(visible);
  const connections = useConnections(visible);
  const items = pendingItems({
    agents,
    projects: projects.length,
    tasks: tasks.length,
    linked: links.data?.clis.some((cli) => cli.linked),
    connections: connections.data?.length,
    state,
  });
  const next = items.find((item) => !item.done);
  if (!visible || !next) return null;
  const open = (step?: SetupStep) => runAction("help.setup", step);
  return (
    <section aria-labelledby="onboarding-title" className="border-line bg-muted flex flex-col gap-3 rounded-lg border p-4">
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 id="onboarding-title" className="text-sm font-semibold">{t("onboarding.title")}</h2>
          <p className="text-muted-fg text-sm">{t("onboarding.subtitle")}</p>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <Button {...openWizardAction.button(() => open())} className="h-7 text-xs">
            <WandSparklesIcon aria-hidden className="size-3.5" /> <span>{t("onboarding.openWizard")}</span>
          </Button>
          <Button aria-label={t("onboarding.hide")} title={t("onboarding.hide")} {...hideAction.button(() => updateSetupState((s) => ({ ...s, cardHidden: true })))}
            className="h-7 border-transparent bg-transparent px-1 shadow-none">
            <XIcon aria-hidden />
          </Button>
        </div>
      </div>
      <ol className="flex flex-col gap-2">
        {items.map((item) => (
          <li key={item.key} className="flex flex-wrap items-center gap-2 text-sm">
            {item.done
              ? <CheckCircle2Icon aria-hidden className="text-completed size-4" />
              : <CircleIcon aria-hidden className="text-muted-fg size-4" />}
            <span className={item.done ? "text-muted-fg" : undefined}>
              <span className="sr-only">{t(item.done ? "onboarding.done" : "onboarding.pending")} </span>
              {item.key === "cli" && item.done
                ? t("onboarding.cliDone", { list: agents.filter((a) => a.available).map((a) => a.label).join(", ") })
                : t(`onboarding.item.${item.key}`)}
              {item.optional && <span className="text-muted-fg"> {t("onboarding.optional")}</span>}
            </span>
            {!item.done && (
              <Button {...openAction.button(() => open(item.step))} className={item === next ? "bg-primary text-primary-fg border-primary ms-auto" : "ms-auto"}>
                {t(`onboarding.action.${item.key}`)}
              </Button>
            )}
          </li>
        ))}
      </ol>
    </section>
  );
}
