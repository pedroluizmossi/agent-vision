import { useEffect, useRef, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { CheckIcon } from "lucide-react";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { toast } from "@ui-sdk/react/toast";
import { api, type Project } from "@/api";
import { invalidateActions, useActionHandler, type ActionContext } from "@/lib/actions";
import { projectOfTarget, projectTargetOf, type ProjectTarget } from "@/lib/actions/projects";
import { useActiveChats, useAddProject, useProjects, useRemoveProject, useTasks } from "@/lib/daemon";
import { isRunning, useJobs, useStartJob } from "@/lib/jobs";
import { WITH_CHATS } from "@/lib/chats";
import { activeInProject } from "@/lib/projects";
import { useUserSettings } from "@/lib/settings-context";
import { hideFolder, syncHiddenFolders } from "@/lib/sidebar-state";
import { useOpenTerminal } from "@/lib/terminals";
import { downloadTasksCsv } from "./ExportTasksButton";
import { copyText } from "./menus/ActionMenu";
import { StopAllButton } from "./StopAllButton";

type Modal = { kind: "remove" | "stop"; project: Project };

/** Quem executa as ações de projeto (`lib/actions/projects.ts`), montado uma vez no shell. */
export function ProjectActionHost() {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const registered = useProjects().data;
  const projects = registered ?? [];
  const tasks = useTasks().data;
  const chats = useActiveChats().data;
  const { countChats } = useUserSettings();
  const add = useAddProject();
  const terminal = useOpenTerminal();
  const fetchProject = useStartJob(api.fetchProject);
  const jobs = useJobs().data;
  const [modal, setModal] = useState<Modal>();
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { invalidateActions(); }, [busy, jobs, tasks, chats]);

  // Pela lista, e não pelo clique em remover: vale também para o que a CLI, o assistente ou outra janela mudam.
  const before = useRef<Project[]>([]);
  useEffect(() => {
    if (!registered) return;
    syncHiddenFolders(before.current, registered);
    before.current = registered;
  }, [registered]);

  const track = <T,>(key: string, work: () => Promise<T>) => {
    setBusy((prev) => new Set(prev).add(key));
    return work().finally(() => setBusy((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    }));
  };
  const error = (key: string) => (e: Error) => void toast.error(t(key), { description: e.message });
  // Tarefas e chats de topo ainda ativos no projeto: parar tudo só vale com algum.
  const active = (project: Project) => activeInProject(project.id, projects, tasks, chats);
  const free = (op: string) => (ctx: ActionContext) => !busy.has(`${op}:${projectTargetOf(ctx)?.cwd}`);

  // As listas abaixo são fixas: os hooks rodam sempre na mesma ordem.
  const handle = (id: string, run: (project: Project, target: ProjectTarget) => unknown, enabled?: (ctx: ActionContext) => boolean) =>
    useActionHandler(id, (ctx) => {
      const target = projectTargetOf(ctx);
      if (!target?.project) return false;
      void run(target.project, target);
    }, enabled);
  handle("project.overview", (p) => navigate({ to: "/projects/$projectId", params: { projectId: p.id } }));
  handle("project.conversation", (p) => navigate({ to: "/projects/$projectId/conversation", params: { projectId: p.id } }));
  handle("project.board", (p) => navigate({ to: "/board/$projectId", params: { projectId: p.id } }));
  handle("project.settings", (p) => navigate({ to: "/projects/$projectId", params: { projectId: p.id }, hash: "project-settings" }));
  handle("project.openEditor", (project) => api.openProjectInEditor(project.id).then(
    (r) => void toast.success(t("editor.opened"), { description: r.opened }), error("editor.error")));
  handle("project.openTerminal", (_, target) => track(`terminal:${target.cwd}`, () =>
    terminal.mutateAsync({ agent: null, cwd: target.cwd, session_id: null })).catch(error("terminal.openError")), free("terminal"));
  handle("project.exportTasks", (project) => downloadTasksCsv({ project: project.id, ...(countChats ? WITH_CHATS : {}) }, project.name, t, i18n.resolvedLanguage));
  handle("project.pause", (project) => track(`pause:${project.path}`, () => api.pauseProject(project.id, !project.paused)).then(() => {
    void qc.invalidateQueries({ queryKey: ["projects"] });
    toast.success(t(project.paused ? "pause.resumed" : "pause.paused", { name: project.name }));
  }, error("pause.error")), (ctx) => { const p = projectOfTarget(ctx); return !p || !busy.has(`pause:${p.path}`); });
  // O fim avisa com o que a busca fez (`pullDetail`), como o de qualquer job.
  handle("project.fetch", (project) => track(`fetch:${project.path}`, () => fetchProject.mutateAsync(project.id))
    .catch(error("projects.fetch.error")), (ctx) => {
    const p = projectOfTarget(ctx);
    return !p || !(busy.has(`fetch:${p.path}`) || jobs?.some((job) => job.kind === "projects.fetch" && job.target === p.id && isRunning(job)));
  });
  handle("project.stopAll", (project) => setModal({ kind: "stop", project }),
    (ctx) => { const p = projectOfTarget(ctx); return !!p && active(p) > 0; });
  handle("project.remove", (project) => setModal({ kind: "remove", project }));
  useActionHandler("project.copyPath", (ctx) => {
    const target = projectTargetOf(ctx);
    if (!target) return false;
    void copyText(target.cwd, "sidebar.pathCopied");
  });
  useActionHandler("project.hide", (ctx) => {
    const target = projectTargetOf(ctx);
    if (!target || target.project) return false;
    hideFolder(target.cwd);
  });
  useActionHandler("project.add", (ctx) => {
    const target = projectTargetOf(ctx);
    if (!target || target.project) return false;
    void track(`add:${target.cwd}`, () => add.mutateAsync(target.cwd)).catch(error("projects.addError"));
  }, free("add"));

  const dismiss = () => setModal(undefined);
  if (modal?.kind === "stop") {
    return <StopAllButton key={modal.project.id} project={modal.project} active={active(modal.project)} dismiss={dismiss} />;
  }
  return modal?.kind === "remove" && <RemoveProjectDialog project={modal.project} close={dismiss} />;
}

function RemoveProjectDialog({ project, close }: { project: Project; close: () => void }) {
  const { t } = useTranslation();
  const removeProject = useRemoveProject();
  const [files, setFiles] = useState(false);
  return (
    <AlertDialog open onOpenChange={(next, details) => {
      if (next) return;
      close();
      if (details.returnValue === "confirm") {
        removeProject.mutateAsync({ id: project.id, files }).catch((e: Error) =>
          toast.error(t("sidebar.removeError"), { description: e.message }),
        );
      }
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("sidebar.removeConfirmTitle", { name: project.name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          <Trans t={t} i18nKey={files ? "projects.clone.removeWithFiles" : "sidebar.removeConfirmDescription"}
            components={{ path: <code className="font-mono break-all">{project.path}</code> }} />
        </AlertDialogDescription>
        {project.origin && (
          <label data-slot="label" className="flex items-start gap-2 text-sm">
            <Checkbox className="mt-0.5" checked={files} onCheckedChange={(value) => setFiles(value === true)}>
              <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
            </Checkbox>
            <span className="flex min-w-0 flex-col">
              <span>{t("projects.clone.removeFiles")}</span>
              <span className="text-muted-fg text-xs">{t("projects.clone.removeFilesHint")}</span>
            </span>
          </label>
        )}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">{t("sidebar.removeProject")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
