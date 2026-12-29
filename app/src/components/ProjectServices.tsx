import { useTranslation } from "react-i18next";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { Project } from "@/api";
import { useServicePrefs, useSetServicePrefs } from "@/lib/services";
import { ServicePicker } from "./ServicePicker";

/** Os serviços na página do projeto: quais aparecem nele e se as conversas dele cadastram (ADR 0082). */
export function ProjectServices({ project }: { project: Project }) {
  const { t } = useTranslation();
  const { prefs } = useServicePrefs(project.id);
  const set = useSetServicePrefs();
  return (
    <section aria-labelledby="pv-services" className="flex flex-col gap-2">
      <h2 id="pv-services" className="text-sm font-medium">{t("projectServices.title")}</h2>
      <ServicePicker project={project} />
      {prefs && (
        <Field>
          <div className="flex items-center gap-2">
            <Switch checked={prefs.create} disabled={set.isPending}
              onCheckedChange={(create) => set.mutate({ project: project.id, prefs: { ...prefs, create } })}>
              <SwitchThumb />
            </Switch>
            <FieldLabel>{t("projectServices.create")}</FieldLabel>
          </div>
        </Field>
      )}
      <p className="text-muted-fg text-xs">{t("projectServices.createHint")}</p>
      {set.error && <p role="alert" className="text-failed text-sm">{set.error.message || t("servicePicker.error")}</p>}
    </section>
  );
}
