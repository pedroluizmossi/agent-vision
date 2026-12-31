import { useEffect, useRef, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArrowLeftIcon, ArrowRightIcon, CalendarClockIcon, CheckIcon, MessageSquarePlusIcon, PencilIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Bot, BotInput, BotLink, BotTrigger, Schedule, ScheduleInput } from "@/api";
import { AvatarPicker } from "@/components/AvatarPicker";
import { EntityAvatar } from "@/components/EntityAvatar";
import { TemplatePicker } from "@/components/bots/BotsScreen";
import { PRIMARY } from "@/components/bots/BotsArea";
import { AgentCard } from "@/components/bots/AgentCard";
import { LinkDialog } from "@/components/bots/LinkDialog";
import { PresetsDialog } from "@/components/PresetsDialog";
import { useUserSettings } from "@/lib/settings-context";
import { LinkEnds } from "@/components/bots/LinksScreen";
import { ScheduleDialog } from "@/components/bots/ScheduleDialog";
import { WorkflowPicker } from "@/components/workflows/WorkflowPicker";
import {
  MAX_BOT_DESCRIPTION,
  MAX_TRIGGERS,
  TRIGGER_EVENTS,
  botInputOf,
  isPullEvent,
  botSentences,
  linkSentences,
  linkTitle,
  missingRefs,
  newTrigger,
  scheduleLine,
  templateDraft,
  pluginEventKey,
  pluginEvents,
  triggerPlaceholder,
  triggerVariables,
  withoutMissing,
  type BotTemplateId,
  type ScheduleDraft,
} from "@/lib/bots";
import { cx } from "@/lib/cx";
import { usePlugins } from "@/lib/plugins";
import { api } from "@/api";
import { keys, useBots, useLinks, usePresets, useProjects, useSaveBot, useSchedules } from "@/lib/daemon";
import { MAX_BOT_NAME, MAX_LINKS, botNameProblem, linkInputOf } from "@/lib/bot-links";
import { emptySchedule, scheduleProblems, targetPrompt, targetsBot } from "@/lib/schedules";
import { useQueryClient } from "@tanstack/react-query";

const NONE = "none";

type Step = "template" | "identity" | "agent" | "links" | "triggers" | "review";
export type WizardStep = Step;
const NEW_STEPS: readonly Step[] = ["template", "identity", "agent", "links", "triggers", "review"];
const EDIT_STEPS: readonly Step[] = ["identity", "agent", "links", "triggers", "review"];

/**
 * Novo bot ou editar, em passos: modelo, identidade, agent e missão, vínculos, gatilhos e a revisão em frases. Os
 * agendamentos de um bot novo ficam em rascunho e são criados depois que o bot é salvo; os de um bot que já existe
 * são gravados na hora, pelo editor de agendamento.
 */
