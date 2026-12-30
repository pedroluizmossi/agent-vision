import { useEffect, useMemo, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { MinusIcon, PlusIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { NumberInput, NumberInputControl, NumberInputDecrement, NumberInputGroup, NumberInputIncrement } from "@ui-sdk/react/number-input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import { TimeInput } from "@ui-sdk/react/time-input";
import { Toggle, ToggleGroup } from "@ui-sdk/react/toggle";
import type { Recurrence, Schedule, ScheduleInput, ScheduleTarget } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { PRIMARY } from "@/components/bots/BotsArea";
import { WorkflowPicker } from "@/components/workflows/WorkflowPicker";
import { useBots, usePresets, useProjects, useSaveSchedule, useSchedulePreview } from "@/lib/daemon";
import { useWorkflows } from "@/lib/daemon/workflows";
import { dateTimeShort, fromNow } from "@/lib/format";
import {
  INTERVAL_UNITS,
  MAX_INTERVAL,
  MAX_MONTH_DAY,
  MAX_SCHEDULE_NAME,
  MIN_INTERVAL,
  RECURRENCE_KINDS,
  WEEKDAYS,
  WEEKEND,
  WORKDAYS,
  defaultRecurrence,
  emptySchedule,
  fromLocalInput,
  intervalMinutes,
  intervalParts,
  normalizeWeekdays,
  recurrenceProblem,
  recurrenceText,
  scheduleInputOf,
  scheduleProblems,
  targetPrompt,
  toLocalInput,
  type IntervalUnit,
  type ScheduleProblem,
} from "@/lib/schedules";

const NONE = "none";
const PREVIEW_DELAY_MS = 300;

function problemText(t: TFunction, problem: ScheduleProblem): string {
  return problem.kind === "recurrence"
    ? t(`schedules.problem.recurrence.${problem.problem}`, { min: MIN_INTERVAL, max: MAX_MONTH_DAY })
    : t(`schedules.problem.${problem.kind}`, { max: MAX_SCHEDULE_NAME });
}

/**
 * Cria ou muda um agendamento: quando (com a frase e as próximas cinco datas, calculadas pelo daemon enquanto
 * edita) e o que roda (um bot, uma tarefa comum ou um workflow). Com `onSubmit`, é rascunho de um bot ainda não salvo: devolve
 * o agendamento em vez de gravar.
 */
export function ScheduleDialog({ open, editing, initial, lockBot = false, onClose, onSubmit }: {
  open: boolean;
  editing: Schedule | null;
  /** Como começa um agendamento novo (o alvo já escolhido, por exemplo). */
  initial?: ScheduleInput;
  /** O alvo é o bot de `initial` e não muda (agendamento criado pelo bot). */
  lockBot?: boolean;
  onClose: () => void;
  onSubmit?: (input: ScheduleInput) => void;
}) {
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      {open && (
        <ScheduleDialogForm
          key={editing?.id ?? "new"}
          editing={editing}
          initial={initial}
          lockBot={lockBot}
          onClose={onClose}
          onSubmit={onSubmit}
        />
      )}
    </Dialog>
  );
}

function ScheduleDialogForm({ editing, initial, lockBot, onClose, onSubmit }: {
  editing: Schedule | null;
  initial?: ScheduleInput;
  lockBot: boolean;
  onClose: () => void;
  onSubmit?: (input: ScheduleInput) => void;
}) {
  const { t } = useTranslation();
  const save = useSaveSchedule();
  const workflows = useWorkflows().data;
  const [draft, setDraft] = useState<ScheduleInput>(() => (editing ? scheduleInputOf(editing) : initial ?? emptySchedule()));
  const [tried, setTried] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // O alvo travado num bot ainda não salvo fica sem id até o bot ser criado.
  const problems = scheduleProblems(draft, Date.now(), editing?.recurrence, editing?.enabled, workflows).filter((p) => !(lockBot && p.kind === "bot"));
  const set = (patch: Partial<ScheduleInput>) => setDraft((d) => ({ ...d, ...patch }));
  const shown = (kind: ScheduleProblem["kind"]) => (tried ? problems.find((p) => p.kind === kind) : undefined);
  const recurrenceIssue = problems.find((p) => p.kind === "recurrence");

  const submit = async () => {
    setTried(true);
    setError(null);
    if (problems.length > 0) return;
    const input = { ...draft, name: draft.name.trim(), target: draft.target.kind === "workflow" ? draft.target : { ...draft.target, prompt: draft.target.prompt.trim() } };
    if (onSubmit) {
      onSubmit(input);
      onClose();
      return;
    }
    try {
      await save.mutateAsync({ id: editing?.id ?? null, input });
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("schedules.saveError"));
    }
  };

  const nameProblem = shown("name");
  return (
    <DialogContent className="modal-lg gap-4">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{editing ? t("schedules.dialog.editTitle", { name: editing.name }) : t("schedules.dialog.newTitle")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("schedules.dialog.description")}</DialogDescription>
        </div>

        <Field invalid={nameProblem ? true : undefined}>
          <FieldLabel>{t("schedules.field.name")}</FieldLabel>
          <Input value={draft.name} onChange={(e) => set({ name: e.currentTarget.value })} placeholder={t("schedules.field.namePlaceholder")} autoComplete="off" />
          {nameProblem && <FieldDescription className="text-failed">{problemText(t, nameProblem)}</FieldDescription>}
        </Field>

        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_16rem]">
          <section aria-labelledby="schedule-when" className="flex min-w-0 flex-col gap-3">
            <h3 id="schedule-when" className="text-sm font-semibold">{t("schedules.when.title")}</h3>
            <RecurrenceEditor value={draft.recurrence} onChange={(recurrence) => set({ recurrence })} />
            {(tried || draft.recurrence.every !== "once") && recurrenceIssue && (
              <p role="alert" className="text-failed text-sm">{problemText(t, recurrenceIssue)}</p>
            )}
          </section>
          <Preview recurrence={recurrenceIssue ? null : draft.recurrence} />
        </div>

        <section aria-labelledby="schedule-what" className="flex flex-col gap-3">
          <h3 id="schedule-what" className="text-sm font-semibold">{t("schedules.what.title")}</h3>
          <TargetEditor
            value={draft.target}
            lockBot={lockBot}
            problems={tried ? problems : []}
            onChange={(target) => set({ target })}
          />
        </section>

        <section aria-labelledby="schedule-options" className="flex flex-col gap-2">
          <h3 id="schedule-options" className="text-sm font-semibold">{t("schedules.options.title")}</h3>
          <SwitchRow label={t("schedules.field.enabled")} hint={t("schedules.field.enabledHint")} checked={draft.enabled ?? true}
            onChange={(enabled) => set({ enabled })} />
          <SwitchRow label={t("schedules.field.skipIfRunning")} hint={t("schedules.field.skipIfRunningHint")} checked={draft.skip_if_running ?? true}
            onChange={(skip_if_running) => set({ skip_if_running })} />
          <SwitchRow label={t("schedules.field.catchUp")} hint={t("schedules.field.catchUpHint")} checked={draft.catch_up ?? false}
            onChange={(catch_up) => set({ catch_up })} />
        </section>

        {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("botLinks.cancel")}</DialogClose>
          <Button onClick={() => void submit()} disabled={save.isPending} className={PRIMARY}>
            {onSubmit ? t("schedules.dialog.add") : t("schedules.dialog.save")}
          </Button>
        </div>
      </DialogContent>
  );
}

