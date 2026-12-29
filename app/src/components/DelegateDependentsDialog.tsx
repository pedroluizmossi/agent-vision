import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon, GitForkIcon } from "lucide-react";
import { type CodeDependent } from "@/api";
import { dependentPrompt } from "@/lib/project-code";
import { useProjects, useSubmitTask } from "@/lib/daemon";
import { RunFields, useRunFields } from "./RunFields";

/**
 * Uma tarefa por projeto local que usa este repo, para atualizar o que vem dele. Cada uma roda numa
 * worktree própria (quando a pasta é git), e o prompt de cada projeto lista só as libs dele.
 */
export function DelegateDependentsDialog({ source, dependents }: { source: string; dependents: CodeDependent[] }) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const submit = useSubmitTask();
  const local = dependents.filter((d) => d.project_id && projects.some((p) => p.id === d.project_id));
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  // Aqui só se escolhe a CLI: a conta e o modelo saem dos padrões de cada projeto, no daemon.
  const fields = useRunFields(undefined, open);
  const [isolated, setIsolated] = useState(true);
  const [extra, setExtra] = useState("");
  const [busy, setBusy] = useState(false);
  if (local.length === 0) return null;
  const { agent } = fields;

  const send = async () => {
    if (!agent) return;
    setBusy(true);
    let created = 0;
    const failed: string[] = [];
    const left = new Set<string>();
    for (const d of local.filter((d) => selected.has(d.name))) {
      const project = projects.find((p) => p.id === d.project_id);
      if (!project) continue;
      const prompt = dependentPrompt(source, d.libs, {
        intro: (repo) => t("projectCode.dependentsIntro", { repo }),
        instructions: t("projectCode.dependentsInstructions"),
      });
      try {
        await submit.mutateAsync({
          agent, cwd: project.path, autonomy: "full", isolated,
          prompt: extra.trim() ? `${prompt}\n${extra.trim()}\n` : prompt,
        });
        created += 1;
      } catch (e) {
        left.add(d.name);
        failed.push(`${project.name}: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    setBusy(false);
    if (created > 0) toast.success(t("projectCode.dependentsCreated", { count: created }));
    if (failed.length > 0) toast.error(t("projectCode.dependentsFailed"), { description: failed.join("\n") });
    // Só o que falhou segue marcado: enviar de novo não repete as tarefas já criadas.
    setSelected(left);
    if (failed.length === 0) setOpen(false);
  };

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setSelected(new Set(local.filter((d) => d.libs.some((l) => l.behind)).map((d) => d.name)));
        setExtra("");
      }
      setOpen(next);
    }}>
      <DialogTrigger className="mt-1 h-7 gap-1 self-start px-2 text-xs">
        <GitForkIcon aria-hidden className="size-3.5" /> <span>{t("projectCode.delegateDependents", { count: local.length })}</span>
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <form className="flex flex-col gap-5" onSubmit={(e) => {
          e.preventDefault();
          void send();
        }}>
          <div className="flex flex-col gap-1">
            <DialogTitle className="text-lg font-semibold">{t("projectCode.dependentsTitle")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("projectCode.dependentsDescription", { repo: source })}</DialogDescription>
          </div>
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm">{t("projectCode.dependentsProjects")}</legend>
            {local.map((d) => {
              const behind = d.libs.filter((l) => l.behind);
              return (
                <label key={d.name} data-slot="label" className="flex items-start gap-2 text-sm">
                  <Checkbox className="mt-0.5" checked={selected.has(d.name)} onCheckedChange={(v) => {
                    const next = new Set(selected);
                    if (v === true) next.add(d.name);
                    else next.delete(d.name);
                    setSelected(next);
                  }}>
                    <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
                  </Checkbox>
                  <span className="flex min-w-0 flex-col">
                    <span>{d.project_name}</span>
                    <span className="text-muted-fg truncate text-xs">
                      {behind.length > 0
                        ? behind.map((l) => `${l.lib} ${l.version ?? "?"} → ${l.latest ?? "?"}`).join(" · ")
                        : t("projectCode.dependentsUpToDate")}
                    </span>
                  </span>
                </label>
              );
            })}
          </fieldset>
          <div className="flex flex-wrap items-end gap-3">
            <RunFields fields={fields} label={t("delegate.agent")} agentOnly />
            <label data-slot="label" className="flex items-center gap-2 pb-2 text-sm">
              <Checkbox checked={isolated} onCheckedChange={(v) => setIsolated(v === true)}>
                <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
              </Checkbox>
              {t("projectCode.dependentsIsolated")}
            </label>
          </div>
          <Field>
            <FieldLabel>{t("projectCode.dependentsExtra")}</FieldLabel>
            <Textarea autoResize value={extra} onValueChange={setExtra} className="max-h-40 min-h-12" />
            <FieldDescription>{t("projectCode.dependentsExtraHint")}</FieldDescription>
          </Field>
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" disabled={busy || selected.size === 0 || !agent} className="bg-primary text-primary-fg border-primary">
              {t("projectCode.dependentsSend", { count: selected.size })}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
