import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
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
import { ActionButton } from "./ActionButton";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { templateOf } from "@/lib/actions/presets";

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
function TemplateVarsDialog({ onRan }: { onRan: () => void }) {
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
          if (!template || !ready || !(await launch(template, values))) return;
          setTemplate(null);
          onRan();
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
        <Button onClick={onDone}>{t("templates.cancelEdit")}</Button>
        <Button type="submit" disabled={!ready} className="bg-primary text-primary-fg border-primary">
          {t("templates.saveChanges")}
        </Button>
      </div>
    </form>
  );
}

/**
 * Rodar e duplicar um modelo (`lib/actions/presets.ts`). O `PresetActionHost` registra sem nada depois;
 * o diálogo, enquanto aberto (`active`), registra de novo para fechar ao rodar e abrir a cópia no editor.
 * Excluir pede confirmação e fica só no `TemplatesDialog`, sempre montado, que tem onde mostrar a pergunta.
 */
export function useTemplateHandlers(after: { ran?: () => void; duplicated?: (copy: TaskTemplate) => void } = {}, active = true) {
  const on = (id: string) => (active ? id : null);
  const { t } = useTranslation();
  const { data: projects = [] } = useProjects();
  const [last] = usePersistentState<string | null>("av.lastProject", null);
  const duplicate = useDuplicateTemplate();
  const { launch, pending } = useLaunchTemplate();
  const { busy, track } = useBusyKeys();
  // Sem projeto para rodar (nenhum cadastrado), não roda; um pedido de cada vez.
  useTargetHandler(on("template.run"), templateOf, async ({ template }) => {
    if (await launch(template)) after.ran?.();
  }, ({ template }) => !pending && !!templateProject(template, projects, last));
  useTargetHandler(on("template.duplicate"), templateOf, ({ template }) => track("duplicate", () => duplicate.mutateAsync(template.id)).then(
    (copy) => {
      after.duplicated?.(copy);
      toast.success(t("templates.duplicated", { name: copy.name }));
    },
    (e: Error) => void toast.error(t("templates.duplicateError"), { description: e.message }),
  ), () => !busy.has("duplicate"));
}

export function TemplatesDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  useDialogAction("tasks.templates", () => setOpen(true));
  const { data: templates = [] } = useTemplates();
  const { data: projects = [] } = useProjects();
  const [last] = usePersistentState<string | null>("av.lastProject", null);
  // Id do modelo aberto para edição (a cópia recém-criada abre assim).
  const [editing, setEditing] = useState<string | null>(null);
  useTemplateHandlers({ ran: () => setOpen(false), duplicated: (copy) => setEditing(copy.id) }, open);
  const remove = useDeleteTemplate();
  const [deleting, setDeleting] = useState<TaskTemplate | null>(null);
  useTargetHandler("template.delete", templateOf, ({ template }) => setDeleting(template), () => !remove.isPending);
  const change = (next: boolean) => {
    if (!next) setEditing(null);
    setOpen(next);
  };

  return (
    <>
    <TemplateVarsDialog onRan={() => change(false)} />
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
              const target = { kind: "template" as const, template };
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
                  <ActionButton id="template.run" target={target} aria-label={t("templates.run", { name: template.name })}
                    hint={t("templates.run", { name: template.name })}>
                    <PlayIcon aria-hidden />
                  </ActionButton>
                  <Button
                    aria-label={t("templates.edit", { name: template.name })}
                    title={t("templates.edit", { name: template.name })}
                    onClick={() => setEditing(template.id)}
                  >
                    <PencilIcon aria-hidden />
                  </Button>
                  <ActionButton id="template.duplicate" target={target} aria-label={t("templates.duplicate", { name: template.name })}
                    hint={t("templates.duplicate", { name: template.name })}>
                    <CopyIcon aria-hidden />
                  </ActionButton>
                  <ActionButton id="template.delete" target={target} className="text-failed"
                    aria-label={t("templates.delete", { name: template.name })} hint={t("templates.delete", { name: template.name })}>
                    <Trash2Icon aria-hidden />
                  </ActionButton>
                </li>
              );
            })}
          </ul>
        )}
        <div className="flex justify-end">
          <DialogClose>{t("shortcuts.close")}</DialogClose>
        </div>
      </DialogContent>
      <AlertDialog open={deleting !== null} onOpenChange={(next, details) => {
        if (next) return;
        setDeleting(null);
        if (!deleting || details.returnValue !== "confirm") return;
        remove.mutateAsync(deleting.id).catch((e: Error) => toast.error(t("templates.deleteError"), { description: e.message }));
      }}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">{t("templates.deleteTitle", { name: deleting?.name ?? "" })}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t("templates.deleteDescription")}</AlertDialogDescription>
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
            <AlertDialogClose value="confirm" className="text-failed">{t("templates.deleteConfirm")}</AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </Dialog>
    </>
  );
}
