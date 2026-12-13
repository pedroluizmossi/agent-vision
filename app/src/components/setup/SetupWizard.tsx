import { useState, type ReactNode } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { ArrowLeftIcon, ArrowRightIcon, CheckIcon, CircleDashedIcon, SkipForwardIcon, UnplugIcon, XIcon } from "lucide-react";
import { DAEMON_ADDR, type Project } from "@/api";
import { runAction } from "@/lib/actions";
import { useAgents, useProjects, type Connection } from "@/lib/daemon";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { SETUP_STEPS, markStep, needsDaemon, updateSetupState, useSetupState, type SetupStep } from "@/lib/setup-wizard";
import { cx } from "@/lib/cx";
import { AgentsStep } from "./AgentsStep";
import { DaemonOffline } from "./DaemonOffline";
import { DefaultsStep } from "./DefaultsStep";
import { FirstTaskStep } from "./FirstTaskStep";
import { LinksStep } from "./LinksStep";
import { PreferencesStep } from "./PreferencesStep";
import { ProjectStep } from "./ProjectStep";
import { defineControl } from "@/lib/control-actions";

const dismissAction = defineControl("setupWizard.dismiss", "setup.dismiss");
const stepAction = defineControl("setupWizard.step", "contextMenu.actions");
const backAction = defineControl("setupWizard.back", "setup.back");
const skipAction = defineControl("setupWizard.skip", "contextMenu.actions");
const nextAction = defineControl("setupWizard.next", "setup.next");


/**
 * Assistente de configuração, dentro do modal do `SetupDialog`: idioma e tema, agents, projeto, padrões do
 * Delegar, ligações opcionais e a primeira tarefa. Todo passo pode ser pulado; fechar dispensa, Delegar
 * conclui. Com o daemon fora do ar, os passos que dependem dele mostram o que fazer e voltam sozinhos.
 */