export function BotWizard({ open, bot, template, projectId, presetId, initialStep, onClose }: {
  open: boolean;
  /** O bot em edição; sem ele, é um bot novo. */
  bot: Bot | null;
  /** O modelo já escolhido (do estado vazio da lista): o assistente começa na identidade. */
  template?: BotTemplateId;
  /** Bot novo aberto a partir de um projeto: ele já vem como o projeto onde o bot roda. */
  projectId?: string;
  /** Bot novo aberto a partir de um agent ("Criar bot com este agent"): ele já vem como o agent das execuções. */
  presetId?: string;
  /** O passo em que a edição de um bot abre (o "Editar gatilhos" da visão geral). */
  initialStep?: Step;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const save = useSaveBot();
  const bots = useBots(open);
  const links = useLinks(open);
  const projects = useProjects();
  const presets = usePresets();
  const schedules = useSchedules(open);
  const steps = bot ? EDIT_STEPS : NEW_STEPS;
  const [chosen, setChosen] = useState<BotTemplateId | undefined>(template);
  // Bot novo: o projeto de onde ele foi aberto, ou o único cadastrado, já vem marcado.
  const defaultHome = (list: readonly { id: string }[] | undefined) => projectId ?? (list?.length === 1 ? list[0]!.id : undefined);
  const [initial] = useState(() => {
    const fresh = templateDraft(t, template ?? "blank");
    return bot
      ? { draft: botInputOf(bot), drafts: [] as ScheduleDraft[] }
      : { draft: { ...fresh.input, home_project: defaultHome(projects.data), ...(presetId ? { preset_id: presetId } : {}) }, drafts: fresh.schedules };
  });
  const [draft, setDraft] = useState<BotInput>(initial.draft);
  const [drafts, setDrafts] = useState<ScheduleDraft[]>(initial.drafts);
  const [step, setStep] = useState<Step>(bot ? initialStep ?? "identity" : template ? "identity" : "template");
  const [visited, setVisited] = useState<Set<Step>>(() => new Set(bot ? EDIT_STEPS : template ? ["template", "identity"] : ["template"]));
  const [tried, setTried] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // O bot novo já gravado numa tentativa em que um agendamento falhou: a próxima tentativa muda este, não cria outro.
  const [savedBot, setSavedBot] = useState<Bot | null>(null);
  // Do salvar do bot até o último agendamento criado (o `isPending` do bot acaba antes).
  const [busy, setBusy] = useState(false);
  const [switching, setSwitching] = useState<BotTemplateId | null>(null);
  const [discarding, setDiscarding] = useState(false);
  // A lista de projetos chegou depois de abrir: marca o único projeto uma vez, sem passar por cima de uma escolha.
  const homeDefaulted = useRef(!!bot || initial.draft.home_project !== undefined);
  useEffect(() => {
    if (homeDefaulted.current || !projects.data) return;
    homeDefaulted.current = true;
    const home = projectId ?? (projects.data.length === 1 ? projects.data[0]!.id : undefined);
    if (home) setDraft((d) => (d.home_project === undefined ? { ...d, home_project: home } : d));
  }, [projectId, projects.data]);
  // Algo preenchido (ou um modelo escolhido aqui): fechar pergunta antes de descartar.
  const comparable = (input: BotInput) => JSON.stringify({ ...input, home_project: input.home_project === defaultHome(projects.data) ? undefined : input.home_project });
  // O bot que ficou sem parte dos agendamentos também: fechar em silêncio esconderia o que faltou.
  const dirty = savedBot !== null || chosen !== template || comparable(draft) !== comparable(initial.draft) || JSON.stringify(drafts) !== JSON.stringify(initial.drafts);
  const current = savedBot ?? bot;
  const known = { presets: presets.data, projects: projects.data };
  const others = (bots.data ?? []).filter((b) => b.id !== current?.id).map((b) => b.name);
  const nameProblem = botNameProblem(draft.name, others);
  const descriptionProblem = [...(draft.description ?? "").trim()].length > MAX_BOT_DESCRIPTION;
  const identityProblem = !!nameProblem || descriptionProblem;
  const set = (patch: Partial<BotInput>) => setDraft((d) => ({ ...d, ...patch }));
  const index = steps.indexOf(step);
  const go = (next: Step) => {
    setStep(next);
    setVisited((v) => new Set(v).add(next));
  };

  const applyTemplate = (id: BotTemplateId) => {
    const fresh = templateDraft(t, id);
    const before = chosen ? templateDraft(t, chosen).input : null;
    // O que o usuário escreveu (diferente do texto do modelo anterior) fica; o resto vem do modelo novo.
    const kept = (field: "name" | "description" | "instructions", value: string | undefined) =>
      before && (value ?? "") !== (before[field] ?? "") ? value ?? "" : fresh.input[field] ?? "";
    setChosen(id);
    setDraft((d) => ({
      ...fresh.input,
      name: kept("name", d.name),
      description: kept("description", d.description),
      instructions: kept("instructions", d.instructions),
      avatar: d.avatar,
      link_ids: d.link_ids,
      home_project: d.home_project,
      // Nenhum modelo escolhe o agent: o do "Criar bot com este agent", ou o já escolhido, continua.
      preset_id: d.preset_id,
    }));
    setDrafts(fresh.schedules);
    go("identity");
  };

  const pickTemplate = (id: BotTemplateId) => {
    if (id === chosen) {
      go("identity");
      return;
    }
    // Gatilhos ou agendamentos montados à mão se perderiam na troca: pergunta antes.
    if (chosen && customized(t, chosen, draft, drafts)) setSwitching(id);
    else applyTemplate(id);
  };

  const next = () => {
    setTried(true);
    if (step === "identity" && identityProblem) return;
    setTried(false);
    const following = steps[index + 1];
    if (following) go(following);
  };

  const allLinks = (links.data ?? []).map((s) => s.link);
  const chosenLinks = allLinks.filter((l) => draft.link_ids.includes(l.id));
  const savedSchedules = current ? (schedules.data ?? []).filter((s) => targetsBot(s, current.id)) : [];

  const finish = async () => {
    if (busy) return;
    setTried(true);
    setError(null);
    if (identityProblem) {
      go("identity");
      return;
    }
    const unset = (draft.triggers ?? []).findIndex((trigger) => trigger.action === "workflow" && !trigger.workflow?.name);
    if (unset >= 0) {
      go("triggers");
      setError(t("bots.wizard.triggerWorkflow", { n: unset + 1 }));
      return;
    }
    // Os rascunhos são conferidos antes de gravar o bot, para uma data que passou não deixar o bot pela metade.
    const now = Date.now();
    const broken = drafts.find((d) => scheduleProblems(d, now).some((p) => p.kind !== "bot"));
    if (broken) {
      go("triggers");
      setError(t("bots.wizard.draftProblem", { name: broken.name }));
      return;
    }
    const input: BotInput = withoutMissing({
      ...draft,
      name: draft.name.trim(),
      description: draft.description?.trim() ?? "",
      instructions: draft.instructions?.trim() ?? "",
    }, known);
    setBusy(true);
    try {
      const saved = await save.mutateAsync({ id: current?.id ?? null, input });
      if (!bot) setSavedBot(saved);
      for (const { key, ...schedule } of drafts) {
        await api.createSchedule({ ...schedule, target: { kind: "bot", bot_id: saved.id, prompt: targetPrompt(schedule.target) } });
        // Já criado: uma nova tentativa só manda o que faltou.
        setDrafts((list) => list.filter((d) => d.key !== key));
      }
      if (drafts.length > 0) {
        await qc.invalidateQueries({ queryKey: keys.schedules });
        void qc.invalidateQueries({ queryKey: keys.botSummaries });
      }
      onClose();
      if (!bot) void navigate({ to: "/bots/$botId", params: { botId: saved.id } });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("botLinks.bot.saveError"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(o, details) => {
      if (o) return;
      if (dirty && !busy) {
        details.cancel();
        setDiscarding(true);
        return;
      }
      onClose();
    }}>
      <DialogBackdrop />
      <DialogContent className="modal-lg h-[min(48rem,calc(100dvh-2rem))] gap-4">
        <div className="flex items-start gap-3">
          <EntityAvatar avatar={draft.avatar} name={draft.name || "?"} size="lg" />
          <div className="min-w-0 space-y-1">
            <DialogTitle className="text-lg font-semibold">{bot ? t("bots.wizard.editTitle", { name: bot.name }) : t("bots.wizard.newTitle")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t(`bots.wizard.step.${step}.hint`)}</DialogDescription>
          </div>
        </div>

        <nav aria-label={t("bots.wizard.steps")}>
          <ol className="flex flex-wrap gap-1">
            {steps.map((s, i) => (
              <li key={s}>
                <Button
                  aria-current={s === step ? "step" : undefined}
                  onClick={() => go(s)} disabled={!visited.has(s) || (s !== "template" && s !== "identity" && identityProblem && s !== step)}
                  className={cx(
                    "border-transparent bg-transparent text-xs shadow-none",
                    s === step ? "bg-muted text-fg font-semibold" : "text-muted-fg",
                  )}
                >
                  <span className="tabular-nums">{i + 1}.</span> {t(`bots.wizard.step.${s}.title`)}
                </Button>
              </li>
            ))}
          </ol>
        </nav>

        <div className="min-h-0 flex-1 overflow-y-auto">
          {step === "template" && <TemplatePicker selected={chosen} onPick={pickTemplate} />}
          {step === "identity" && (
            <IdentityStep draft={draft} problem={tried ? nameProblem : null} descriptionProblem={descriptionProblem} onChange={set} />
          )}
          {step === "agent" && <AgentStep draft={draft} onChange={set} />}
          {step === "links" && (
            <LinksStep
              selected={draft.link_ids}
              onChange={(link_ids) => set({ link_ids })}
              loading={links.isPending}
              error={links.isLoadingError ? links.error.message : undefined}
              summaries={links.data ?? []}
              editingBot={current?.id}
            />
          )}
          {step === "triggers" && (
            <TriggersStep
              bot={current}
              draft={draft}
              hasLinks={chosenLinks.length > 0}
              drafts={drafts}
              saved={savedSchedules}
              onChange={set}
              onDrafts={setDrafts}
            />
          )}
          {step === "review" && (
            <ReviewStep
              draft={draft}
              noProject={!draft.home_project && chosenLinks.length === 0}
              onAgent={() => go("agent")}
              onChange={set}
              sentences={botSentences(t, draft, {
                projects: projects.data,
                presets: presets.data,
                links: chosenLinks,
                schedules: [...savedSchedules, ...drafts],
              })}
            />
          )}
        </div>

        {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
        <div className="flex flex-wrap justify-between gap-2">
          <Button onClick={() => go(steps[index - 1]!)} disabled={index <= 0}>
            <ArrowLeftIcon aria-hidden className="size-4" /> <span>{t("bots.wizard.back")}</span>
          </Button>
          <span className="flex gap-2">
            <DialogClose>{t("botLinks.cancel")}</DialogClose>
            {bot && step !== "review" && (
              <Button onClick={() => void finish()} disabled={busy}>{t("bots.wizard.saveNow")}</Button>
            )}
            {step === "review" ? (
              <Button onClick={() => void finish()} disabled={busy} className={PRIMARY}>
                <CheckIcon aria-hidden className="size-4" /> <span>{bot ? t("bots.wizard.save") : t("bots.wizard.create")}</span>
              </Button>
            ) : step !== "template" && (
              <Button onClick={next} className={PRIMARY}>
                <span>{t("bots.wizard.next")}</span> <ArrowRightIcon aria-hidden className="size-4" />
              </Button>
            )}
          </span>
        </div>
      </DialogContent>

      <AlertDialog open={discarding} onOpenChange={(o) => !o && setDiscarding(false)}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">{savedBot ? t("bots.wizard.leaveTitle", { name: savedBot.name }) : t("bots.wizard.discardTitle")}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t(savedBot ? "bots.wizard.leaveHint" : "bots.wizard.discardHint")}</AlertDialogDescription>
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("bots.wizard.keepEditing")}</AlertDialogClose>
            <Button className="text-failed" onClick={() => {
              setDiscarding(false);
              onClose();
            }}>
              {t(savedBot ? "bots.wizard.leaveConfirm" : "bots.wizard.discardConfirm")}
            </Button>
          </div>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog open={switching !== null} onOpenChange={(o) => !o && setSwitching(null)}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">{t("bots.wizard.switchTitle")}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t("bots.wizard.switchHint")}</AlertDialogDescription>
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("botLinks.cancel")}</AlertDialogClose>
            <Button className={PRIMARY} onClick={() => {
              if (switching) applyTemplate(switching);
              setSwitching(null);
            }}>
              {t("bots.wizard.switchConfirm")}
            </Button>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </Dialog>
  );
}

/** Os gatilhos ou os agendamentos do rascunho não são mais os do modelo escolhido. */
function customized(t: TFunction, template: BotTemplateId, draft: BotInput, drafts: ScheduleDraft[]): boolean {
  const fresh = templateDraft(t, template);
  const triggers = (list: BotInput["triggers"]) =>
    JSON.stringify((list ?? []).map(({ event, action, prompt, enabled }) => [event, action, prompt, enabled !== false]));
  const schedules = (list: ScheduleDraft[]) => JSON.stringify(list.map(({ name, recurrence, target }) => [name, recurrence, targetPrompt(target)]));
  return triggers(draft.triggers) !== triggers(fresh.input.triggers) || schedules(drafts) !== schedules(fresh.schedules);
}

function IdentityStep({ draft, problem, descriptionProblem, onChange }: {
  draft: BotInput;
  problem: "name" | "nameTaken" | null;
  descriptionProblem: boolean;
  onChange: (patch: Partial<BotInput>) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-4">
      <Field invalid={problem ? true : undefined}>
        <FieldLabel>{t("bots.field.name")}</FieldLabel>
        <Input value={draft.name} onChange={(e) => onChange({ name: e.currentTarget.value })} placeholder={t("bots.field.namePlaceholder")} autoComplete="off" />
        <FieldDescription className={problem ? "text-failed" : undefined}>
          {problem ? t(`botLinks.problem.${problem}`, { max: MAX_BOT_NAME }) : t("bots.field.nameHint")}
        </FieldDescription>
      </Field>
      <Field invalid={descriptionProblem ? true : undefined}>
        <FieldLabel>{t("bots.field.description")}</FieldLabel>
        <Textarea rows={2} value={draft.description ?? ""} maxLength={MAX_BOT_DESCRIPTION}
          onChange={(e) => onChange({ description: e.currentTarget.value })} placeholder={t("bots.field.descriptionPlaceholder")} />
        <FieldDescription className={descriptionProblem ? "text-failed" : undefined}>
          {descriptionProblem ? t("bots.problem.description", { max: MAX_BOT_DESCRIPTION }) : t("bots.field.descriptionHint")}
        </FieldDescription>
      </Field>
      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium">{t("bots.field.avatar")}</span>
        <AvatarPicker value={draft.avatar ?? null} name={draft.name} onChange={(avatar) => onChange({ avatar: avatar ?? undefined })} />
      </div>
    </div>
  );
}

function AgentStep({ draft, onChange }: { draft: BotInput; onChange: (patch: Partial<BotInput>) => void }) {
  const { t } = useTranslation();
  const presets = usePresets();
  const projects = useProjects();
  const presetList = presets.data ?? [];
  const presetItems = [{ value: NONE, label: t("botLinks.bot.noPreset") }, ...presetList.map((p) => ({ value: p.id, label: p.name }))];
  const projectItems = [{ value: NONE, label: t("bots.field.homeAuto") }, ...(projects.data ?? []).map((p) => ({ value: p.id, label: p.name }))];
  // Preset ou projeto apagado depois de escolhido: o Select ficaria vazio sem dizer por quê.
  const missing = missingRefs(draft, { presets: presets.data, projects: projects.data });
  // Só leitura não roda comando nenhum (nem `git log`, `gh` ou testes): o bot que precisa deles empaca sem dizer.
  const chosen = presetList.find((p) => p.id === draft.preset_id);
  const readOnly = chosen?.autonomy === "read_only";
  const settings = useUserSettings();
  // O editor de agents por cima do assistente: `undefined` fechado, `null` um agent novo, senão o id em edição.
  const [editing, setEditing] = useState<string | null | undefined>(undefined);
  const presetSelect = (label: string, hint: string, value: string | undefined, change: (id: string | undefined) => void) => (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value ?? NONE} items={presetItems} onValueChange={(v) => typeof v === "string" && change(v === NONE ? undefined : v)}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value={NONE}>{t("botLinks.bot.noPreset")}</SelectItem>
          {presetList.map((p) => (
            <SelectItem key={p.id} value={p.id}>
              <span className="flex items-center gap-2"><EntityAvatar avatar={p.avatar} name={p.name} size="xs" /> {p.name}</span>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <FieldDescription>{hint}</FieldDescription>
    </Field>
  );
  return (
    <div className="flex flex-col gap-4">
      {missing.map((field) => <p key={field} role="alert" className="text-cancelled text-sm">{t(`bots.missing.${field}`)}</p>)}
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1">
          {presetSelect(t("bots.field.preset"), t("bots.field.presetHint"), draft.preset_id, (preset_id) => onChange({ preset_id }))}
          {readOnly && <p role="note" className="text-cancelled text-xs">{t("bots.field.presetReadOnly")}</p>}
        </div>
        <Field>
          <FieldLabel>{t("bots.field.home")}</FieldLabel>
          <Select value={draft.home_project ?? NONE} items={projectItems}
            onValueChange={(v) => typeof v === "string" && onChange({ home_project: v === NONE ? undefined : v })}>
            <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              {projectItems.map((p) => <SelectItem key={p.value} value={p.value}>{p.label}</SelectItem>)}
            </SelectContent>
          </Select>
          <FieldDescription>{t("bots.field.homeHint")}</FieldDescription>
        </Field>
      </div>
      <AgentCard
        preset={chosen}
        actions={(
          <>
            {chosen && <Button className="h-7 px-2 text-xs" onClick={() => setEditing(chosen.id)}>{t("bots.field.agentEdit")}</Button>}
            <Button className="h-7 px-2 text-xs" onClick={() => setEditing(null)}>{t("bots.field.agentNew")}</Button>
          </>
        )}
      />
      <PresetsDialog
        open={editing !== undefined}
        onOpenChange={(open) => !open && setEditing(undefined)}
        defaults={settings}
        initialId={editing === null ? "new" : editing}
        // Um agent novo salvo aqui já vira o agent do bot.
        onSaved={(preset) => editing === null && onChange({ preset_id: preset.id })}
      />
      <Field>
        <FieldLabel>{t("bots.field.mission")}</FieldLabel>
        <Textarea rows={7} value={draft.instructions ?? ""} onChange={(e) => onChange({ instructions: e.currentTarget.value })}
          placeholder={t("bots.field.missionPlaceholder")} />
        <FieldDescription>{t("bots.field.missionHint")}</FieldDescription>
      </Field>
    </div>
  );
}

function LinksStep({ selected, onChange, loading, error, summaries, editingBot }: {
  selected: string[];
  onChange: (ids: string[]) => void;
  loading: boolean;
  error?: string;
  summaries: { link: BotLink; bots: { id: string; name: string }[] }[];
  editingBot?: string;
}) {
  const { t } = useTranslation();
  const projects = useProjects().data;
  const [creating, setCreating] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const toggle = (link: BotLink, on: boolean) => {
    setNote(null);
    if (!on) {
      onChange(selected.filter((s) => s !== link.id));
      return;
    }
    if (selected.includes(link.id)) return;
    // O daemon recusa dois vínculos do bot com a mesma origem e o mesmo destino: o novo toma o lugar do outro.
    const same = summaries.find((s) => s.link.id !== link.id && selected.includes(s.link.id)
      && s.link.from_project === link.from_project && s.link.to_project === link.to_project);
    const rest = selected.filter((s) => s !== same?.link.id);
    if (rest.length >= MAX_LINKS) {
      setNote(t("bots.problem.tooManyLinks", { max: MAX_LINKS }));
      return;
    }
    if (same) setNote(t("bots.wizard.linkReplaced", { name: linkTitle(same.link, projects) }));
    onChange([...rest, link.id]);
  };
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <p className="text-muted-fg max-w-2xl text-sm">{t("bots.wizard.linksIntro")}</p>
        <Button onClick={() => setCreating(true)}>
          <PlusIcon aria-hidden className="size-4" /> <span>{t("links.action.new")}</span>
        </Button>
      </div>
      {note && <p role="status" className="text-cancelled text-sm">{note}</p>}
      {loading ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("botLinks.loading")}</p>
      ) : error ? (
        <p role="alert" className="text-failed text-sm">{error}</p>
      ) : summaries.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("bots.wizard.noLinks")}</p>
      ) : (
        <ul aria-label={t("bots.wizard.linkList")} className="flex flex-col gap-2">
          {summaries.map(({ link, bots }) => {
            const title = linkTitle(link, projects);
            const users = bots.filter((b) => b.id !== editingBot).map((b) => b.name);
            const on = selected.includes(link.id);
            return (
              <li key={link.id} className={cx("border-line flex items-start gap-3 rounded-lg border p-3", on && "border-primary bg-primary/5")}>
                <Checkbox aria-label={t("bots.wizard.useLink", { name: title })} checked={on} onCheckedChange={(v) => toggle(link, v === true)} className="mt-0.5">
                  <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
                </Checkbox>
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  <span className="text-sm font-medium">{title}</span>
                  <LinkEnds link={link} />
                  <span className="text-muted-fg text-xs">{linkSentences(t, linkInputOf(link), projects).slice(1).join(" ")}</span>
                  {users.length > 0 && <span className="text-muted-fg text-xs">{t("bots.wizard.linkUsedBy", { bots: users.join(", ") })}</span>}
                </div>
              </li>
            );
          })}
        </ul>
      )}
      <LinkDialog open={creating} editing={null} onClose={() => setCreating(false)} onSaved={(link) => toggle(link, true)} />
    </div>
  );
}

