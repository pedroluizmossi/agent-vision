import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { RotateCcwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import type { SubtaskLimit, SubtaskLimits } from "@/api";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useSaveSubtaskLimits, useSystem } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { fieldLabel, systemField, systemTarget } from "@/lib/system-fields";

const ITEMS: readonly (readonly [id: string, field: keyof SubtaskLimits])[] = [
  ["maxDepth", "max_depth"],
  ["maxActive", "max_active"],
  ["maxTreeTasks", "max_tree_tasks"],
  ["maxWatches", "max_watches"],
  ["maxFindingWakes", "max_finding_wakes"],
];

/**
 * Limites de orquestração editáveis no app (subtarefas, esperas e achados). Salva ao sair do campo ou com Enter e
 * o daemon aplica na hora; se a variável `AV_*` correspondente estiver definida, a linha fica travada.
 */
export function SubtaskLimitsPanel() {
  const { t } = useTranslation();
  const system = useSystem(true);
  const editable = system.data?.subtask_limits;
  if (!editable) {
    return system.isError
      ? <p role="alert" className="text-failed text-sm">{system.error.message}</p>
      : null;
  }
  const visible = ITEMS.filter(([, field]) => editable[field] != null);
  if (visible.length === 0) return null;
  const windowHours = system.data?.limits.tree_tasks_window_hours;
  const windowLabel = windowHours == null ? undefined
    : windowHours > 0
      ? t("settings.system.treeTasksWindowValue", { count: windowHours })
      : t("settings.system.treeTasksWindowAll");
  return (
    <SettingsGroup title={t("subtaskLimits.title")} description={t("subtaskLimits.description")}>
      {visible.map(([id, field]) => (
        <SubtaskLimitLine key={id} id={id} field={field} limit={editable[field]!} note={id === "maxTreeTasks" && windowLabel ? `${t("settings.system.treeTasksWindow")}: ${windowLabel}` : undefined} />
      ))}
    </SettingsGroup>
  );
}

function SubtaskLimitLine({ id, field, limit, note }: { id: string; field: keyof SubtaskLimits; limit: SubtaskLimit; note?: string }) {
  const { t } = useTranslation();
  const save = useSaveSubtaskLimits();
  const [draft, setDraft] = useState<string | null>(null);
  const hintId = useId();
  const row = systemField(id);
  const label = row ? fieldLabel(row, t) : id;
  const origin = limit.locked ? "env" : limit.saved != null ? "app" : null;
  // Só o rascunho que foi enviado sai do campo: o que se digitou enquanto gravava continua ali.
  const change = (value: number | null) =>
    save.mutate({ [field]: value }, { onSettled: () => setDraft((now) => (now === String(value) ? null : now)) });
  const commit = () => {
    if (draft === null) return;
    const typed = Number(draft);
    const next = draft.trim() && Number.isFinite(typed)
      ? Math.max(limit.min, Math.min(limit.max, Math.round(typed)))
      : limit.value;
    // Com uma gravação a caminho, o valor de agora é o dela.
    const sending = save.isPending ? save.variables?.[field] : undefined;
    if (next === (sending === undefined ? limit.value : sending)) {
      if (sending === undefined) setDraft(null);
      return;
    }
    setDraft(String(next));
    change(next);
  };
  return (
    <div data-system-field={id} className={cx("border-s-2 transition-colors", !limit.locked && limit.saved != null ? "border-s-primary" : "border-s-transparent")}>
      <SettingLine
        id={systemTarget(id)}
        label={(
          <span className="inline-flex flex-wrap items-center gap-1.5">
            <span>{label}</span>
            {origin && (
              <span className={cx("border-line text-muted-fg rounded-pill border px-1.5 text-[11px] leading-4 font-normal", origin === "env" && "text-fg")}>
                {t(`settings.system.origin.${origin}`)}
              </span>
            )}
            {!limit.locked && limit.saved != null && (
              <Button
                type="button"
                aria-label={t("settings.reset", { label })}
                title={t("settings.reset", { label })}
                disabled={save.isPending}
                onClick={() => change(null)}
                className="text-muted-fg -my-1 h-auto border-transparent bg-transparent p-1 shadow-none"
              >
                <RotateCcwIcon aria-hidden className="size-3.5" />
              </Button>
            )}
          </span>
        )}
        hint={(
          <span id={hintId}>
            {limit.locked
              ? t("settings.system.limitLocked", { name: limit.env_var })
              : t(`settings.system.${id}Hint`, { min: limit.min, max: limit.max, default: limit.default })}
            {limit.locked && limit.saved != null && ` ${t("settings.system.limitKept", { value: limit.saved })}`}
          </span>
        )}
        detail={(note || save.isError) && (
          <>
            {note && <p className="text-muted-fg text-xs">{note}</p>}
            {save.isError && <p role="alert" className="text-failed text-xs">{t("settings.system.limitError", { error: save.error.message })}</p>}
          </>
        )}
      >
        <Input
          type="number"
          inputMode="numeric"
          step={1}
          min={limit.min}
          max={limit.max}
          className="w-24 tabular-nums"
          aria-label={label}
          aria-describedby={hintId}
          disabled={limit.locked}
          value={draft ?? String(limit.value)}
          onChange={(e) => {
            if (save.isError) save.reset();
            setDraft(e.currentTarget.value);
          }}
          onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }}
          onBlur={commit}
        />
      </SettingLine>
    </div>
  );
}