function SwitchRow({ label, hint, checked, onChange }: { label: string; hint: string; checked: boolean; onChange: (value: boolean) => void }) {
  return (
    <Field>
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-0.5">
          <FieldLabel>{label}</FieldLabel>
          <FieldDescription>{hint}</FieldDescription>
        </div>
        <Switch checked={checked} onCheckedChange={onChange}><SwitchThumb /></Switch>
      </div>
    </Field>
  );
}

/** Uma vez, a cada N, diário com os dias da semana ou mensal; a frase embaixo diz o que ficou. */
export function RecurrenceEditor({ value, onChange }: { value: Recurrence; onChange: (value: Recurrence) => void }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-3">
      <SegmentedControl
        aria-label={t("schedules.when.kind")}
        value={value.every}
        onValueChange={(v) => {
          const kind = RECURRENCE_KINDS.find((k) => k === v);
          if (kind && kind !== value.every) onChange(defaultRecurrence(kind, value));
        }}
        className="w-full"
      >
        <SegmentedControlIndicator />
        {RECURRENCE_KINDS.map((kind) => (
          <SegmentedControlItem key={kind} value={kind} className="flex-1">{t(`schedules.kind.${kind}`)}</SegmentedControlItem>
        ))}
      </SegmentedControl>
      {value.every === "once" && (
        <Field>
          <FieldLabel>{t("schedules.when.at")}</FieldLabel>
          <Input type="datetime-local" value={toLocalInput(value.at)} onChange={(e) => onChange({ every: "once", at: fromLocalInput(e.currentTarget.value) })} />
        </Field>
      )}
      {value.every === "interval" && <IntervalField minutes={value.minutes} onChange={(minutes) => onChange({ every: "interval", minutes })} />}
      {value.every === "daily" && (
        <>
          <TimeField value={value.time} onChange={(time) => onChange({ ...value, time })} />
          <WeekdaysField value={value.weekdays} onChange={(weekdays) => onChange({ ...value, weekdays })} />
        </>
      )}
      {value.every === "monthly" && (
        <div className="grid gap-3 sm:grid-cols-2">
          <Field>
            <FieldLabel>{t("schedules.when.day")}</FieldLabel>
            <NumberInput value={value.day} min={1} max={MAX_MONTH_DAY} onValueChange={(day) => day != null && onChange({ ...value, day })}>
              <NumberStepper />
            </NumberInput>
            <FieldDescription>{t("schedules.when.dayHint", { max: MAX_MONTH_DAY })}</FieldDescription>
          </Field>
          <TimeField value={value.time} onChange={(time) => onChange({ ...value, time })} />
        </div>
      )}
      {recurrenceProblem(value, Date.now(), false) === null && (
        <p className="text-sm" aria-live="polite">
          <span className="text-muted-fg">{t("schedules.when.sentence")}</span> <strong className="font-medium">{recurrenceText(t, value)}</strong>
        </p>
      )}
    </div>
  );
}

