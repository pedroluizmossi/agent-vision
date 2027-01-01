import { useDeferredValue, useId, useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ClipboardCopyIcon, FolderOpenIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import { api, type LogEntry, type LogLevel, type LogName, type SystemInfo } from "@/api";
import { FilterSelect } from "@/components/board/executions/FilterSelect";
import { SystemRow, SystemRows } from "@/components/settings/system/SystemRow";
import { cx } from "@/lib/cx";
import { bytes, count, dateTime } from "@/lib/format";
import { formatLogEntry } from "@/lib/system-diagnostics";
import { openLogs, tauri } from "@/lib/tauri";

const LEVELS = ["error", "warn", "info", "debug"] as const satisfies readonly LogLevel[];
const REFRESH_MS = 5_000;

const TONE: Record<LogLevel, string> = {
  error: "text-failed", warn: "text-queued", info: "text-muted-fg", debug: "text-muted-fg", trace: "text-muted-fg",
};

/** Abre a pasta dos logs no gerenciador de arquivos. Só no app desktop, e funciona com o daemon parado. */
export function OpenLogsButton({ className }: { className?: string }) {
  const { t } = useTranslation();
  if (!tauri()) return null;
  return (
    <Button onClick={() => void openLogs().catch((e: unknown) => toast.error(t("settings.system.logs.openError"), { description: String(e) }))}
      className={cx("h-auto gap-1.5 px-2 py-1 text-xs", className)}>
      <FolderOpenIcon aria-hidden className="size-3.5" />
      {t("settings.system.logs.open")}
    </Button>
  );
}

/** Logs do agent-vision: os últimos registros dos arquivos do app, do daemon e do Chromium, relidos enquanto a seção está aberta. */
export function LogsSection({ info, active }: { info: SystemInfo; active: boolean }) {
  const { t } = useTranslation();
  const id = useId();
  // Com o daemon separado, cada um escreve no próprio arquivo: juntos, ninguém precisa saber em qual está a falha.
  const [file, setFile] = useState<LogName | "both">("both");
  // O consumo, uma linha por minuto, esconderia o que deu errado.
  const [level, setLevel] = useState<LogLevel>("warn");
  const [query, setQuery] = useState("");
  const q = useDeferredValue(query);
  const logs = useQuery({
    queryKey: ["logs", file, level, q],
    queryFn: () => api.logs({ file: file === "both" ? undefined : file, level, q }),
    enabled: active,
    refetchInterval: REFRESH_MS,
    placeholderData: keepPreviousData,
    retry: false,
  });
  const page = logs.data;
  const entries = page?.entries ?? [];
  const copy = () => navigator.clipboard.writeText(entries.map(formatLogEntry).join("\n")).then(
    () => toast.success(t("task.copied")),
    (e: unknown) => toast.error(t("task.copyError"), { description: e instanceof Error ? e.message : undefined }),
  );
  return (
    <div data-system-field="logs" className="flex flex-col gap-3 rounded-lg data-highlight:bg-primary/10">
      <p id={id} className="text-muted-fg text-xs">{t("settings.system.logs.hint")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <FilterSelect label={t("settings.system.logs.file")} value={file} onChange={setFile}
          options={[
            { value: "both" as const, label: t("settings.system.logs.file.both") },
            ...(page?.files ?? []).map((f) => ({ value: f.name, label: `${t(`settings.system.logs.file.${f.name}`)} · ${bytes(f.bytes)}` })),
          ]} />
        <FilterSelect label={t("settings.system.logs.level")} value={level} onChange={setLevel}
          options={LEVELS.map((value) => ({ value, label: t(`settings.system.logs.level.${value}`) }))} />
        <Input type="search" aria-label={t("settings.system.logs.search")} placeholder={t("settings.system.logs.search")}
          value={query} onChange={(e) => setQuery(e.currentTarget.value)} className="min-w-40 flex-1" />
        <Button onClick={() => void copy()} disabled={entries.length === 0} className="h-auto gap-1.5 px-2 py-1 text-xs">
          <ClipboardCopyIcon aria-hidden className="size-3.5" />
          {t("settings.system.logs.copy")}
        </Button>
        <OpenLogsButton />
      </div>
      {/* O que já foi lido fica: o daemon que caiu é justamente o que se quer entender. */}
      {logs.error && <p role="alert" className="text-failed text-sm">{logs.error.message}</p>}
      {!page ? !logs.error && (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("settings.system.logs.loading")}</p>
      ) : entries.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("settings.system.logs.empty")}</p>
      ) : (
        <ol tabIndex={0} aria-label={t("settings.system.group.logs")} aria-describedby={id}
          className="bg-muted flex max-h-96 flex-col gap-1 overflow-auto rounded-sm p-2 font-mono text-xs">
          {/* O mais novo em cima: é o que se procura, e a lista não pula ao reler. */}
          {withKeys(entries).toReversed().map(({ key, entry }) => <LogLine key={key} entry={entry} />)}
        </ol>
      )}
      <SystemRows>
        {page && <SystemRow id="logDir" mono copy={page.dir}>{page.dir}</SystemRow>}
        {info.log_filter != null && <SystemRow id="logFilter" mono>{info.log_filter}</SystemRow>}
        {info.log_max_mb != null && <SystemRow id="logMax">{t("settings.system.logs.maxValue", { value: count(info.log_max_mb) })}</SystemRow>}
      </SystemRows>
    </div>
  );
}

/** Uma chave que não muda quando chegam registros: a seleção de texto sobrevive à releitura. Os iguais se separam pela ordem. */
function withKeys(entries: readonly LogEntry[]) {
  const seen = new Map<string, number>();
  return entries.map((entry) => {
    const text = `${entry.at}|${entry.target}|${entry.text}`;
    const nth = seen.get(text) ?? 0;
    seen.set(text, nth + 1);
    return { key: `${text}|${nth}`, entry };
  });
}

function LogLine({ entry }: { entry: LogEntry }) {
  const { t } = useTranslation();
  return (
    <li className="break-words whitespace-pre-wrap">
      {entry.at && <time dateTime={entry.at} className="text-muted-fg">{dateTime(entry.at)} </time>}
      <span className={cx("font-medium", TONE[entry.level])}>{t(`settings.system.logs.tag.${entry.level}`)}</span>
      {entry.count > 1 && <span className="text-muted-fg"> {t("settings.system.logs.repeated", { count: entry.count, value: count(entry.count) })}</span>}
      {" "}{entry.text} <span className="text-muted-fg">{entry.target}</span>
    </li>
  );
}
