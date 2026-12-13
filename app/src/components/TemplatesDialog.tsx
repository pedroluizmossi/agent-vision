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
import { CopyIcon, PencilIcon, PlayIcon, Trash2Icon } from "lucide-react";
import type { Project, TaskTemplate, TemplateInput } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { runAction, useDialogAction } from "@/lib/actions";
import { templateVariables } from "@/lib/template-vars";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Textarea } from "@ui-sdk/react/textarea";
import {
  useDeleteTemplate,
  useDuplicateTemplate,
  useProjects,
  useRunTemplate,
  useSaveTemplate,
  useTemplates,
} from "@/lib/daemon";
import { AgentChip } from "./StatusBadge";
import { defineControl } from "@/lib/control-actions";

const cancelEditAction = defineControl("templatesDialog.cancelEdit", "templates.cancelEdit");
const startTemplateAction = defineControl("templatesDialog.run", "templates.run");
const editAction = defineControl("templatesDialog.edit", "templates.edit");
const duplicateAction = defineControl("templatesDialog.duplicate", "templates.duplicate");
const deleteAction = defineControl("templatesDialog.delete", "templates.delete");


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
      runAction("templates.variables", template);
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
  useDialogAction("templates.variables", (payload) => {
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
      <DialogContent className="modal-sm">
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

/** Edita o nome e as instruções de um modelo; o resto vem do Delegar ao salvar o modelo. */
function TemplateEditor({ template, onDone }: { template: TaskTemplate; onDone: () => void }) {
  const { t } = useTranslation();
  const save = useSaveTemplate();
  const [name, setName] = useState(template.name);
  const [prompt, setPrompt] = useState(template.prompt);
  const [error, setError] = useState<string | null>(null);
  const ready = name.trim() !== "" && prompt.trim() !== "" && !save.isPending;
  return (
    <form
      aria-label={t("templates.editing", { name: template.name })}
      className="flex min-w-0 flex-1 flex-col gap-3"
      onSubmit={async (e) => {
        e.preventDefault();
        if (!ready) return;
        const { id: _id, created_at: _created, updated_at: _updated, ...input } = template;
        try {
          const saved = await save.mutateAsync({ id: template.id, input: { ...(input satisfies TemplateInput), name, prompt } });
          toast.success(t("templates.saved", { name: saved.name }));
          onDone();
        } catch (err) {
          setError(err instanceof Error ? err.message : t("templates.saveError"));
        }
      }}
    >
      <Field>
        <FieldLabel>{t("templates.name")}</FieldLabel>
        <Input autoFocus value={name} onValueChange={setName} maxLength={60} required />
      </Field>
      <Field>
        <FieldLabel>{t("templates.prompt")}</FieldLabel>
        <Textarea rows={4} value={prompt} onValueChange={setPrompt} required />
      </Field>
      {error && <p role="alert" className="text-failed text-sm">{error}</p>}
      <div className="flex justify-end gap-2">
        <Button {...cancelEditAction.button(onDone)}>{t("templates.cancelEdit")}</Button>
        <Button type="submit" disabled={!ready} className="bg-primary text-primary-fg border-primary">
          {t("templates.saveChanges")}
        </Button>
      </div>
    </form>
  );
}

export function TemplatesDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  useDialogAction("tasks.templates", () => setOpen(true));
  const { data: templates = [] } = useTemplates();
  const { data: projects = [] } = useProjects();
  const [last] = usePersistentState<string | null>("av.lastProject", null);
  const remove = useDeleteTemplate();
  const duplicate = useDuplicateTemplate();
  const { launch, pending } = useLaunchTemplate();
  // Id do modelo aberto para edição (a cópia recém-criada abre assim).
  const [editing, setEditing] = useState<string | null>(null);
  const change = (next: boolean) => {
    if (!next) setEditing(null);
    setOpen(next);
  };

  return (
    <>
    <TemplateVarsDialog />
    <Dialog open={open} onOpenChange={change}>
      <DialogBackdrop />
      <DialogContent className="modal-md">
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
              if (editing === template.id) {
                return (
                  <li key={template.id} className="border-line flex rounded-lg border px-3 py-2">
                    <TemplateEditor template={template} onDone={() => setEditing(null)} />
                  </li>
                );
              }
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
                    {...startTemplateAction.button(async () => {
                      if (await launch(template)) setOpen(false);
                    }, { disabled: pending || !project })}
                  >
                    <PlayIcon aria-hidden />
                  </Button>
                  <Button
                    aria-label={t("templates.edit", { name: template.name })}
                    title={t("templates.edit", { name: template.name })}
                    {...editAction.button(() => setEditing(template.id))}
                  >
                    <PencilIcon aria-hidden />
                  </Button>
                  <Button
                    aria-label={t("templates.duplicate", { name: template.name })}
                    title={t("templates.duplicate", { name: template.name })}
                    {...duplicateAction.button(() =>
                      duplicate
                        .mutateAsync(template.id)
                        .then((copy) => {
                          setEditing(copy.id);
                          toast.success(t("templates.duplicated", { name: copy.name }));
                        })
                        .catch((e: Error) => toast.error(t("templates.duplicateError"), { description: e.message })), { disabled: duplicate.isPending })}
                  >
                    <CopyIcon aria-hidden />
                  </Button>
                  <Button
                    aria-label={t("templates.delete", { name: template.name })}
                    title={t("templates.delete", { name: template.name })}
                    className="text-failed"
                    {...deleteAction.button(() => remove.mutate(template.id), { confirm: t("templates.delete", { name: template.name }) })}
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
