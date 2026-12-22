import { useTranslation } from "react-i18next";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { Project } from "@/api";
import { useSetTerminalDelegation, useTerminalDelegation } from "@/lib/daemon";

/** Se as CLIs abertas no terminal, nesta pasta, podem delegar pelo `av mcp`. */
export function ProjectTerminalDelegation({ project }: { project: Project }) {
  const { t } = useTranslation();
  const query = useTerminalDelegation();
  const set = useSetTerminalDelegation();
  const level = query.data?.[project.id] ?? null;
  const error = set.error ?? query.error;
  return (
    <section aria-labelledby="pv-terminal" className="flex flex-col gap-2">
      <h2 id="pv-terminal" className="text-sm font-medium">{t("terminalDelegation.title")}</h2>
      <p className="text-muted-fg text-xs">{t("terminalDelegation.hint")}</p>
      {/* Enquanto não carrega, nada: mostrar "desligada" enganaria. */}
      {query.data && (
        <Field>
          <div className="flex items-center gap-2">
            <Switch checked={level !== null} disabled={set.isPending}
              onCheckedChange={(on) => set.mutate({ project: project.id, autonomy: on ? "full" : null })}>
              <SwitchThumb />
            </Switch>
            <FieldLabel>{t("terminalDelegation.allow")}</FieldLabel>
          </div>
        </Field>
      )}
      {level === "read_only" && <p className="text-muted-fg text-xs">{t("terminalDelegation.readOnly")}</p>}
      {error && <p role="alert" className="text-failed text-sm">{error.message || t("terminalDelegation.error")}</p>}
    </section>
  );
}
