import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon } from "lucide-react";
import type { ContinuousMode, ContinuousPolicy, ContinuousState, Project } from "@/api";
import { relative } from "@/lib/format";
import { useContinuousWork, usePresets, useSetContinuousWork } from "@/lib/daemon";

const LOCAL = "local";
const NO_PRESET = "none";
const MODES: ContinuousMode[] = ["off", "simulate", "active"];
const DAYS = [0, 1, 2, 3, 4, 5, 6];
const HOURS = Array.from({ length: 24 }, (_, hour) => hour);
/** Quantas decisões a lista mostra antes de resumir o resto. */
const SHOWN = 12;

const hour = (value: number) => `${String(value).padStart(2, "0")}:00`;

/**
 * Trabalho contínuo do projeto: o daemon inicia sozinho as tarefas planejadas que a política autoriza. As
 * decisões e os motivos vêm do daemon; aqui só se edita a política e se mostra o que ele faria.
 */
export function ContinuousWork({ project }: { project: Project }) {
  const { t } = useTranslation();
  const query = useContinuousWork(project.id);
  const state = query.data;
  return (
    <section aria-labelledby="pv-continuous" className="flex flex-col gap-2">
      <div className="min-w-0">
        <h3 id="pv-continuous" className="text-sm font-medium">{t("continuous.title")}</h3>
        <p className="text-muted-fg text-xs">{t("continuous.hint")}</p>
      </div>
      {state ? <Loaded key={JSON.stringify(state.policy)} project={project} state={state} />
        : <p className="text-muted-fg text-sm">{query.isError ? t("continuous.loadError") : t("continuous.loading")}</p>}
    </section>
  );
}

