import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { CheckIcon, PlugZapIcon } from "lucide-react";
import { api, type CodeIndexConnection, type CodeIndexSettings as Settings } from "@/api";
import { keys } from "@/lib/daemon";

/**
 * code-index na visão do projeto. A configuração fica no daemon; o login é o do `code-index login`
 * (ou `CODE_INDEX_URL`/`CODE_INDEX_TOKEN`), e o token nunca passa pelo app.
 */
export function CodeIndexSettings() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const saved = useQuery({ queryKey: keys.codeIndexSettings, queryFn: api.codeIndex });
  const [draft, setDraft] = useState<Settings | null>(null);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (saved.data && draft === null) setDraft(saved.data.settings);
  }, [saved.data, draft]);

  if (saved.isError) return <p role="alert" className="text-failed text-sm">{t("codeIndexSettings.loadError")}</p>;
  if (!draft || !saved.data) return null;
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) => {
    setDraft({ ...draft, [key]: value });
    setStatus(null);
  };
  const dirty = JSON.stringify(draft) !== JSON.stringify(saved.data.settings);
  const run = async (action: "save" | "test") => {
    setBusy(true);
    setStatus(null);
    try {
      if (action === "save") {
        const next = await api.saveCodeIndex(draft);
        qc.setQueryData(keys.codeIndexSettings, next);
        // A visão de cada projeto muda com o servidor ou com o liga/desliga.
        void qc.invalidateQueries({ queryKey: ["code-index", "project"] });
        setDraft(next.settings);
        setStatus({ kind: "ok", text: t("codeIndexSettings.saved") });
      } else {
        const result = await api.testCodeIndex(draft);
        const subject = result.subject ?? "?";
        setStatus(result.can_read
          ? { kind: "ok", text: t("codeIndexSettings.testOk", { subject, url: result.url }) }
          : { kind: "error", text: t("codeIndexSettings.testNoRead", { subject }) });
      }
    } catch (e) {
      setStatus({ kind: "error", text: e instanceof Error ? e.message : t("codeIndexSettings.error") });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-labelledby="code-index-title" className="border-line flex flex-col gap-3 border-t pt-4">
      <div>
        <h3 id="code-index-title" className="text-sm font-medium">{t("codeIndexSettings.title")}</h3>
        <p className="text-muted-fg text-sm">{t("codeIndexSettings.description")}</p>
      </div>
      <label data-slot="label" className="flex items-center gap-2 text-sm">
        <Checkbox checked={draft.enabled} onCheckedChange={(v) => set("enabled", v === true)}>
          <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
        </Checkbox>
        {t("codeIndexSettings.enabled")}
      </label>
      <Field>
        <FieldLabel>{t("codeIndexSettings.url")}</FieldLabel>
        <Input type="url" value={draft.url} placeholder={saved.data.connection.url ?? "https://code-index.exemplo.com"}
          onChange={(e) => set("url", e.currentTarget.value)} />
        <FieldDescription>{t("codeIndexSettings.urlHint")}</FieldDescription>
      </Field>
      <ConnectionLine connection={saved.data.connection} />
      <div className="flex flex-wrap items-center gap-2">
        <Button disabled={busy || !draft.enabled} onClick={() => void run("test")}>
          <PlugZapIcon aria-hidden /> {t("codeIndexSettings.test")}
        </Button>
        <Button disabled={busy || !dirty} onClick={() => void run("save")} className="bg-primary text-primary-fg border-primary">
          {t("codeIndexSettings.save")}
        </Button>
        {status && (
          <p role={status.kind === "error" ? "alert" : "status"} className={status.kind === "error" ? "text-failed text-sm" : "text-muted-fg text-sm"}>
            {status.text}
          </p>
        )}
      </div>
    </section>
  );
}

/** De onde vêm o servidor e o token salvos (sem mostrar o token). */
function ConnectionLine({ connection }: { connection: CodeIndexConnection }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-1 text-xs">
      {connection.problem ? (
        <p className="text-muted-fg">{connection.problem}</p>
      ) : (
        <p className="text-muted-fg">
          {t("codeIndexSettings.connection", {
            url: connection.url,
            origin: t(`codeIndexSettings.origin.${connection.token_origin ?? "file"}`),
          })}
        </p>
      )}
      {connection.insecure && <p className="text-queued">{t("codeIndexSettings.insecure")}</p>}
    </div>
  );
}