function NumberStepper() {
  const { t } = useTranslation();
  return (
    <NumberInputGroup>
      <NumberInputDecrement aria-label={t("schedules.when.decrease")}><MinusIcon aria-hidden /></NumberInputDecrement>
      <NumberInputControl />
      <NumberInputIncrement aria-label={t("schedules.when.increase")}><PlusIcon aria-hidden /></NumberInputIncrement>
    </NumberInputGroup>
  );
}

function IntervalField({ minutes, onChange }: { minutes: number; onChange: (minutes: number) => void }) {
  const { t } = useTranslation();
  const parts = intervalParts(minutes);
  const [unit, setUnit] = useState<IntervalUnit>(parts.unit);
  // A unidade escolhida vale mesmo quando o número cabe numa maior (90 min continua em minutos).
  const value = unit === parts.unit ? parts.value : minutes / intervalMinutes(1, unit);
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <Field>
        <FieldLabel>{t("schedules.when.every")}</FieldLabel>
        <NumberInput value={value} min={1} onValueChange={(n) => n != null && onChange(intervalMinutes(n, unit))}>
          <NumberStepper />
        </NumberInput>
        <FieldDescription>{t("schedules.when.intervalHint", { min: MIN_INTERVAL, days: MAX_INTERVAL / 1440 })}</FieldDescription>
      </Field>
      <Field>
        <FieldLabel>{t("schedules.when.unit")}</FieldLabel>
        <Select
          value={unit}
          items={INTERVAL_UNITS.map((u) => ({ value: u, label: t(`schedules.unit.${u}`) }))}
          onValueChange={(v) => {
            const next = INTERVAL_UNITS.find((u) => u === v);
            if (!next) return;
            setUnit(next);
            onChange(intervalMinutes(Math.max(1, Math.round(value)), next));
          }}
        >
          <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
          <SelectContent>
            {INTERVAL_UNITS.map((u) => <SelectItem key={u} value={u}>{t(`schedules.unit.${u}`)}</SelectItem>)}
          </SelectContent>
        </Select>
      </Field>
    </div>
  );
}

function TimeField({ value, onChange }: { value: string; onChange: (time: string) => void }) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{t("schedules.when.time")}</FieldLabel>
      <TimeInput value={value || null} hourCycle={24} onValueChange={(v) => v && onChange(v)} />
      <FieldDescription>{t("schedules.when.timeHint")}</FieldDescription>
    </Field>
  );
}

