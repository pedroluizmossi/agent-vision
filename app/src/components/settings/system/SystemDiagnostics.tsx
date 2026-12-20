import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { ClipboardCopyIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { toast } from "@ui-sdk/react/toast";
import type { FormatStats } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { cx } from "@/lib/cx";
import { count, dateTime } from "@/lib/format";
import { diagnosticReport, type ReportInput } from "@/lib/system-diagnostics";

/**
 * "Copiar diagnóstico": o relatório de `diagnosticReport` (lista fechada de campos, sem token nem credencial),
 * com a pasta do usuário trocada por `~` enquanto "Esconder caminhos pessoais" estiver ligado.
 */
export function CopyDiagnostics({ input }: { input: () => ReportInput }) {
  const { t } = useTranslation();
  const [hidePaths, setHidePaths] = useState(true);
  const copy = () =>
    navigator.clipboard.writeText(diagnosticReport(input(), { hidePaths })).then(
      () => toast.success(t("settings.system.diagnosticsCopied")),
      (e: unknown) => toast.error(t("task.copyError"), { description: e instanceof Error ? e.message : undefined }),
    );
  return (
    <>
      <label data-slot="label" className="text-muted-fg flex items-center gap-1.5 text-xs">
        {t("settings.system.hidePaths")}
        <Switch checked={hidePaths} onCheckedChange={setHidePaths}><SwitchThumb /></Switch>
      </label>
      <Button onClick={() => void copy()} className="h-auto gap-1.5 px-2 py-1 text-xs">
        <ClipboardCopyIcon aria-hidden className="size-3.5" />
        {t("settings.system.copyDiagnostics")}
      </Button>
    </>
  );
}

/** Linhas de log das CLIs que nenhum parser reconheceu: sinal de que a CLI mudou o formato. */
export function FormatsSection({ formats }: { formats: readonly FormatStats[] }) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <div data-system-field="formats" className="flex flex-col gap-2 rounded-lg data-highlight:bg-primary/10">
      <p id={id} className="text-muted-fg text-xs">{t("settings.system.formatsHint")}</p>
      {formats.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("settings.system.formatsEmpty")}</p>
      ) : (
        <ul aria-label={t("settings.system.formats")} aria-describedby={id} className="border-line flex flex-col gap-3 rounded-lg border p-3 text-sm">
          {formats.map((f) => (
            <li key={`${f.agent}-${f.source}`} className="flex min-w-0 items-start gap-3">
              <AgentChip agent={f.agent} />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span>
                  <span className="font-medium">{t(f.source === "stream" ? "settings.system.formatStream" : "settings.system.formatSession")}</span>
                  {" · "}
                  <span className={cx(f.unknown_lines > 0 ? "text-failed" : "text-muted-fg")}>
                    {t("settings.system.formatUnknown", { unknown: count(f.unknown_lines), lines: count(f.lines) })}
                  </span>
                  {f.last_unknown_at && (
                    <span className="text-muted-fg"> · {t("settings.system.formatLastUnknown", { when: dateTime(f.last_unknown_at) })}</span>
                  )}
                </span>
                {f.unknown_types.length > 0 && (
                  <span className="text-muted-fg flex flex-wrap gap-x-3 gap-y-0.5 text-xs">
                    {f.unknown_types.map((u) => (
                      <code key={u.name} className="font-mono">
                        {t("settings.system.formatType", { name: u.name, count: count(u.count) })}
                      </code>
                    ))}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
