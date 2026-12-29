import { useTranslation } from "react-i18next";
import { CheckIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import type { Project } from "@/api";
import { useProjects } from "@/lib/daemon";
import { useServicePrefs, useServices, useSetServicePrefs } from "@/lib/services";

/** Quais serviços, de qualquer projeto, aparecem neste (ADR 0082). A escolha fica no daemon e não impede ninguém de operá-los. */
export function ServicePicker({ project, onHide }: { project: Project; onHide?: (id: string) => void }) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const services = useServices().data ?? [];
  const query = useServicePrefs(project.id);
  const set = useSetServicePrefs();
  const { prefs } = query;
  const error = set.error ?? query.error;
  const nameOf = (id: string) => projects.find((p) => p.id === id)?.name ?? t("services.unknownProject");
  // Os do próprio projeto primeiro.
  const rows = [...services].sort((a, b) =>
    Number(b.project_id === project.id) - Number(a.project_id === project.id)
    || nameOf(a.project_id).localeCompare(nameOf(b.project_id)) || a.name.localeCompare(b.name));
  const shown = prefs?.shown ?? rows.map((s) => s.id);
  const save = (next: string[] | null) => prefs && set.mutate({ project: project.id, prefs: { ...prefs, shown: next } });
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <p className="text-muted-fg text-xs">{t("servicePicker.hint", { name: project.name })}</p>
      {prefs && rows.length === 0 && <p className="text-muted-fg text-sm">{t("servicePicker.empty")}</p>}
      {/* Enquanto não carrega, nada: mostrar tudo marcado enganaria. */}
      {prefs && rows.length > 0 && (
        <>
          <div role="group" aria-label={t("servicePicker.title", { name: project.name })} className="flex max-h-64 flex-col gap-1.5 overflow-y-auto">
            {rows.map((service) => (
              <label key={service.id} className="flex items-start gap-2 text-sm">
                <Checkbox checked={shown.includes(service.id)} disabled={set.isPending} className="mt-0.5"
                  onCheckedChange={(on) => {
                    save(on === true ? [...shown, service.id] : shown.filter((id) => id !== service.id));
                    if (on !== true) onHide?.(service.id);
                  }}>
                  <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
                </Checkbox>
                <span className="min-w-0 truncate">{service.name} <span className="text-muted-fg text-xs">{nameOf(service.project_id)}</span></span>
              </label>
            ))}
          </div>
          <Button disabled={prefs.shown === null || set.isPending} onClick={() => save(null)} className="h-7 self-start px-2 text-xs">
            {t("servicePicker.all")}
          </Button>
        </>
      )}
      {error && <p role="alert" className="text-failed text-sm">{error.message || t("servicePicker.error")}</p>}
    </div>
  );
}