function TriggersStep({ bot, draft, hasLinks, drafts, saved, onChange, onDrafts }: {
  bot: Bot | null;
  draft: BotInput;
  hasLinks: boolean;
  drafts: ScheduleDraft[];
  saved: Schedule[];
  onChange: (patch: Partial<BotInput>) => void;
  onDrafts: (drafts: ScheduleDraft[]) => void;
}) {
  const { t } = useTranslation();
  // Todo gatilho do rascunho tem id: o do bot salvo ou o de `newTrigger`.
  const triggers = (draft.triggers ?? []) as BotTrigger[];
  const setTrigger = (id: string, patch: Partial<BotTrigger>) =>
    onChange({ triggers: triggers.map((tr) => (tr.id === id ? { ...tr, ...patch } : tr)) });
  const [schedule, setSchedule] = useState<{ editing: Schedule | null; draftKey: string | null; initial?: ScheduleInput } | null>(null);
  const draftTarget = { kind: "bot" as const, bot_id: bot?.id ?? "", prompt: "" };

  return (
    <div className="flex flex-col gap-5">
      <section aria-labelledby="trigger-direct" className="border-line flex items-start gap-3 rounded-lg border p-3">
        <MessageSquarePlusIcon aria-hidden className="text-muted-fg mt-0.5 size-4" />
        <div className="flex flex-col gap-0.5">
          <h3 id="trigger-direct" className="text-sm font-semibold">{t("bots.trigger.direct.title")}</h3>
          <p className="text-muted-fg text-sm">{t("bots.trigger.direct.text")}</p>
        </div>
      </section>

      <section aria-labelledby="trigger-pr" className="flex flex-col gap-2">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="flex min-w-0 flex-col gap-0.5">
            <h3 id="trigger-pr" className="text-sm font-semibold">{t("bots.trigger.pr.title")}</h3>
            <p className="text-muted-fg text-sm">{t("bots.trigger.pr.text")}</p>
          </div>
          <Button title={triggers.length >= MAX_TRIGGERS ? t("bots.problem.tooManyTriggers", { max: MAX_TRIGGERS }) : undefined}
            onClick={() => onChange({ triggers: [...triggers, newTrigger()] })} disabled={triggers.length >= MAX_TRIGGERS}>
            <PlusIcon aria-hidden className="size-4" /> <span>{t("bots.trigger.add")}</span>
          </Button>
        </div>
        {!hasLinks && triggers.some((tr) => tr.enabled && isPullEvent(tr.event)) && <p className="text-cancelled text-sm">{t("bots.summary.noLinksWarning")}</p>}
        {!hasLinks && !draft.home_project && triggers.some((tr) => tr.enabled && !isPullEvent(tr.event)) && (
          <p className="text-cancelled text-sm">{t("bots.summary.noReachWarning")}</p>
        )}
        {triggers.length === 0 && <p className="text-muted-fg text-sm">{t("bots.trigger.none")}</p>}
        <ul className="flex flex-col gap-2">
          {triggers.map((trigger, i) => (
            <TriggerEditor
              key={trigger.id}
              n={i + 1}
              trigger={trigger}
              onChange={(patch) => setTrigger(trigger.id, patch)}
              onRemove={() => onChange({ triggers: triggers.filter((tr) => tr.id !== trigger.id) })}
            />
          ))}
        </ul>
      </section>

      <section aria-labelledby="trigger-schedules" className="flex flex-col gap-2">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="flex min-w-0 flex-col gap-0.5">
            <h3 id="trigger-schedules" className="text-sm font-semibold">{t("bots.trigger.schedules.title")}</h3>
            <p className="text-muted-fg text-sm">{t("bots.trigger.schedules.text")}</p>
          </div>
          <Button onClick={() => setSchedule({
            editing: null,
            draftKey: null,
            initial: { ...emptySchedule(draftTarget), name: t("bots.trigger.schedules.defaultName", { name: draft.name.trim() || t("bots.summary.unnamed") }) },
          })}>
            <CalendarClockIcon aria-hidden className="size-4" /> <span>{t("schedules.action.new")}</span>
          </Button>
        </div>
        {saved.length + drafts.length === 0 && <p className="text-muted-fg text-sm">{t("bots.trigger.schedules.none")}</p>}
        {saved.length + drafts.length > 0 && !hasLinks && !draft.home_project && <p className="text-cancelled text-sm">{t("bots.wizard.noProject")}</p>}
        <ul className="flex flex-col gap-1">
          {saved.map((s) => (
            <li key={s.id} className="border-line flex items-center gap-2 rounded-lg border px-3 py-2 text-sm">
              <span className={cx("min-w-0 flex-1", !s.enabled && "text-muted-fg")}>
                <span className="font-medium">{s.name}</span> · {scheduleLine(t, s)}
                {!s.enabled && ` · ${t("schedules.row.off")}`}
              </span>
              <Button aria-label={t("schedules.row.edit", { name: s.name })} title={t("schedules.row.edit", { name: s.name })}
                onClick={() => setSchedule({ editing: s, draftKey: null })}>
                <PencilIcon aria-hidden className="size-4" />
              </Button>
            </li>
          ))}
          {drafts.map((d) => (
            <li key={d.key} className="border-line flex items-center gap-2 rounded-lg border border-dashed px-3 py-2 text-sm">
              <span className="min-w-0 flex-1"><span className="font-medium">{d.name}</span> · {scheduleLine(t, d)}</span>
              <Button aria-label={t("schedules.row.edit", { name: d.name })} title={t("schedules.row.edit", { name: d.name })}
                onClick={() => setSchedule({ editing: null, draftKey: d.key, initial: d })}>
                <PencilIcon aria-hidden className="size-4" />
              </Button>
              <Button aria-label={t("schedules.row.delete", { name: d.name })} title={t("schedules.row.delete", { name: d.name })}
                onClick={() => onDrafts(drafts.filter((x) => x.key !== d.key))}>
                <Trash2Icon aria-hidden className="size-4" />
              </Button>
            </li>
          ))}
        </ul>
        {drafts.length > 0 && <p className="text-muted-fg text-xs">{t("bots.trigger.schedules.draftHint")}</p>}
      </section>

      <ScheduleDialog
        open={schedule !== null}
        editing={schedule?.editing ?? null}
        initial={schedule?.initial}
        lockBot
        onClose={() => setSchedule(null)}
        // Bot que já existe: o editor grava direto. Bot novo: fica em rascunho até salvar o bot. Um rascunho que sobrou de um
        // salvar pela metade continua rascunho: gravado aqui, ele seria criado de novo no próximo salvar.
        onSubmit={bot && !schedule?.draftKey ? undefined : (input) => {
          const key = schedule?.draftKey;
          onDrafts(key
            ? drafts.map((d) => (d.key === key ? { ...input, key } : d))
            : [...drafts, { ...input, key: crypto.randomUUID() }]);
        }}
      />
    </div>
  );
}