function WeekdaysField({ value, onChange }: { value: number[]; onChange: (weekdays: number[]) => void }) {
  const { t } = useTranslation();
  const days = normalizeWeekdays(value);
  // Lista vazia é "todo dia": os sete aparecem marcados.
  const pressed = (days.length === 0 ? [...WEEKDAYS] : days).map(String);
  return (
    <div className="flex flex-col gap-2">
      <span className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-sm font-medium">{t("schedules.when.weekdays")}</span>
        <span className="flex flex-wrap gap-1">
          <Button onClick={() => onChange([])} className="text-xs">{t("schedules.when.everyDay")}</Button>
          <Button onClick={() => onChange([...WORKDAYS])} className="text-xs">{t("schedules.when.workdays")}</Button>
          <Button onClick={() => onChange([...WEEKEND])} className="text-xs">{t("schedules.when.weekend")}</Button>
        </span>
      </span>
      <ToggleGroup
        multiple
        aria-label={t("schedules.when.weekdays")}
        value={pressed}
        onValueChange={(next: string[], details) => {
          const chosen = normalizeWeekdays(next.map(Number));
          // Desmarcar o último dia deixaria a lista vazia, que é "todo dia": fica como estava.
          if (next.length === 0) {
            details.cancel();
            return;
          }
          onChange(chosen);
        }}
        className="flex flex-wrap gap-1"
      >
        {WEEKDAYS.map((d) => (
          <Toggle key={d} value={String(d)} aria-label={t(`schedules.weekday.${d}`)} className="min-w-12 text-xs">
            {t(`schedules.weekdayShort.${d}`)}
          </Toggle>
        ))}
      </ToggleGroup>
    </div>
  );
}

/** As próximas cinco datas, como o daemon calcula (com o fuso e o horário de verão do computador). */
function Preview({ recurrence }: { recurrence: Recurrence | null }) {
  const { t } = useTranslation();
  const key = recurrence ? JSON.stringify(recurrence) : null;
  const [debouncedKey, setDebouncedKey] = useState<string | null>(key);
  useEffect(() => {
    const timer = setTimeout(() => setDebouncedKey(key), PREVIEW_DELAY_MS);
    return () => clearTimeout(timer);
  }, [key]);
  const debounced = useMemo(() => (debouncedKey ? (JSON.parse(debouncedKey) as Recurrence) : null), [debouncedKey]);
  const preview = useSchedulePreview(debounced);
  const now = Date.now();
  return (
    <section aria-labelledby="schedule-preview" className="bg-muted flex flex-col gap-2 rounded-lg p-3">
      <h3 id="schedule-preview" className="text-sm font-semibold">{t("schedules.preview.title")}</h3>
      {recurrence === null ? (
        <p className="text-muted-fg text-xs">{t("schedules.preview.invalid")}</p>
      ) : preview.isError ? (
        <p className="text-muted-fg text-xs">{t("schedules.preview.error")}</p>
      ) : !preview.data ? (
        <p role="status" className="av-shimmer text-muted-fg text-xs">{t("botLinks.loading")}</p>
      ) : preview.data.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("schedules.preview.none")}</p>
      ) : (
        <ol aria-label={t("schedules.preview.title")} className="flex flex-col gap-1 text-xs tabular-nums">
          {preview.data.map((at) => (
            <li key={at} className="flex flex-wrap justify-between gap-x-2">
              <span>{dateTimeShort(at)}</span>
              <span className="text-muted-fg">{fromNow(at, now)}</span>
            </li>
          ))}
        </ol>
      )}
      <p className="text-muted-fg text-xs">{t("schedules.preview.localTime")}</p>
    </section>
  );
}

