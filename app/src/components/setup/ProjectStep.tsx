import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CheckCircle2Icon, CircleDashedIcon, FolderPlusIcon } from "lucide-react";
import type { Project, SessionFolder } from "@/api";
import { AddProjectForm } from "@/components/AddProjectDialog";
import { AgentChip } from "@/components/StatusBadge";
import { useAddProject, useProjectFileIndex, useProjectGit, useProjectIntegrations, useProjects, useSessionFolders } from "@/lib/daemon";
import { relative } from "@/lib/format";
import { cx } from "@/lib/cx";
import { defineControl } from "@/lib/control-actions";

const chooseNamedAction = defineControl("projectStep.chooseNamed", "setup.project.chooseNamed");
const addFolderAction = defineControl("projectStep.addFolder", "setup.project.addFolder");


/**
 * Passo 2: cadastrar a pasta (o mesmo formulário do **Adicionar projeto**) ou uma das pastas onde as CLIs já
 * têm sessões. O que o daemon sabe da pasta aparece logo depois.
 */
export function ProjectStep({ chosen, onChoose }: { chosen: Project | undefined; onChoose: (project: Project) => void }) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const folders = useSessionFolders(true);
  const addProject = useAddProject();
  const [adding, setAdding] = useState<string | null>(null);

  const addFolder = async (folder: SessionFolder) => {
    setAdding(folder.path);
    try {
      const project = await addProject.mutateAsync(folder.path);
      toast.success(t("projects.added"), { description: project.path });
      onChoose(project);
    } catch (e) {
      toast.error(t("projects.addError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setAdding(null);
    }
  };

  return (
    <div className="grid gap-6 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
      <div className="flex min-w-0 flex-col gap-4">
        <section aria-labelledby="setup-project-form" className="border-line flex flex-col gap-3 rounded-lg border p-4">
          <h3 id="setup-project-form" className="text-sm font-semibold">{t("setup.project.formTitle")}</h3>
          <AddProjectForm onAdded={onChoose} />
        </section>
        {chosen && <ProjectDetection project={chosen} />}
        {projects.length > 0 && (
          <section aria-labelledby="setup-project-list" className="flex flex-col gap-2">
            <h3 id="setup-project-list" className="text-sm font-semibold">{t("setup.project.registered")}</h3>
            <ul className="flex flex-col gap-1">
              {projects.map((project) => (
                <li key={project.id} className="flex min-w-0 items-center gap-2 text-sm">
                  <span className="min-w-0 flex-1 truncate font-mono text-xs" title={project.path}>{project.path}</span>
                  {chosen?.id === project.id ? (
                    <span className="text-completed text-xs">{t("setup.project.chosen")}</span>
                  ) : (
                    <Button {...chooseNamedAction.button(() => onChoose(project))} className="text-xs"
                      aria-label={t("setup.project.chooseNamed", { name: project.name })}>
                      <span>{t("setup.project.choose")}</span>
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
      <section aria-labelledby="setup-project-suggestions" className="flex min-w-0 flex-col gap-2">
        <div className="flex flex-col gap-0.5">
          <h3 id="setup-project-suggestions" className="text-sm font-semibold">{t("setup.project.suggestions")}</h3>
          <p className="text-muted-fg text-xs">{t("setup.project.suggestionsHint")}</p>
        </div>
        {folders.isPending ? (
          <p role="status" className="av-shimmer text-muted-fg text-sm">{t("setup.project.suggestionsLoading")}</p>
        ) : folders.isError ? (
          <p role="alert" className="text-failed text-sm">{folders.error.message}</p>
        ) : folders.data.length === 0 ? (
          <p className="text-muted-fg text-sm">{t("setup.project.suggestionsEmpty")}</p>
        ) : (
          <ul aria-label={t("setup.project.suggestions")} className="flex flex-col gap-2">
            {folders.data.map((folder) => (
              <li key={folder.path} className="border-line flex min-w-0 flex-wrap items-center gap-2 rounded-lg border p-2 text-sm">
                <div className="flex min-w-0 flex-1 basis-60 flex-col gap-1">
                  <span className="min-w-0 truncate font-mono text-xs" title={folder.path}>{folder.path}</span>
                  <span className="text-muted-fg flex flex-wrap items-center gap-1.5 text-xs">
                    {folder.agents.map((agent) => <AgentChip key={agent} agent={agent} />)}
                    <span>{t("setup.project.lastUsed", { when: relative(folder.last_used_at, Date.now()) })}</span>
                  </span>
                </div>
                <Button
                  {...addFolderAction.button(() => void addFolder(folder), { disabled: adding !== null })}
                  aria-label={t("setup.project.addFolder", { path: folder.path })}
                  className="text-xs"
                >
                  <FolderPlusIcon aria-hidden className="size-3.5" />
                  <span>{t(adding === folder.path ? "projects.adding" : "setup.project.add")}</span>
                </Button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

/** O que o daemon já sabe da pasta: repositório git, instruções para agents e remoto do GitHub ou do Azure. */
function ProjectDetection({ project }: { project: Project }) {
  const { t } = useTranslation();
  const git = useProjectGit(project.id, false);
  const files = useProjectFileIndex(project.id, true);
  const integrations = useProjectIntegrations(project.id);
  const instructions = ["AGENTS.md", "CLAUDE.md"].filter((name) => files.data?.files.includes(name));
  const remotes = (integrations.data ?? []).filter((i) => i.provider === "github" || i.provider === "azure_devops");
  return (
    <section aria-labelledby="setup-project-detected" className="border-line flex flex-col gap-2 rounded-lg border p-4 text-sm">
      <h3 id="setup-project-detected" className="text-sm font-semibold">
        {t("setup.project.detected", { name: project.name })}
      </h3>
      <ul className="flex flex-col gap-1.5">
        <Detected
          pending={git.isPending}
          ok={git.data != null}
          text={git.data
            ? t("setup.project.git", { branch: git.data.branch ?? t("setup.project.detached") })
            : t(git.isError ? "setup.project.gitUnknown" : "setup.project.noGit")}
        />
        <Detected
          pending={files.isPending}
          ok={instructions.length > 0}
          // Com a lista cortada, a falta não prova nada: a linha só diz o que achou.
          text={instructions.length > 0
            ? t("setup.project.instructions", { files: instructions.join(", ") })
            : t(files.isError || files.data?.truncated ? "setup.project.instructionsUnknown" : "setup.project.noInstructions")}
        />
        <Detected
          pending={integrations.isPending}
          ok={remotes.length > 0}
          text={remotes.length > 0
            ? remotes.map((r) => t("setup.project.remote", { name: r.name, label: r.label })).join(" · ")
            : t("setup.project.noRemote")}
        />
      </ul>
    </section>
  );
}

function Detected({ pending, ok, text }: { pending: boolean; ok: boolean; text: string }) {
  const { t } = useTranslation();
  if (pending) return <li className="av-shimmer text-muted-fg text-xs">{t("setup.project.checking")}</li>;
  return (
    <li className="flex min-w-0 items-start gap-1.5 text-xs">
      {ok
        ? <CheckCircle2Icon aria-hidden className="text-completed mt-px size-3.5 shrink-0" />
        : <CircleDashedIcon aria-hidden className="text-muted-fg mt-px size-3.5 shrink-0" />}
      <span className={cx("min-w-0 break-words", !ok && "text-muted-fg")}>{text}</span>
    </li>
  );
}