function Loaded({ project, state }: { project: Project; state: ContinuousState }) {
  const { t } = useTranslation();
  const save = useSetContinuousWork(project.id);
  const presets = usePresets().data ?? [];
  const [draft, setDraft] = useState<ContinuousPolicy>(state.policy);
  const set = (patch: Partial<ContinuousPolicy>) => setDraft((current) => ({ ...current, ...patch }));
  const dirty = JSON.stringify(draft) !== JSON.stringify(state.policy);
  // As fontes que existem no plano, mais as já autorizadas: a lista não é fechada.
  const sources = [...new Set([LOCAL, ...state.policy.sources, ...state.decisions.map((d) => d.source)])];
  const sourceLabel = (source: string) => (source === LOCAL ? t("continuous.source.local") : source);
  const toggle = <T,>(list: T[], value: T, on: boolean) => (on ? [...list.filter((v) => v !== value), value] : list.filter((v) => v !== value));
  const modes = MODES.map((mode) => ({ value: mode, label: t(`continuous.mode.${mode}`) }));
  const presetOptions = [{ value: NO_PRESET, label: t("continuous.presetDefault") }, ...presets.map((p) => ({ value: p.id, label: p.name }))];
  const hours = HOURS.map((value) => ({ value: String(value), label: hour(value) }));
  const starting = state.decisions.filter((d) => d.start);
  const shown = state.decisions.slice(0, SHOWN);
  const submit = () => save.mutate({ ...draft, per_hour: Math.max(1, Math.min(state.cap, Math.round(draft.per_hour) || 1)) }, {
    onError: (error: Error) => toast.error(t("continuous.saveError"), { description: error.message }),
  });
  return (
    <>
      <form className="flex flex-col gap-3" onSubmit={(event) => { event.preventDefault(); submit(); }}>
        <div className="flex flex-wrap items-end gap-3">
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted-fg">{t("continuous.mode")}</span>
            <Select value={draft.mode} items={modes} onValueChange={(value) => value && set({ mode: value as ContinuousMode })}>
              <SelectTrigger aria-label={t("continuous.mode")}><SelectValue /></SelectTrigger>
              <SelectContent>{modes.map((m) => <SelectItem key={m.value} value={m.value}>{m.label}</SelectItem>)}</SelectContent>
            </Select>
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted-fg">{t("continuous.preset")}</span>
            <Select value={draft.preset_id ?? NO_PRESET} items={presetOptions}
              onValueChange={(value) => value && set({ preset_id: value === NO_PRESET ? null : value })}>
              <SelectTrigger aria-label={t("continuous.preset")}><SelectValue /></SelectTrigger>
              <SelectContent>{presetOptions.map((p) => <SelectItem key={p.value} value={p.value}>{p.label}</SelectItem>)}</SelectContent>
            </Select>
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted-fg">{t("continuous.perHour", { cap: state.cap })}</span>
            <Input type="number" min={1} max={state.cap} step={1} className="w-20 tabular-nums" aria-label={t("continuous.perHour", { cap: state.cap })}
              value={String(draft.per_hour)} onChange={(event) => set({ per_hour: Number(event.currentTarget.value) })} />
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted-fg">{t("continuous.from")}</span>
            <Select value={String(draft.from_hour)} items={hours} onValueChange={(value) => value && set({ from_hour: Number(value) })}>
              <SelectTrigger aria-label={t("continuous.from")}><SelectValue /></SelectTrigger>
              <SelectContent>{hours.map((h) => <SelectItem key={h.value} value={h.value}>{h.label}</SelectItem>)}</SelectContent>
            </Select>
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted-fg">{t("continuous.to")}</span>
            <Select value={String(draft.to_hour)} items={hours} onValueChange={(value) => value && set({ to_hour: Number(value) })}>
              <SelectTrigger aria-label={t("continuous.to")}><SelectValue /></SelectTrigger>
              <SelectContent>{hours.map((h) => <SelectItem key={h.value} value={h.value}>{h.label}</SelectItem>)}</SelectContent>
            </Select>
          </label>
          <Button type="submit" disabled={!dirty || save.isPending}>{t("continuous.save")}</Button>
        </div>
        <p className="text-muted-fg text-xs">
          {draft.from_hour === draft.to_hour ? t("continuous.allDay") : t("continuous.window", { from: hour(draft.from_hour), to: hour(draft.to_hour) })}
        </p>
        <fieldset className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
          <legend className="text-muted-fg mb-1 text-xs">{t("continuous.days")}</legend>
          {DAYS.map((day) => (
            <label key={day} data-slot="label" className="flex items-center gap-2">
              <Checkbox checked={draft.days.length === 0 || draft.days.includes(day)}
                onCheckedChange={(on) => {
                  const all = draft.days.length === 0 ? DAYS : draft.days;
                  const next = toggle(all, day, on === true).sort((a, b) => a - b);
                  // Lista vazia vale todo dia: o último marcado não sai.
                  if (!next.length) return;
                  set({ days: next.length === DAYS.length ? [] : next });
                }}>
                <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
              </Checkbox>
              {t(`continuous.day.${day}`)}
            </label>
          ))}
        </fieldset>
        <fieldset className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
          <legend className="text-muted-fg mb-1 text-xs">{t("continuous.sources")}</legend>
          {sources.map((source) => (
            <label key={source} data-slot="label" className="flex items-center gap-2">
              <Checkbox checked={draft.sources.includes(source)} onCheckedChange={(on) => set({ sources: toggle(draft.sources, source, on === true) })}>
                <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
              </Checkbox>
              {sourceLabel(source)}
            </label>
          ))}
        </fieldset>
      </form>
      {state.policy.mode !== "off" && !state.clock && <p role="status" className="text-failed text-sm">{t("continuous.clockOff")}</p>}
      {state.policy.mode !== "off" && state.paused && <p role="status" className="text-muted-fg text-sm">{t("continuous.paused")}</p>}
      {state.policy.mode !== "off" && (
        <div className="flex flex-col gap-1">
          <h4 className="text-xs font-medium">
            {state.policy.mode === "simulate" ? t("continuous.wouldStart", { count: starting.length }) : t("continuous.willStart", { count: starting.length })}
          </h4>
          {shown.length === 0 ? <p className="text-muted-fg text-sm">{t("continuous.noItems")}</p> : (
            <ul aria-label={t("continuous.decisions")} className="flex flex-col text-sm">
              {shown.map((d) => (
                <li key={`${d.origin} ${d.version}`} className="border-line flex items-baseline justify-between gap-3 border-t py-1">
                  <span className="min-w-0 truncate">{d.title}</span>
                  <span className={d.start ? "shrink-0 text-xs font-medium" : "text-muted-fg shrink-0 text-xs"}>{t(`continuous.reason.${d.reason}`)}</span>
                </li>
              ))}
            </ul>
          )}
          {state.decisions.length > shown.length && (
            <p className="text-muted-fg text-xs">{t("continuous.more", { count: state.decisions.length - shown.length })}</p>
          )}
        </div>
      )}
      {state.runs.length > 0 && (
        <div className="flex flex-col gap-1">
          <h4 className="text-xs font-medium">{t("continuous.runs")}</h4>
          <ul aria-label={t("continuous.runs")} className="flex flex-col text-sm">
            {state.runs.map((run) => (
              <li key={`${run.origin} ${run.version}`} className="border-line flex items-baseline justify-between gap-3 border-t py-1">
                {run.task ? <Link to="/tasks/$taskId" params={{ taskId: run.task }} className="min-w-0 truncate">{run.title}</Link>
                  : <span className="min-w-0 truncate">{run.title}</span>}
                <span className={run.outcome === "failed" ? "text-failed shrink-0 text-xs" : "text-muted-fg shrink-0 text-xs"} title={run.detail}>
                  {run.outcome === "failed" ? t("continuous.runFailed") : relative(run.at, Date.now())}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </>
  );
}
