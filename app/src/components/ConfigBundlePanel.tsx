import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { FileInput, FileInputTrigger } from "@ui-sdk/react/file-input";
import { DownloadIcon, UploadIcon } from "lucide-react";
import { api, type ImportReport } from "@/api";

/** Leva presets e modelos de tarefa para outra máquina (JSON com referências por nome). */
export function ConfigBundlePanel() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const [report, setReport] = useState<ImportReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const download = async () => {
    setError(null);
    try {
      const bundle = await api.exportConfig();
      const url = URL.createObjectURL(new Blob([JSON.stringify(bundle, null, 2)], { type: "application/json" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = "agent-vision-config.json";
      link.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    }
  };

  const load = async (file: File) => {
    setBusy(true);
    setError(null);
    setReport(null);
    try {
      let bundle: unknown;
      try {
        bundle = JSON.parse(await file.text());
      } catch {
        throw new Error(t("bundle.notJson"));
      }
      setReport(await api.importConfig(bundle));
      void qc.invalidateQueries({ queryKey: ["presets"] });
      void qc.invalidateQueries({ queryKey: ["templates"] });
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-labelledby="bundle-title" className="border-line flex flex-col gap-2 border-t pt-4">
      <h3 id="bundle-title" className="text-sm font-medium">{t("bundle.title")}</h3>
      <p className="text-muted-fg text-sm">{t("bundle.description")}</p>
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => void download()}>
          <DownloadIcon aria-hidden /> {t("bundle.export")}
        </Button>
        <FileInput accept={[".json", "application/json"]} value={[]} onValueChange={(files) => files[0] && void load(files[0])}>
          <FileInputTrigger disabled={busy}>
            <UploadIcon aria-hidden /> {t("bundle.import")}
          </FileInputTrigger>
        </FileInput>
      </div>
      <div role="status" className="text-sm">
        {report && t("bundle.done", {
          presets: report.presets_created + report.presets_updated,
          templates: report.templates_created + report.templates_updated,
          projects: report.projects_updated ?? 0,
        })}
        {report && (report.label_rules_added !== undefined || report.favorites_added !== undefined) && (
          <> {t("bundle.doneExtras", { rules: report.label_rules_added ?? 0, favorites: report.favorites_added ?? 0 })}</>
        )}
      </div>
      {report && report.warnings.length > 0 && (
        <ul className="text-muted-fg list-disc ps-5 text-xs">
          {report.warnings.map((w) => <li key={w}>{w}</li>)}
        </ul>
      )}
      {error !== null && <p role="alert" className="text-failed text-sm">{error || t("bundle.error")}</p>}
    </section>
  );
}