function TriggerEditor({ n, trigger, onChange, onRemove }: {
  n: number;
  trigger: BotTrigger;
  onChange: (patch: Partial<BotTrigger>) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const label = t("bots.trigger.legend", { n });
  const plugins = usePlugins().data;
  const events = pluginEvents(plugins);
  const chosen = trigger.source ? pluginEventKey(trigger.source) : undefined;
  // O plugin desligado ou removido: o gatilho fica como está, e espera.
  const missing = !!plugins && !!chosen && !events.some((e) => e.value === chosen);
  const choices = missing ? [...events, { value: chosen!, label: chosen! }] : events;
  // Sem nenhum plugin que avise de algo, a opção só confundiria.
  const offered = TRIGGER_EVENTS.filter((e) => e !== "plugin_event" || events.length > 0 || trigger.event === "plugin_event");
  return (
    <li aria-label={label} className={cx("border-line flex flex-col gap-3 rounded-lg border p-3", !trigger.enabled && "opacity-75")}>
      <div className="flex items-center gap-3">
        <Switch aria-label={t("bots.trigger.enable", { n })} checked={trigger.enabled} onCheckedChange={(enabled) => onChange({ enabled })}>
          <SwitchThumb />
        </Switch>
        <span aria-hidden className={cx("w-16 text-xs", trigger.enabled ? "text-fg" : "text-muted-fg")}>
          {t(trigger.enabled ? "bots.trigger.state.on" : "bots.trigger.state.off")}
        </span>
        <span className="flex-1 text-sm font-medium">{label}</span>
        <Button aria-label={t("bots.trigger.remove", { n })} title={t("bots.trigger.remove", { n })} onClick={onRemove}>
          <Trash2Icon aria-hidden className="size-4" />
        </Button>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field>
          <FieldLabel>{t("bots.trigger.event")}</FieldLabel>
          <Select value={trigger.event} items={offered.map((e) => ({ value: e, label: t(`bots.trigger.event.${e}`) }))}
            onValueChange={(v) => {
              const event = TRIGGER_EVENTS.find((e) => e === v);
              // De um plugin, o gatilho precisa dizer qual evento: começa no primeiro. Nos outros, não há o que dizer.
              if (event) onChange({ event, source: event === "plugin_event" ? events[0]?.source : undefined });
            }}>
            <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              {offered.map((e) => <SelectItem key={e} value={e}>{t(`bots.trigger.event.${e}`)}</SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
        {trigger.event === "plugin_event" && (
          <Field>
            <FieldLabel>{t("bots.trigger.pluginEvent")}</FieldLabel>
            <Select value={chosen ?? null} items={choices}
              onValueChange={(v) => {
                const option = events.find((e) => e.value === v);
                if (option) onChange({ source: option.source });
              }}>
              <SelectTrigger className="w-full justify-between"><SelectValue placeholder={t("bots.trigger.pluginNone")} /></SelectTrigger>
              <SelectContent>
                {choices.map((e) => <SelectItem key={e.value} value={e.value}>{e.label}</SelectItem>)}
              </SelectContent>
            </Select>
            {missing && <FieldDescription className="text-cancelled">{t("bots.trigger.pluginMissing")}</FieldDescription>}
          </Field>
        )}
      </div>
      <SegmentedControl aria-label={t("bots.trigger.action")} value={trigger.action}
        onValueChange={(v) => {
          if (v === "run") onChange({ action: "run", workflow: undefined });
          if (v === "workflow") onChange({ action: "workflow", workflow: { name: "", inputs: {} } });
        }} className="w-full">
        <SegmentedControlIndicator />
        <SegmentedControlItem value="run" className="flex-1">{t("bots.trigger.action.run")}</SegmentedControlItem>
        <SegmentedControlItem value="workflow" className="flex-1">{t("bots.trigger.action.workflow")}</SegmentedControlItem>
      </SegmentedControl>
      {trigger.action === "workflow" && trigger.workflow ? (
        <>
          <WorkflowPicker name={trigger.workflow.name} inputs={trigger.workflow.inputs}
            hint={t("bots.trigger.inputHint", { vars: triggerVariables(trigger.event).join(" ") })}
            onChange={(name, inputs) => onChange({ workflow: { name, inputs } })} />
          <p className="text-muted-fg text-xs">{t("bots.trigger.workflowHint")}</p>
        </>
      ) : (
        <Field>
          <FieldLabel>{t("bots.trigger.prompt")}</FieldLabel>
          <Textarea rows={3} value={trigger.prompt} onChange={(e) => onChange({ prompt: e.currentTarget.value })}
            placeholder={triggerPlaceholder(t, trigger.event)} />
          <FieldDescription>{t("bots.trigger.promptHint", { vars: triggerVariables(trigger.event).join(" ") })}</FieldDescription>
        </Field>
      )}
    </li>
  );
}

function ReviewStep({ draft, sentences, noProject, onAgent, onChange }: {
  draft: BotInput;
  sentences: string[];
  /** Sem projeto onde rodar nem vínculo: agendamentos e gatilhos não têm onde abrir a tarefa. */
  noProject: boolean;
  onAgent: () => void;
  onChange: (patch: Partial<BotInput>) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-4">
      {noProject && (
        <div role="alert" className="border-cancelled/40 bg-cancelled/5 flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3">
          <p className="text-cancelled text-sm">{t("bots.wizard.noProject")}</p>
          <Button onClick={onAgent}>{t("bots.wizard.goAgent")}</Button>
        </div>
      )}
      <section aria-labelledby="bot-review" className="flex flex-col gap-2">
        <div className="flex items-center gap-3">
          <EntityAvatar avatar={draft.avatar} name={draft.name || "?"} size="xl" />
          <div className="min-w-0">
            <h3 id="bot-review" className="text-base font-semibold">{draft.name.trim() || t("bots.summary.unnamed")}</h3>
            {draft.description && <p className="text-muted-fg text-sm">{draft.description}</p>}
          </div>
        </div>
        <p className="text-sm font-medium">{t("bots.wizard.reviewIntro")}</p>
        <ul aria-label={t("bots.wizard.reviewList")} className="flex list-disc flex-col gap-1 ps-5 text-sm">
          {sentences.map((sentence, i) => <li key={`${i}:${sentence}`}>{sentence}</li>)}
        </ul>
      </section>
      <Field>
        <div className="flex items-start justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-0.5">
            <FieldLabel>{t("botLinks.bot.paused")}</FieldLabel>
            <FieldDescription>{t("bots.field.pausedHint")}</FieldDescription>
          </div>
          <Switch checked={draft.paused ?? false} onCheckedChange={(paused) => onChange({ paused })}><SwitchThumb /></Switch>
        </div>
      </Field>
    </div>
  );
}
