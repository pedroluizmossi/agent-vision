import { ToolsSection } from "@/components/delegate/ToolsSection";
import { memo, useRef, useState } from "react";
import { runAction, useDialogAction } from "@/lib/actions";
import { useTranslation } from "react-i18next";
import { BotMessageSquareIcon, ChevronDownIcon, ListPlusIcon, PlusIcon, SendIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { useParams } from "@tanstack/react-router";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@ui-sdk/react/dialog";
import { cx } from "@/lib/cx";
import { projectOf } from "@/lib/projects";
import { isPrefill } from "@/lib/ask-agent";
import { isTask } from "@/lib/delegate-form";
import { useBots } from "@/lib/daemon";
import { isDelegatePlannedWork } from "@/lib/planned-work";
import { isDelegateWorkItem } from "@/lib/work-items";
import type { UserSettings } from "@/lib/user-settings";
import { SpecPreview } from "./SpecPreview";
import { EstimateHint } from "./EstimateHint";
import { LimitWarning } from "./UsageLimits";
import { CreatePlannedWorkDialog } from "./PlannedWorkEditor";
import { WorkItemPicker } from "./WorkItems";
import { CitedItems } from "./delegate/CitedItems";
import { useDelegateForm } from "./delegate/use-delegate-form";
import { useRemoteDelegate } from "./delegate/use-remote-delegate";
import { MachineField, RemoteSection } from "./delegate/RemoteSection";
import { AgentSection } from "./delegate/AgentSection";
import { CriteriaField } from "./delegate/CriteriaField";
import { DuplicateNotice } from "./delegate/DuplicateNotice";
import { EmbeddedDaemonHint } from "./delegate/EmbeddedDaemonHint";
import { FolderNotice } from "./delegate/FolderNotice";
import { LimitsSection } from "./delegate/LimitsSection";
import { ModeField } from "./delegate/ModeField";
import { OptionsSection } from "./delegate/OptionsSection";
import { ProjectField } from "./delegate/ProjectField";
import { PromptField } from "./delegate/PromptField";
import { RoleField } from "./delegate/RoleField";
import { RunSection } from "./delegate/RunSection";

const MemoWorkItemPicker = memo(WorkItemPicker);
const MemoEstimateHint = memo(EstimateHint);

export function DelegateDialog({ disabled, defaults }: { disabled: boolean; defaults: UserSettings }) {
  const { t } = useTranslation();
  const form = useDelegateForm(defaults);
  const { fields, set, open, projects, project, selected, cwd, prompt } = form;
  const { projectId } = useParams({ strict: false });
  const [creating, setCreating] = useState(false);
  const [delegatingFromMenu, setDelegatingFromMenu] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const remote = useRemoteDelegate(open, defaults);
  const away = remote.machine !== null;
  // Sem projeto daqui, ainda dá para mandar para outra máquina.
  const unavailable = disabled || (projects.length === 0 && remote.machines.length === 0);
  const submit = async () => {
    if (!away) {
      if (await form.submit()) remote.usedHere();
    } else if (await remote.submit(prompt)) {
      form.clearDraft();
      form.setOpen(false);
    }
  };
  const autonomyLabel = t(`delegate.autonomy.${fields.autonomy}`);
  // O atalho para um bot só aparece se houver bot; a lista só é lida com o diálogo aberto.
  const hasBots = (useBots(open).data?.length ?? 0) > 0;
  // O texto vai para o bot; os anexos não (o pedido a um bot só leva texto), e o aviso vai no diálogo dele. Enviado,
  // o rascunho do Delegar some, como num envio daqui.
  const askBot = () => {
    form.setOpen(false);
    runAction("bots.run", {
      prompt: prompt.trim() || undefined,
      projectId: project?.id,
      droppedAttachments: form.attachments.pending.length,
      onSent: form.clearDraft,
    });
  };

  useDialogAction("tasks.delegate", (payload) => {
    if (unavailable) return;
    setDelegatingFromMenu(false);
    // O que já vem com um projeto, um item ou uma tarefa é deste computador.
    remote.start(!!payload);
    const targetId = isPrefill(payload) ? projectOf(payload.cwd, projects)?.id
      : isDelegateWorkItem(payload) ? payload.projectId : undefined;
    form.onOpenChange(true, targetId);
    // Editar e reenviar: o formulário começa com a tarefa de origem.
    if (isTask(payload)) form.applyTask(payload);
    // "Pedir ao agent" no editor: só o prompt e o projeto; o resto fica nos padrões.
    else if (isPrefill(payload)) form.applyPrefill(payload);
    // "Delegar" na janela Work Items: o projeto e o item já escolhidos.
    else if (isDelegateWorkItem(payload)) form.applyWorkItem(payload);
    else if (isDelegatePlannedWork(payload)) form.applyPlanned(payload);
  });

  return (
    <>
      <Menu>
        <MenuTrigger ref={trigger} disabled={unavailable}
          title={projects.length === 0 ? t("work.new.noProject") : undefined}
          className="bg-primary text-primary-fg border-primary">
          <PlusIcon aria-hidden /> {t("work.new")} <ChevronDownIcon aria-hidden />
        </MenuTrigger>
        <MenuContent>
          <MenuItem onSelect={() => setCreating(true)}>
            <ListPlusIcon aria-hidden /> {t("plannedWork.create")}
          </MenuItem>
          <MenuItem onSelect={() => {
            setDelegatingFromMenu(true);
            remote.start(false);
            form.onOpenChange(true);
          }}>
            <SendIcon aria-hidden /> {t("delegate.title")}
          </MenuItem>
          <MenuItem onSelect={() => runAction("bots.run", projectId ? { projectId } : undefined)}>
            <BotMessageSquareIcon aria-hidden /> {t("botFollow.askBot")}
          </MenuItem>
        </MenuContent>
      </Menu>
      <CreatePlannedWorkDialog open={creating} onOpenChange={setCreating} projects={projects}
        initialProjectId={projectId} finalFocus={() => trigger.current} />
      <Dialog open={open} onOpenChange={open => form.onOpenChange(open)}>
        <DialogBackdrop />
        <DialogContent finalFocus={delegatingFromMenu ? () => trigger.current : undefined}
          className={cx(
            "gap-0 overflow-hidden p-0",
            form.optionsOpen && !away ? "modal-xl h-[min(58rem,calc(100dvh-2rem))]" : "modal-lg h-[min(44rem,calc(100dvh-2rem))]",
          )}>
        <form
          className="flex h-full min-h-0 flex-col"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <header className="border-line flex shrink-0 items-start justify-between gap-4 border-b px-6 py-4">
            <div className="flex min-w-0 flex-col gap-1">
              <DialogTitle className="text-lg font-semibold">{t("delegate.title")}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">
                {t("delegate.description")}
              </DialogDescription>
            </div>
          </header>

          <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
            {!form.planned && <MachineField remote={remote} />}
            {away ? <RemoteSection remote={remote} /> : <div className="grid shrink-0 gap-4 md:grid-cols-2">
              <ProjectField projects={projects} projectId={fields.projectId} cwd={cwd} onChange={form.changeProject} disabled={!!form.planned} />
              <ModeField mode={form.mode} modes={form.modes} presets={form.roles} canIsolate={form.canIsolate} onChange={form.changeMode} />
            </div>}
            {form.planned && <p className="text-muted-fg text-sm">{t("plannedWork.delegating", { title: form.planned.title })}</p>}

            <PromptField
              projectId={project?.id}
              prompt={prompt}
              onPromptChange={form.setPrompt}
              promptRef={form.promptRef}
              history={form.planned ? [] : form.history}
              historyIndex={form.historyIndex}
              onHistoryIndexChange={form.setHistoryIndex}
              attachments={form.attachments}
              error={away ? remote.error : form.error}
              textOnly={away}
            />
            {!away && <>
            {form.checkingSource && <p role="status" className="text-muted-fg text-xs">{t("workItems.checkingSource")}</p>}
            {!form.planned && <CitedItems form={form} />}
            {form.duplicate && <DuplicateNotice duplicate={form.duplicate} onOpen={() => form.setOpen(false)} />}
            {form.conflict && <FolderNotice task={form.conflict} onOpen={() => form.setOpen(false)}
              onIsolate={form.canIsolate ? () => form.changeIsolate(true) : undefined} />}

            <OptionsSection form={form}>
              <div className="grid gap-6 pt-4 lg:grid-cols-[minmax(0,1fr)_minmax(20rem,26rem)]">
                <div className="flex min-w-0 flex-col gap-5">
                  <RoleField role={fields.role} preset={form.preset} presets={form.presets} onChange={form.changeRole} />
                  {project && !form.planned && (
                    <MemoWorkItemPicker key={project.id} projectId={project.id} value={fields.source} onChange={form.pickWorkItem} />
                  )}
                  {!form.planned && <CriteriaField value={fields.criteria} onChange={set.criteria} />}
                  <SpecPreview spec={form.currentSpec} disabled={!prompt.trim() || !project} />
                </div>
                <div className="flex min-w-0 flex-col gap-6">
                  <AgentSection
                    agent={fields.agent}
                    onAgentChange={form.changeAgent}
                    catalogEnabled={open && selected?.available === true}
                    model={fields.model}
                    effort={fields.effort}
                    autonomy={fields.autonomy}
                    onModelChange={set.model}
                    onEffortChange={set.effort}
                    onAutonomyChange={set.autonomy}
                    run={form.run}
                    onAccountChange={set.account}
                  />
                  <RunSection
                    planned={!!form.planned}
                    schedule={fields.schedule}
                    scheduleInvalid={form.scheduleInvalid}
                    onScheduleChange={set.schedule}
                    waitable={form.waitable}
                    after={fields.after}
                    onAfterChange={set.after}
                    isolated={form.isolated}
                    canIsolate={form.canIsolate}
                    hasRepo={form.hasRepo}
                    comparing={form.comparing}
                    onIsolateChange={form.changeIsolate}
                    projectId={form.hasRepo ? project?.id : undefined}
                    branch={form.branch}
                    baseBranch={fields.baseBranch}
                    onBaseBranchChange={set.baseBranch}
                    agent={fields.agent}
                    alsoTo={fields.alsoTo}
                    onCompareChange={set.compare}
                    presets={form.presets}
                    reviewWith={fields.reviewWith}
                    onReviewWithChange={set.reviewWith}
                  />
                  <ToolsSection open={open} project={project} preset={form.preset} value={form.tools} onChange={form.setTools} />
                  <LimitsSection
                    autoRetry={fields.autoRetry}
                    onAutoRetryChange={set.autoRetry}
                    timeout={fields.timeout}
                    onTimeoutChange={set.timeout}
                  />
                </div>
              </div>
            </OptionsSection>
            </>}
          </div>

          <footer className="border-line flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-t px-6 py-3">
            {!away && <EmbeddedDaemonHint enabled={defaults.embeddedDaemonHint} />}
            {!away && <div className="ms-auto flex min-w-56 flex-1 flex-col items-end">
              <MemoEstimateHint enabled={open} timeoutSecs={fields.timeout * 60} query={form.estimateQuery} />
              <LimitWarning agent={fields.agent} account={fields.account} />
            </div>}
            <div className={cx("flex flex-wrap items-center gap-2", away && "ms-auto")}>
              {hasBots && !form.planned && !away && (
                <Button type="button" onClick={askBot} title={t("botFollow.orAskBotHint")}
                  className="text-muted-fg hover:text-fg border-transparent bg-transparent px-2 shadow-none">
                  <BotMessageSquareIcon aria-hidden /> {t("botFollow.orAskBot")}
                </Button>
              )}
              <DialogClose>{t("projects.cancel")}</DialogClose>
              <Button
                type="submit"
                disabled={away ? !remote.canSubmit(prompt) : !form.canSubmit}
                className="bg-primary text-primary-fg border-primary"
                data-agent-confirm={away ? t("remote.sendConfirm", { machine: remote.machine!.name }) : t("delegate.confirm", {
                  agent: selected?.label ?? t("delegate.defaultAgent"),
                  path: cwd,
                  autonomy: autonomyLabel,
                })}
              >
                <SendIcon aria-hidden /> {t(form.submitting || remote.submitting ? "delegate.submitting" : away && !remote.machine!.connected ? "remote.submitWaiting" : "delegate.submit")}
              </Button>
            </div>
          </footer>
        </form>
      </DialogContent>
      </Dialog>
    </>
  );
}
