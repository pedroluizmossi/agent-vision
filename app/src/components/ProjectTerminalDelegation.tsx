import { useTranslation } from "react-i18next";
import { TriangleAlertIcon } from "lucide-react";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Autonomy, Project } from "@/api";
import { useSetTerminalDelegation, useTerminalDelegation } from "@/lib/daemon";

const OFF = "off";
const LEVELS: readonly Autonomy[] = ["read_only", "edit", "full"];

/** Até que autonomia as CLIs abertas no terminal, nesta pasta, podem delegar pelo `av mcp`. */
export function ProjectTerminalDelegation({ project }: { project: Project }) {
  const { t } = useTranslation();
  const query = useTerminalDelegation();
  const set = useSetTerminalDelegation();
  // Enquanto não carrega, nada escolhido: mostrar "Desligada" enganaria.
  const value = query.data ? query.data[project.id] ?? OFF : null;
  const options = [
    { value: OFF, label: t("terminalDelegation.off") },
    ...LEVELS.map((level) => ({ value: level as string, label: t(`delegate.autonomy.${level}`) })),
  ];
  const error = set.error ?? query.error;
  return (
    <section aria-labelledby="pv-terminal" className="flex flex-col gap-2">
      <h2 id="pv-terminal" className="text-sm font-medium">{t("terminalDelegation.title")}</h2>
      <p className="text-muted-fg text-xs">{t("terminalDelegation.hint")}</p>
      <Field className="max-w-72">
        <FieldLabel>{t("terminalDelegation.ceiling")}</FieldLabel>
        <Select value={value} items={options} disabled={!query.data || set.isPending}
          onValueChange={(v) => {
            if (v === value) return;
            set.mutate({ project: project.id, autonomy: LEVELS.find((level) => level === v) ?? null });
          }}>
          <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
          <SelectContent>
            {options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}
          </SelectContent>
        </Select>
      </Field>
      {value === "full" && (
        <p className="text-cancelled flex items-center gap-1.5 text-xs">
          <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" /> {t("terminalDelegation.fullWarning")}
        </p>
      )}
      {error && <p role="alert" className="text-failed text-sm">{error.message || t("terminalDelegation.error")}</p>}
    </section>
  );
}
