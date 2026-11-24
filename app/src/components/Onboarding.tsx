import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckCircle2Icon, CircleIcon, XIcon } from "lucide-react";
import type { AgentInfo, Project, Task } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { runCommand } from "@/lib/commands";

/** Guia do primeiro uso: CLIs encontradas, um projeto cadastrado e a primeira tarefa. Some quando tudo está feito. */
export function Onboarding({ agents, projects, tasks }: { agents: AgentInfo[]; projects: Project[]; tasks: Task[] }) {
  const { t } = useTranslation();
  const [hidden, setHidden] = usePersistentState("av.onboardingHidden", false);
  const available = agents.filter((a) => a.available);
  const steps = [
    {
      key: "cli",
      done: available.length > 0,
      text: available.length > 0
        ? t("onboarding.cliDone", { list: available.map((a) => a.label).join(", ") })
        : t("onboarding.cli"),
    },
    { key: "project", done: projects.length > 0, text: t("onboarding.project"), action: "add-project" as const, label: t("onboarding.addProject") },
    { key: "task", done: tasks.length > 0, text: t("onboarding.task"), action: "delegate" as const, label: t("onboarding.delegate") },
  ];
  if (hidden || steps.every((s) => s.done)) return null;
  const next = steps.find((s) => !s.done);
  return (
    <section aria-labelledby="onboarding-title" className="border-line bg-muted flex flex-col gap-3 rounded-lg border p-4">
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 id="onboarding-title" className="text-sm font-semibold">{t("onboarding.title")}</h2>
          <p className="text-muted-fg text-sm">{t("onboarding.subtitle")}</p>
        </div>
        <Button aria-label={t("onboarding.hide")} title={t("onboarding.hide")} onClick={() => setHidden(true)}
          className="h-7 border-transparent bg-transparent px-1 shadow-none">
          <XIcon aria-hidden />
        </Button>
      </div>
      <ol className="flex flex-col gap-2">
        {steps.map((step) => (
          <li key={step.key} className="flex flex-wrap items-center gap-2 text-sm">
            {step.done
              ? <CheckCircle2Icon aria-hidden className="text-completed size-4" />
              : <CircleIcon aria-hidden className="text-muted-fg size-4" />}
            <span className={step.done ? "text-muted-fg" : undefined}>
              <span className="sr-only">{t(step.done ? "onboarding.done" : "onboarding.pending")} </span>
              {step.text}
            </span>
            {!step.done && step === next && step.action && (
              <Button onClick={() => runCommand(step.action)} className="bg-primary text-primary-fg border-primary ms-auto">
                {step.label}
              </Button>
            )}
          </li>
        ))}
      </ol>
    </section>
  );
}