export function SetupWizard({ step, onStep, connection, onClose }: {
  step: SetupStep;
  onStep: (step: SetupStep) => void;
  connection: Connection;
  /** Fecha o modal. */
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const state = useSetupState();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const agents = useAgents().data ?? [];
  const projects = useProjects().data ?? [];
  // O projeto do passo 2: o cadastrado ou escolhido aqui; senão o mais novo.
  const [chosenId, setChosenId] = useState<string | null>(null);
  const chosen = projects.find((p) => p.id === chosenId)
    ?? [...projects].sort((a, b) => b.created_at.localeCompare(a.created_at))[0];
  const index = SETUP_STEPS.indexOf(step);
  const last = index === SETUP_STEPS.length - 1;
  const offline = connection === "offline";

  const finish = (status: "done" | "dismissed") => {
    updateSetupState((s) => ({ ...s, status }));
    onClose();
  };
  const advance = (how: "done" | "skipped") => {
    // Continuar com o agent padrão sem CLI: fica a primeira encontrada, que é o que o Delegar consegue usar.
    if (how === "done" && step === "defaults" && !agents.some((a) => a.available && a.kind === settings.agent)) {
      const first = agents.find((a) => a.available);
      if (first) update({ agent: first.kind });
    }
    // Continuar sem ter o que o passo pede (nenhuma CLI, nenhum projeto) conta como pulado: o trilho não
    // marca como feito o que ficou por fazer.
    const empty = (offline && needsDaemon(step))
      || (step === "agents" && !agents.some((a) => a.available))
      || (step === "project" && projects.length === 0);
    updateSetupState((s) => markStep(s, step, empty ? "skipped" : how));
    if (last) finish("done");
    else onStep(SETUP_STEPS[index + 1]!);
  };
  const delegate = (prompt: string, readOnly: boolean, role: string) => {
    if (!chosen) return;
    updateSetupState((s) => markStep(s, "task", "done"));
    finish("done");
    runAction("tasks.delegate", {
      kind: "prefill", prompt, cwd: chosen.path, ...(role && { role }), ...(readOnly && { autonomy: "read_only" }),
    });
  };

  const content: Record<SetupStep, ReactNode> = {
    preferences: <PreferencesStep />,
    agents: <AgentsStep />,
    project: <ProjectStep chosen={chosen} onChoose={(p: Project) => setChosenId(p.id)} />,
    defaults: <DefaultsStep />,
    links: <LinksStep />,
    task: <FirstTaskStep project={chosen} onDelegate={delegate} onStep={onStep} />,
  };
  const waiting = offline && needsDaemon(step);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="border-line flex items-start justify-between gap-3 border-b px-5 py-4">
        <div className="flex min-w-0 flex-col gap-0.5">
          <DialogTitle className="text-base font-semibold">{t("setup.title")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-xs">{t("setup.subtitle")}</DialogDescription>
        </div>
        <Button
          aria-label={t("setup.dismiss")}
          title={t("setup.dismiss")}
          {...dismissAction.button(() => finish("dismissed"))}
          className="text-muted-fg h-7 border-transparent bg-transparent px-1 shadow-none"
        >
          <XIcon aria-hidden className="size-4" />
        </Button>
      </header>

      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[auto_minmax(0,1fr)] md:grid-cols-[14rem_minmax(0,1fr)] md:grid-rows-1">
        <nav aria-label={t("setup.steps")} className="border-line border-b p-3 md:border-e md:border-b-0">
          <ol className="flex gap-1 overflow-x-auto md:flex-col">
            {SETUP_STEPS.map((s, i) => {
              const done = state.confirmed.includes(s);
              const skipped = state.skipped.includes(s);
              const blocked = offline && needsDaemon(s);
              return (
                <li key={s}>
                  <Button
                    {...stepAction.button(() => onStep(s))}
                    aria-current={s === step ? "step" : undefined}
                    className="aria-[current=step]:bg-muted aria-[current=step]:text-fg text-muted-fg w-full justify-start gap-2 border-transparent bg-transparent text-left shadow-none"
                  >
                    <span aria-hidden className={cx(
                      "grid size-5 shrink-0 place-items-center rounded-pill border text-[10px] tabular-nums",
                      done ? "border-completed text-completed" : "border-line",
                    )}>
                      {blocked
                        ? <UnplugIcon className="size-3" />
                        : done ? <CheckIcon className="size-3" /> : skipped ? <CircleDashedIcon className="size-3" /> : i + 1}
                    </span>
                    <span className="min-w-0 flex-1 truncate">{t(`setup.step.${s}`)}</span>
                    {(done || skipped || blocked) && (
                      <span className="sr-only"> {t(blocked ? "setup.stepWaiting" : done ? "setup.stepDone" : "setup.stepSkipped")}</span>
                    )}
                  </Button>
                </li>
              );
            })}
          </ol>
        </nav>

        <div className="flex min-h-0 min-w-0 flex-col">
          <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto p-5">
            <div className="flex flex-col gap-1">
              <h3 className="text-lg font-semibold">
                {t("setup.stepOf", { current: index + 1, total: SETUP_STEPS.length })} · {t(`setup.step.${step}`)}
              </h3>
              <p className="text-muted-fg text-sm">{t(`setup.stepHint.${step}`)}</p>
            </div>
            {offline && !waiting && (
              <p role="status" className="border-line text-muted-fg flex items-start gap-2 rounded-lg border p-3 text-xs">
                <UnplugIcon aria-hidden className="text-failed mt-px size-3.5 shrink-0" />
                <span>
                  <Trans i18nKey="setup.offline.notice" values={{ address: DAEMON_ADDR }}
                    components={{ code: <code className="font-mono" /> }} />
                </span>
              </p>
            )}
            {waiting ? <DaemonOffline /> : content[step]}
          </div>
          <footer className="border-line flex flex-wrap items-center gap-2 border-t px-5 py-3">
            {index > 0 && (
              <Button {...backAction.button(() => onStep(SETUP_STEPS[index - 1]!))}>
                <ArrowLeftIcon aria-hidden className="size-4" /> <span>{t("setup.back")}</span>
              </Button>
            )}
            <div className="ms-auto flex gap-2">
              <Button {...skipAction.button(() => advance("skipped"))}>
                <SkipForwardIcon aria-hidden className="size-4" /> <span>{t(last ? "setup.skipFinish" : "setup.skip")}</span>
              </Button>
              {!last && (
                <Button {...nextAction.button(() => advance("done"))} className="bg-primary text-primary-fg border-primary">
                  <span>{t("setup.next")}</span> <ArrowRightIcon aria-hidden className="size-4" />
                </Button>
              )}
            </div>
          </footer>
        </div>
      </div>
    </div>
  );
}