function TargetEditor({ value, lockBot, problems, onChange }: {
  value: ScheduleTarget;
  lockBot: boolean;
  problems: ScheduleProblem[];
  onChange: (value: ScheduleTarget) => void;
}) {
  const { t } = useTranslation();
  const bots = useBots();
  const projects = useProjects();
  const presets = usePresets();
  const has = (kind: ScheduleProblem["kind"]) => problems.find((p) => p.kind === kind);
  const botItems = (bots.data ?? []).map((b) => ({ value: b.id, label: b.name }));
  const projectItems = (projects.data ?? []).map((p) => ({ value: p.id, label: p.name }));
  const presetItems = [{ value: NONE, label: t("botLinks.bot.noPreset") }, ...(presets.data ?? []).map((p) => ({ value: p.id, label: p.name }))];
  const bot = has("bot");
  const project = has("project");
  const prompt = has("prompt");
  const workflow = has("workflow");
  const inputs = has("inputs");
  const projectField = value.kind !== "bot" && (
    <Field invalid={project ? true : undefined}>
      <FieldLabel>{t("schedules.what.project")}</FieldLabel>
      <Select value={value.project_id || null} items={projectItems} placeholder={t("botLinks.link.chooseProject")}
        onValueChange={(v) => typeof v === "string" && onChange({ ...value, project_id: v })}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {projectItems.map((p) => <SelectItem key={p.value} value={p.value}>{p.label}</SelectItem>)}
        </SelectContent>
      </Select>
      {project && <FieldDescription className="text-failed">{problemText(t, project)}</FieldDescription>}
    </Field>
  );

  return (
    <div className="flex flex-col gap-3">
      {!lockBot && (
        <SegmentedControl
          aria-label={t("schedules.what.kind")}
          value={value.kind}
          onValueChange={(v) => {
            if (v === value.kind) return;
            // O que já foi escolhido passa para o outro tipo, quando ele também tem.
            const prompt = targetPrompt(value);
            const project_id = value.kind === "bot" ? "" : value.project_id;
            if (v === "bot") onChange({ kind: "bot", bot_id: "", prompt });
            if (v === "task") onChange({ kind: "task", project_id, preset_id: null, prompt });
            if (v === "workflow") onChange({ kind: "workflow", project_id, workflow: "", inputs: {} });
          }}
          className="w-full"
        >
          <SegmentedControlIndicator />
          <SegmentedControlItem value="bot" className="flex-1">{t("schedules.what.bot")}</SegmentedControlItem>
          <SegmentedControlItem value="task" className="flex-1">{t("schedules.what.task")}</SegmentedControlItem>
          <SegmentedControlItem value="workflow" className="flex-1">{t("schedules.what.workflow")}</SegmentedControlItem>
        </SegmentedControl>
      )}
      {value.kind === "bot" ? (
        <>
          {!lockBot && (
            <Field invalid={bot ? true : undefined}>
              <FieldLabel>{t("schedules.what.whichBot")}</FieldLabel>
              <Select value={value.bot_id || null} items={botItems} placeholder={t("schedules.what.chooseBot")}
                onValueChange={(v) => typeof v === "string" && onChange({ ...value, bot_id: v })}>
                <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
                <SelectContent>
                  {(bots.data ?? []).map((b) => (
                    <SelectItem key={b.id} value={b.id}>
                      <span className="flex items-center gap-2"><EntityAvatar avatar={b.avatar} name={b.name} size="xs" /> {b.name}</span>
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              {bot && <FieldDescription className="text-failed">{problemText(t, bot)}</FieldDescription>}
            </Field>
          )}
          <Field>
            <FieldLabel>{t("schedules.what.botPrompt")}</FieldLabel>
            <Textarea rows={3} value={value.prompt} onChange={(e) => onChange({ ...value, prompt: e.currentTarget.value })}
              placeholder={t("schedules.what.botPromptPlaceholder")} />
            <FieldDescription>{t("schedules.what.botPromptHint")}</FieldDescription>
          </Field>
        </>
      ) : value.kind === "workflow" ? (
        <>
          {projectField}
          <WorkflowPicker name={value.workflow} inputs={value.inputs}
            problem={workflow && problemText(t, workflow)} inputsProblem={inputs && problemText(t, inputs)}
            onChange={(name, values) => onChange({ ...value, workflow: name, inputs: values })} />
          <p className="text-muted-fg text-xs">{t("schedules.what.workflowHint")}</p>
        </>
      ) : (
        <>
          <div className="grid gap-3 sm:grid-cols-2">
            {projectField}
            <Field>
              <FieldLabel>{t("schedules.what.preset")}</FieldLabel>
              <Select value={value.preset_id ?? NONE} items={presetItems}
                onValueChange={(v) => typeof v === "string" && onChange({ ...value, preset_id: v === NONE ? null : v })}>
                <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value={NONE}>{t("botLinks.bot.noPreset")}</SelectItem>
                  {(presets.data ?? []).map((p) => (
                    <SelectItem key={p.id} value={p.id}>
                      <span className="flex items-center gap-2"><EntityAvatar avatar={p.avatar} name={p.name} size="xs" /> {p.name}</span>
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
          </div>
          <Field invalid={prompt ? true : undefined}>
            <FieldLabel>{t("schedules.what.taskPrompt")}</FieldLabel>
            <Textarea rows={3} value={value.prompt} onChange={(e) => onChange({ ...value, prompt: e.currentTarget.value })} />
            {prompt ? <FieldDescription className="text-failed">{problemText(t, prompt)}</FieldDescription>
              : <FieldDescription>{t("schedules.what.taskPromptHint")}</FieldDescription>}
          </Field>
        </>
      )}
    </div>
  );
}
