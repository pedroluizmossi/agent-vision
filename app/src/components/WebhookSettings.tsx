import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { CheckIcon, SendIcon } from "lucide-react";
import { api, type WebhookSettings as Settings } from "@/api";
import { useProjects } from "@/lib/daemon";
import { PanelBlock } from "@/components/settings/PanelBlock";

const EVENTS = ["completed", "failed", "cancelled", "review"] as const;

/** Webhook de fim de tarefa: fica no daemon e vale mesmo com o app fechado. */
export function WebhookSettings() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const saved = useQuery({ queryKey: ["webhook"], queryFn: api.webhook });
  const [draft, setDraft] = useState<Settings | null>(null);
  // As etiquetas como foram digitadas: refazer o texto a partir da lista comeria a vírgula e o espaço.
  const [labels, setLabels] = useState<string | null>(null);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const projects = useProjects().data ?? [];
  useEffect(() => {
    if (saved.data && draft === null) setDraft(saved.data);
  }, [saved.data, draft]);

  if (saved.isError) return <p role="alert" className="text-failed text-sm">{t("webhook.loadError")}</p>;
  if (!draft) return null;
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) => {
    setDraft({ ...draft, [key]: value });
    setStatus(null);
  };
  const dirty = JSON.stringify(draft) !== JSON.stringify(saved.data);
  const run = async (action: "save" | "test") => {
    setBusy(true);
    setStatus(null);
    try {
      if (action === "save") {
        const next = await api.saveWebhook(draft);
        qc.setQueryData(["webhook"], next);
        setDraft(next);
        setLabels(null);
        setStatus({ kind: "ok", text: t("webhook.saved") });
      } else {
        await api.testWebhook(draft);
        setStatus({ kind: "ok", text: t("webhook.testOk") });
      }
    } catch (e) {
      setStatus({ kind: "error", text: e instanceof Error ? e.message : t("webhook.error") });
    } finally {
      setBusy(false);
    }
  };

  return (
    <PanelBlock id="webhook-title" title={t("webhook.title")} description={t("webhook.description")}>
      <Check label={t("webhook.enabled")} checked={draft.enabled} onChange={(v) => set("enabled", v)} />
      <Field>
        <FieldLabel>{t("webhook.url")}</FieldLabel>
        <Input type="url" value={draft.url} placeholder="https://ntfy.sh/my-topic"
          onChange={(e) => set("url", e.currentTarget.value)} />
        <FieldDescription>{t("webhook.urlHint")}</FieldDescription>
      </Field>
      <Field>
        <FieldLabel>{t("webhook.format")}</FieldLabel>
        <SegmentedControl value={draft.format} onValueChange={(v) => (v === "json" || v === "text") && set("format", v)}>
          <SegmentedControlIndicator />
          <SegmentedControlItem value="json">{t("webhook.format.json")}</SegmentedControlItem>
          <SegmentedControlItem value="text">{t("webhook.format.text")}</SegmentedControlItem>
        </SegmentedControl>
      </Field>
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm">{t("webhook.events")}</legend>
        {EVENTS.map((event) => (
          <Check key={event} label={t(`webhook.event.${event}`)} checked={draft[event]} onChange={(v) => set(event, v)} />
        ))}
        <Check label={t("webhook.subtasks")} checked={draft.subtasks} onChange={(v) => set("subtasks", v)} />
      </fieldset>
      {projects.length > 0 && (
        <fieldset className="flex flex-col gap-2">
          <legend className="mb-1 text-sm">{t("webhook.projects")}</legend>
          {projects.map((project) => {
            const selected = draft.projects ?? [];
            return (
              <Check
                key={project.id}
                label={project.name}
                checked={selected.includes(project.path)}
                onChange={(v) => set("projects", v ? [...selected, project.path] : selected.filter((p) => p !== project.path))}
              />
            );
          })}
          <p className="text-muted-fg text-xs">{t("webhook.projectsHint")}</p>
        </fieldset>
      )}
      <Field>
        <FieldLabel>{t("webhook.labels")}</FieldLabel>
        <Input value={labels ?? (draft.labels ?? []).join(", ")} placeholder={t("webhook.labelsPlaceholder")}
          onChange={(e) => {
            const text = e.currentTarget.value;
            setLabels(text);
            set("labels", text.split(",").map((l) => l.trim()).filter(Boolean));
          }} />
        <FieldDescription>{t("webhook.labelsHint")}</FieldDescription>
      </Field>
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={() => void run("test")} disabled={busy || !draft.url.trim()}>
          <SendIcon aria-hidden /> {t("webhook.test")}
        </Button>
        <Button onClick={() => void run("save")} disabled={busy || !dirty} className="bg-primary text-primary-fg border-primary">
          {t("webhook.save")}
        </Button>
        {status && (
          <p role={status.kind === "error" ? "alert" : "status"} className={status.kind === "error" ? "text-failed text-sm" : "text-muted-fg text-sm"}>
            {status.text}
          </p>
        )}
      </div>
    </PanelBlock>
  );
}

function Check({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label data-slot="label" className="flex items-center gap-2 text-sm">
      <Checkbox checked={checked} onCheckedChange={(v) => onChange(v === true)}>
        <CheckboxIndicator>
          <CheckIcon aria-hidden="true" />
        </CheckboxIndicator>
      </Checkbox>
      {label}
    </label>
  );
}
