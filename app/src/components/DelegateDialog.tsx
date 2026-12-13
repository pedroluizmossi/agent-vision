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
import { isPrefill } from "@/lib/ask-agent";
import { isTask } from "@/lib/delegate-form";
import { askBlock } from "@/lib/autonomy";
import { useBots, useLiveLimits } from "@/lib/daemon";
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
import { SaveTemplatePopover } from "./delegate/SaveTemplatePopover";
import { TemplateMenu } from "./delegate/TemplateMenu";
import { defineControl } from "@/lib/control-actions";

const createAction = defineControl("delegateDialog.create", "plannedWork.create");
const titleAction = defineControl("delegateDialog.title", "delegate.title");
const orAskBotHintAction = defineControl("delegateDialog.orAskBotHint", "botFollow.orAskBotHint");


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
  const unavailable = disabled || projects.length === 0;
  const autonomyLabel = t(`delegate.autonomy.${fields.autonomy}`);
  const ompEdit = fields.agent === "omp" && fields.autonomy === "edit";
  const liveSessions = useLiveLimits(open && fields.agent === "claude_code").sessions;
  const askBlocked = askBlock({ agent: fields.agent, scheduled: fields.schedule != null, compareWith: fields.alsoTo, liveSessions });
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
    if (disabled || projects.length === 0) return;
    setDelegatingFromMenu(false);
    form.onOpenChange(true);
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
          <MenuItem {...createAction.item(() => setCreating(true))}>
            <ListPlusIcon aria-hidden /> {t("plannedWork.create")}
          </MenuItem>
          <MenuItem {...titleAction.item(() => {
            setDelegatingFromMenu(true);
            form.onOpenChange(true);
          })}>
            <SendIcon aria-hidden /> {t("delegate.title")}
          </MenuItem>
          <MenuItem onSelect={() => runAction("bots.run", projectId ? { projectId } : undefined)}>
            <BotMessageSquareIcon aria-hidden /> {t("botFollow.askBot")}
          </MenuItem>
        </MenuContent>
      </Menu>
      <CreatePlannedWorkDialog open={creating} onOpenChange={setCreating} projects={projects}
        initialProjectId={projectId} finalFocus={() => trigger.current} />
      <Dialog open={open} onOpenChange={form.onOpenChange}>
        <DialogBackdrop />
        <DialogContent finalFocus={delegatingFromMenu ? () => trigger.current : undefined}
          className={cx(
            "gap-0 overflow-hidden p-0",
            form.optionsOpen ? "modal-xl h-[min(58rem,calc(100dvh-2rem))]" : "modal-lg h-[min(44rem,calc(100dvh-2rem))]",
          )}>
        <form
          className="flex h-full min-h-0 flex-col"
          onSubmit={(e) => {
            e.preventDefault();
            void form.submit();
          }}
        >
          <header className="border-line flex shrink-0 items-start justify-between gap-4 border-b px-6 py-4">
            <div className="flex min-w-0 flex-col gap-1">
              <DialogTitle className="text-lg font-semibold">{t("delegate.title")}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">
                {t("delegate.description")}
              </DialogDescription>
            </div>
            {!form.planned && <TemplateMenu onPick={form.applyTemplate} />}
          </header>

          <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
            <div className="grid shrink-0 gap-4 md:grid-cols-2">
              <ProjectField projects={projects} projectId={fields.projectId} cwd={cwd} onChange={form.changeProject} disabled={!!form.planned} />
              <ModeField mode={form.mode} modes={form.modes} presets={form.roles} canIsolate={form.canIsolate} onChange={form.changeMode} />
            </div>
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
              error={form.error}
            />
            {form.checkingSource && <p role="status" className="text-muted-fg text-xs">{t("workItems.checkingSource")}</p>}
            {!form.planned && <CitedItems form={form} />}
            {form.duplicate && <DuplicateNotice duplicate={form.duplicate} onOpen={() => form.setOpen(false)} />}
            {form.conflict && <FolderNotice task={form.conflict} onOpen={() => form.setOpen(false)} />}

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
                    account={fields.account}
                    onAccountChange={set.account}
                    askBlocked={askBlocked}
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
          </div>

          <footer className="border-line flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-t px-6 py-3">
            <EmbeddedDaemonHint enabled={defaults.embeddedDaemonHint} />
            {!form.planned && <SaveTemplatePopover prompt={prompt} template={form.templateFor} />}
            <div className="ms-auto flex min-w-56 flex-1 flex-col items-end">
              <MemoEstimateHint enabled={open} timeoutSecs={fields.timeout * 60} query={form.estimateQuery} />
              <LimitWarning agent={fields.agent} account={fields.account} />
            </div>
            <div className="flex flex-wrap items-center gap-2">
              {hasBots && !form.planned && (
                <Button type="button" {...orAskBotHintAction.button(askBot)} title={t("botFollow.orAskBotHint")}
                  className="text-muted-fg hover:text-fg border-transparent bg-transparent px-2 shadow-none">
                  <BotMessageSquareIcon aria-hidden /> {t("botFollow.orAskBot")}
                </Button>
              )}
              <DialogClose>{t("projects.cancel")}</DialogClose>
              <Button
                type="submit"
                disabled={!form.canSubmit}
                className="bg-primary text-primary-fg border-primary"
                data-agent-confirm={t(ompEdit ? "delegate.confirmUnsandboxedWrites" : "delegate.confirm", {
                  agent: selected?.label ?? t("delegate.defaultAgent"),
                  path: cwd,
                  autonomy: autonomyLabel,
                })}
              >
                <SendIcon /> {t(form.submitting ? "delegate.submitting" : "delegate.submit")}
              </Button>
            </div>
          </footer>
        </form>
      </DialogContent>
      </Dialog>
    </>
  );
}
