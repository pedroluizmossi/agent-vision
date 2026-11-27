import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon, GitForkIcon } from "lucide-react";
import { AGENT_LABEL, type AgentKind, type CodeIndexDependent } from "@/api";
import { dependentPrompt } from "@/lib/code-index";
import { useAgents, useProjects, useSubmitTask } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";

/**
 * Uma tarefa por projeto local que usa este repo, para atualizar o que vem dele. Cada uma roda numa
 * worktree própria (quando a pasta é git), e o prompt de cada projeto lista só as libs dele.
 */
export function DelegateDependentsDialog({ source, dependents }: { source: string; dependents: CodeIndexDependent[] }) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const projects = useProjects().data ?? [];
  const agents = (useAgents().data ?? []).filter((a) => a.available);
  const submit = useSubmitTask();
  const local = dependents.filter((d) => d.project_id && projects.some((p) => p.id === d.project_id));
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [agent, setAgent] = useState<AgentKind>(settings.agent);
  const [isolated, setIsolated] = useState(true);
  const [extra, setExtra] = useState("");
  const [busy, setBusy] = useState(false);
  if (local.length === 0) return null;
  const agentOk = agents.some((a) => a.kind === agent);

  const send = async () => {
    setBusy(true);
    let created = 0;
    const failed: string[] = [];
    for (const d of local.filter((d) => selected.has(d.name))) {
      const project = projects.find((p) => p.id === d.project_id);
      if (!project) continue;
      const prompt = dependentPrompt(source, d.libs, {
        intro: (repo) => t("codeIndex.dependentsIntro", { repo }),
        instructions: t("codeIndex.dependentsInstructions"),
      });
      try {
        await submit.mutateAsync({
          agent, cwd: project.path, autonomy: "edit", isolated,
          prompt: extra.trim() ? `${prompt}\n${extra.trim()}\n` : prompt,
        });
        created += 1;
      } catch (e) {
        failed.push(`${project.name}: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    setBusy(false);
    if (created > 0) toast.success(t("codeIndex.dependentsCreated", { count: created }));
    if (failed.length > 0) toast.error(t("codeIndex.dependentsFailed"), { description: failed.join("\n") });
    if (failed.length === 0) setOpen(false);
  };

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setSelected(new Set(local.filter((d) => d.libs.some((l) => l.behind)).map((d) => d.name)));
        setExtra("");
        if (!agents.some((a) => a.kind === agent) && agents[0]) setAgent(agents[0].kind);
      }
      setOpen(next);
    }}>
      <DialogTrigger className="mt-1 h-7 gap-1 self-start px-2 text-xs">
        <GitForkIcon aria-hidden className="size-3.5" /> <span>{t("codeIndex.delegateDependents", { count: local.length })}</span>
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="w-[min(36rem,calc(100vw-2rem))]">
        <form className="flex flex-col gap-5" onSubmit={(e) => {
          e.preventDefault();
          void send();
        }}>
          <div className="flex flex-col gap-1">
            <DialogTitle className="text-lg font-semibold">{t("codeIndex.dependentsTitle")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("codeIndex.dependentsDescription", { repo: source })}</DialogDescription>
          </div>
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm">{t("codeIndex.dependentsProjects")}</legend>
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
                        : t("codeIndex.dependentsUpToDate")}
                    </span>
                  </span>
                </label>
              );
            })}
          </fieldset>
          <div className="flex flex-wrap items-end gap-3">
            <Field className="min-w-40">
              <FieldLabel>{t("delegate.agent")}</FieldLabel>
              <Select
                value={agentOk ? agent : null}
                onValueChange={(value) => typeof value === "string" && setAgent(value as AgentKind)}
                items={agents.map((a) => ({ value: a.kind, label: AGENT_LABEL[a.kind] }))}
              >
                <SelectTrigger aria-label={t("delegate.agent")} className="min-w-0 justify-between"><SelectValue /></SelectTrigger>
                <SelectContent>
                  {agents.map((a) => <SelectItem key={a.kind} value={a.kind}>{AGENT_LABEL[a.kind]}</SelectItem>)}
                </SelectContent>
              </Select>
            </Field>
            <label data-slot="label" className="flex items-center gap-2 pb-2 text-sm">
              <Checkbox checked={isolated} onCheckedChange={(v) => setIsolated(v === true)}>
                <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
              </Checkbox>
              {t("codeIndex.dependentsIsolated")}
            </label>
          </div>
          <Field>
            <FieldLabel>{t("codeIndex.dependentsExtra")}</FieldLabel>
            <Textarea autoResize value={extra} onValueChange={setExtra} className="max-h-40 min-h-12" />
            <FieldDescription>{t("codeIndex.dependentsExtraHint")}</FieldDescription>
          </Field>
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" disabled={busy || selected.size === 0 || !agentOk} className="bg-primary text-primary-fg border-primary">
              {t("codeIndex.dependentsSend", { count: selected.size })}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
