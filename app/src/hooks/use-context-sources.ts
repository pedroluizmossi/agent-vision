import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { api, type Bot } from "@/api";
import { useProjectFileIndex, useProjects } from "@/lib/daemon";
import { projectFolders } from "@/lib/context/folders";
import { taskOptions } from "@/lib/context/task-options";
import { useRemoteContext } from "@/hooks/use-remote-context";
import { contextGroups, type ContextOption } from "@/lib/context/registry";

export function useContextSources(projectId: string | undefined, open: boolean, query: string, bots?: Bot[], conversation?: { taskId?: string }) {
  const { t } = useTranslation();
  const index = useProjectFileIndex(projectId, open);
  const files = index.data?.files;
  const folders = useMemo(() => files ? projectFolders(files) : [], [files]);
  const enabled = !!(open && projectId && conversation);
  const tasks = useQuery({
    queryKey: ["context-recent", projectId],
    queryFn: () => api.tasks(100, undefined, { project: projectId, roots: true, chat: "all" }),
    enabled,
    staleTime: 15_000,
  });
  const projects = useProjects();
  const remote = useRemoteContext(projectId, enabled, query);
  const current = conversation?.taskId;
  const groups = useMemo(() => {
    if (!open) return [];
    let options: ContextOption[] | undefined;
    if (enabled && projectId) {
      options = taskOptions(tasks.data ?? [], projects.data ?? [], projectId, current, query)
        .map(({ id, label, chat }) => ({ ref: { kind: "task", id }, label, chat }));
      const label = t("context.gitStatus");
      if (("git " + label).toLowerCase().includes(query.trim().toLowerCase())) {
        options.unshift({ ref: { kind: "git" }, label });
      }
      options.push(...remote.options);
    }
    return contextGroups({ files: files ?? [], folders, bots, options }, query);
  }, [open, enabled, projectId, current, query, tasks.data, projects.data, files, folders, bots, remote.options, t]);

  return {
    groups,
    truncated: index.data?.truncated,
    loading: remote.loading,
    empty: projectId && (index.isPending || remote.loading) ? t("delegate.filesLoading") : index.isError ? t("delegate.filesError") : t("delegate.noReferences"),
  };
}
