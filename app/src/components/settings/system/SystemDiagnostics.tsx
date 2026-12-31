import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ClipboardCopyIcon, DownloadIcon, FileTextIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { toast } from "@ui-sdk/react/toast";
import { api, type FormatStats } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { cx } from "@/lib/cx";
import { count, dateTime } from "@/lib/format";
import { diagnosticReport, type ReportInput } from "@/lib/system-diagnostics";

/** Os últimos erros e avisos do app e do daemon, que podem estar em arquivos diferentes. */
const recentErrors = async (): Promise<ReportInput["logs"]> =>
  Promise.all((["app", "daemon"] as const).map(async (file) => ({ file, entries: (await api.logs({ file, level: "warn", limit: 25 })).entries })));

/**
 * O relatório de `diagnosticReport` (lista fechada de campos, sem token nem credencial), mostrado inteiro antes de sair: quem
 * manda confere o texto que vai. A pasta do usuário vira `~` enquanto "Esconder caminhos pessoais" estiver ligado.
 */
export function DiagnosticsExport({ input }: { input: () => ReportInput }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [hidePaths, setHidePaths] = useState(true);
  // O que se confere é o que sai: o relatório fica parado enquanto o diálogo está aberto.
  const [base, setBase] = useState<ReportInput | null>(null);
  const usage = useQuery({ queryKey: ["diagnostics"], queryFn: api.diagnostics, enabled: open, retry: false, staleTime: Infinity, gcTime: 0 });
  const logs = useQuery({ queryKey: ["logs", "diagnostics"], queryFn: recentErrors, enabled: open, retry: false, staleTime: Infinity, gcTime: 0 });
  const report = base && !usage.isPending && !logs.isPending ? diagnosticReport({ ...base, usage: usage.data, logs: logs.data }, { hidePaths }) : null;
  const show = (next: boolean) => {
    if (next) setBase(input());
    setOpen(next);
  };
  const copy = () => report && navigator.clipboard.writeText(report).then(
    () => toast.success(t("settings.system.diagnosticsCopied")),
    (e: unknown) => toast.error(t("task.copyError"), { description: e instanceof Error ? e.message : undefined }),
  );
  const save = () => {
    if (!report) return;
    const url = URL.createObjectURL(new Blob([report], { type: "text/plain;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `agent-vision-diagnostics-${base!.now.toISOString().slice(0, 10)}.txt`;
    link.click();
    URL.revokeObjectURL(url);
  };
  return (
    <>
      <Button onClick={() => show(true)} className="h-auto gap-1.5 px-2 py-1 text-xs">
        <FileTextIcon aria-hidden className="size-3.5" />
        {t("settings.system.exportDiagnostics")}
      </Button>
      <Dialog open={open} onOpenChange={show}>
        <DialogBackdrop />
        <DialogContent className="modal-lg">
          <div className="flex min-h-0 flex-col gap-3">
            <div className="space-y-1">
              <DialogTitle className="text-lg font-semibold">{t("settings.system.exportDiagnostics")}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">{t("settings.system.exportDiagnosticsHint")}</DialogDescription>
            </div>
            <label data-slot="label" className="flex items-center gap-2 text-sm">
              <Switch checked={hidePaths} onCheckedChange={setHidePaths}><SwitchThumb /></Switch>
              {t("settings.system.hidePaths")}
            </label>
            {usage.error && <p role="alert" className="text-failed text-sm">{t("settings.system.exportNoUsage", { reason: usage.error.message })}</p>}
            {report == null
              ? <p role="status" className="av-shimmer text-muted-fg text-sm">{t("settings.system.exportLoading")}</p>
              : <pre tabIndex={0} aria-label={t("settings.system.exportPreview")} className="bg-muted max-h-[50vh] overflow-auto rounded-sm p-3 font-mono text-xs whitespace-pre-wrap break-words">{report}</pre>}
            <div className="flex flex-wrap justify-end gap-2">
              <DialogClose>{t("projects.cancel")}</DialogClose>
              <Button onClick={() => void copy()} disabled={!report}><ClipboardCopyIcon aria-hidden className="size-4" /> {t("settings.system.copyDiagnostics")}</Button>
              <Button onClick={save} disabled={!report} className="bg-primary text-primary-fg border-primary"><DownloadIcon aria-hidden className="size-4" /> {t("settings.system.saveDiagnostics")}</Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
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
