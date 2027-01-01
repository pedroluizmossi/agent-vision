import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { FileInput, FileInputTrigger } from "@ui-sdk/react/file-input";
import { DownloadIcon, UploadIcon } from "lucide-react";
import { api, type ImportReport } from "@/api";
import { saveBlob } from "@/lib/image-actions";
import { keys } from "@/lib/daemon";

/** Leva presets, conexões, skills, bots, vínculos e agendamentos para outra máquina (JSON com referências por
 * nome e pela pasta). Agendamentos e gatilhos de PR importados chegam desligados (o daemon avisa em `warnings`). */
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
      saveBlob(new Blob([JSON.stringify(bundle, null, 2)], { type: "application/json" }), "agent-vision-config.json");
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
      void qc.invalidateQueries({ queryKey: ["connections"] });
      void qc.invalidateQueries({ queryKey: ["skills"] });
      void qc.invalidateQueries({ queryKey: keys.bots });
      void qc.invalidateQueries({ queryKey: keys.links });
      void qc.invalidateQueries({ queryKey: keys.schedules });
      // Gravadas sempre como lista inteira: com o cache velho, o próximo salvar apagaria o que veio no arquivo.
      void qc.invalidateQueries({ queryKey: ["label-rules"], refetchType: "all" });
      void qc.invalidateQueries({ queryKey: keys.favorites, refetchType: "all" });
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
          projects: report.projects_updated ?? 0,
        })}
        {report && (report.label_rules_added !== undefined || report.favorites_added !== undefined) && (
          <> {t("bundle.doneExtras", { rules: report.label_rules_added ?? 0, favorites: report.favorites_added ?? 0 })}</>
        )}
        {!!report?.preferences_added && <> {t("bundle.donePreferences", { count: report.preferences_added })}</>}
        {report && report.connections_created + report.skills_created > 0 && (
          <> {t("bundle.doneTools", { connections: report.connections_created, skills: report.skills_created })}</>
        )}
        {report && hasBots(report) && (
          <> {t("bundle.doneBots", {
            bots: (report.bots_created ?? 0) + (report.bots_updated ?? 0),
            links: (report.links_created ?? 0) + (report.links_updated ?? 0),
            schedules: (report.schedules_created ?? 0) + (report.schedules_updated ?? 0),
          })}</>
        )}
        {report && (report.schedules_created ?? 0) > 0 && <> {t("bundle.schedulesOff", { count: report.schedules_created })}</>}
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

function hasBots(report: ImportReport): boolean {
  return [report.bots_created, report.bots_updated, report.links_created, report.links_updated, report.schedules_created, report.schedules_updated]
    .some((n) => n > 0);
}
