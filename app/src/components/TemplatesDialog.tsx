import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { PlayIcon, Trash2Icon } from "lucide-react";
import type { Project, TaskTemplate } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { runCommand, useCommand } from "@/lib/commands";
import { templateVariables } from "@/lib/template-vars";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { useDeleteTemplate, useProjects, useRunTemplate, useTemplates } from "@/lib/daemon";
import { AgentChip } from "./StatusBadge";

/** Projeto em que o modelo roda: o dele, o último usado no Delegar ou o primeiro. */
export function templateProject(template: TaskTemplate, projects: Project[], last: string | null): Project | null {
  return (
    projects.find((p) => p.id === template.project_id) ??
    projects.find((p) => p.id === last) ??
    projects[0] ??
    null
  );
}

/** Roda um modelo e abre a tarefa criada. */
export function useLaunchTemplate() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const run = useRunTemplate();
  const { data: projects = [] } = useProjects();
  const [last] = usePersistentState<string | null>("av.lastProject", null);
  const launch = async (template: TaskTemplate, vars?: Record<string, string>) => {
    // Com variáveis e sem valores, quem pede os valores é o diálogo de variáveis.
    if (!vars && templateVariables(template.prompt).length > 0) {
      runCommand("template-vars", template);
      return false;
    }
    const project = templateProject(template, projects, last);
    try {
      const task = await run.mutateAsync({ id: template.id, projectId: project?.id ?? null, vars });
      toast.success(t("templates.started", { name: template.name }), { description: project?.name });
      void navigate({ to: "/tasks/$taskId", params: { taskId: task.id } });
      return true;
    } catch (e) {
      toast.error(t("templates.runError", { name: template.name }), { description: e instanceof Error ? e.message : undefined });
      return false;
    }
  };
  return { launch, pending: run.isPending };
}

/** Pede os valores das variáveis `{{nome}}` de um modelo e o roda. */
function TemplateVarsDialog() {
  const { t } = useTranslation();
  const [template, setTemplate] = useState<TaskTemplate | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const { launch, pending } = useLaunchTemplate();
  useCommand("template-vars", (payload) => {
    const next = payload as TaskTemplate;
    setValues({});
    // Depois que outro diálogo (a paleta) fechar.
    setTimeout(() => setTemplate(next), 0);
  });
  const names = template ? templateVariables(template.prompt) : [];
  const ready = names.every((n) => values[n]?.trim());
  return (
    <Dialog open={template != null} onOpenChange={(open) => !open && setTemplate(null)}>
      <DialogBackdrop />
      <DialogContent className="flex w-[min(30rem,calc(100vw-2rem))] flex-col gap-4">
        <form className="flex flex-col gap-4" onSubmit={async (e) => {
          e.preventDefault();
          if (template && ready && (await launch(template, values))) setTemplate(null);
        }}>
          <div className="space-y-1">
            <DialogTitle className="text-lg font-semibold">{t("templates.varsTitle", { name: template?.name ?? "" })}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("templates.varsDescription")}</DialogDescription>
          </div>
          {names.map((name, i) => (
            <Field key={name}>
              <FieldLabel>{name}</FieldLabel>
              <Input autoFocus={i === 0} value={values[name] ?? ""} onChange={(e) => {
                const value = e.currentTarget.value;
                setValues((v) => ({ ...v, [name]: value }));
              }} />
            </Field>
          ))}
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" disabled={!ready || pending} className="bg-primary text-primary-fg border-primary">
              <PlayIcon aria-hidden /> {t("templates.varsRun")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function TemplatesDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  useCommand("templates", () => setOpen(true));
  const { data: templates = [] } = useTemplates();
  const { data: projects = [] } = useProjects();
  const [last] = usePersistentState<string | null>("av.lastProject", null);
  const remove = useDeleteTemplate();
  const { launch, pending } = useLaunchTemplate();

  return (
    <>
    <TemplateVarsDialog />
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogBackdrop />
      <DialogContent className="flex max-h-[calc(100dvh-2rem)] w-[min(40rem,calc(100vw-2rem))] flex-col gap-4">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("templates.title")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("templates.description")}</DialogDescription>
        </div>
        {templates.length === 0 ? (
          <p className="text-muted-fg text-sm">{t("templates.empty")}</p>
        ) : (
          <ul aria-label={t("templates.title")} className="flex min-h-0 flex-col gap-2 overflow-y-auto">
            {templates.map((template) => {
              const project = templateProject(template, projects, last);
              return (
                <li key={template.id} className="border-line flex items-start gap-3 rounded-lg border px-3 py-2">
                  <div className="min-w-0 flex-1 space-y-1">
                    <p className="flex flex-wrap items-center gap-2 text-sm font-medium">
                      {template.name}
                      <AgentChip agent={template.agent} />
                    </p>
                    <p className="text-muted-fg line-clamp-2 text-xs">{template.prompt}</p>
                    <p className="text-muted-fg text-xs">
                      {template.project_id && project?.id === template.project_id
                        ? t("templates.project", { name: project.name })
                        : t("templates.anyProject", { name: project?.name ?? "—" })}
                    </p>
                  </div>
                  <Button
                    aria-label={t("templates.run", { name: template.name })}
                    title={t("templates.run", { name: template.name })}
                    disabled={pending || !project}
                    onClick={async () => {
                      if (await launch(template)) setOpen(false);
                    }}
                  >
                    <PlayIcon aria-hidden />
                  </Button>
                  <Button
                    aria-label={t("templates.delete", { name: template.name })}
                    title={t("templates.delete", { name: template.name })}
                    data-agent-confirm={t("templates.delete", { name: template.name })}
                    className="text-failed"
                    onClick={() => remove.mutate(template.id)}
                  >
                    <Trash2Icon aria-hidden />
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
        <div className="flex justify-end">
          <DialogClose>{t("shortcuts.close")}</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
    </>
  );
}
