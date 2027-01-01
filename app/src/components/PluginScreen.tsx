import { lazy, Suspense, useCallback, useMemo, useRef, useState } from "react";
import { toast } from "@ui-sdk/react/toast";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api";
import { useProjects } from "@/lib/daemon";
import { setPanelFolder, usePanelFolder } from "@/lib/panel-folder";
import { useScreenProject } from "@/lib/screen-project";
import { openCenterFile, useWorkspaceStore } from "@/lib/task-workspace";
import type { OpenFileRequest } from "./mcp-apps/McpAppHost";
import { usePlugins } from "@/lib/plugins";
import { tauri } from "@/lib/tauri";
import { useUserSettings } from "@/lib/settings-context";
import { setProjectScope, useScope, useScopeFirst } from "@/lib/workspaces";
import { ControlledAddProjectDialog } from "./AddProjectDialog";
import { PluginPanel } from "./PluginActions";
import { WorkspaceEditor } from "./WorkspacePicker";

const McpAppHost = lazy(() => import("./mcp-apps/McpAppHost"));
const NativeBrowser = lazy(() => import("./NativeBrowser"));
const WebBrowser = lazy(() => import("./NativeBrowser").then((m) => ({ default: m.WebBrowser })));

/** Quantas vezes `value` mudou: diz ao plugin que há o que reler, sem contar o quê a quem não tem o escopo. */
function useRevision(value: string) {
  const seen = useRef({ value, count: 0 });
  if (seen.current.value !== value) seen.current = { value, count: seen.current.count + 1 };
  return seen.current.count;
}

export function PluginScreen({ pluginId, screenId }: { pluginId: string; screenId: string }) {
  const { t } = useTranslation();
  const plugins = usePlugins();
  const { scope, spaces, includes } = useScope();
  const activeProjectId = scope.startsWith("project:") ? scope.slice(8) : undefined;
  const projects = useProjects().data;
  const onScreen = useScreenProject(projects ?? []);
  // Sem projeto na tela, o espaço de trabalho com um projeto só também diz qual é o atual.
  const inSpace = scope.startsWith("workspace:") ? projects?.filter((p) => includes(p.id)) : undefined;
  // O recorte escolhido com uma conversa de fora dele aberta vale até a próxima tela: senão os painéis ficariam na pasta antiga.
  const scopeFirst = useScopeFirst() && !!(inSpace?.length || activeProjectId);
  const shown = scopeFirst && onScreen && !includes(onScreen.id) ? null : onScreen;
  const screenProject = shown ?? (inSpace?.length === 1 ? inSpace[0] : null);
  const space = spaces.find((w) => scope === `workspace:${w.id}`);
  const screenWorkspace = useMemo(() => space && { id: space.id, name: space.name, projects: space.projects }, [space]);
  const folder = usePanelFolder();
  const revision = useRevision(JSON.stringify([projects?.map((p) => [p.id, p.name, p.path]), spaces.map((w) => [w.id, w.name, w.projects])]));
  const store = useWorkspaceStore();
  const openFile = useCallback(({ projectId, path, mode, line }: OpenFileRequest) => {
    if (!projects?.some((p) => p.id === projectId)) return;
    if (mode !== "external") return openCenterFile(store, projectId, path, mode, line);
    void api.openProjectInEditor(projectId, path || undefined).then(
      (r) => toast.success(t("editor.opened"), { description: r.opened }),
      (e: Error) => toast.error(t("editor.error"), { description: e.message }),
    );
  }, [projects, store, t]);
  // Quem pediu espera o diálogo fechar. Um pedido por vez: com um aberto, o segundo volta sem projeto.
  const [adding, setAdding] = useState(false);
  const answer = useRef<(projectId: string | null) => void>(null);
  const addProject = useCallback(() => new Promise<string | null>((resolve) => {
    if (answer.current) return resolve(null);
    answer.current = resolve;
    setAdding(true);
  }), []);
  const [editing, setEditing] = useState<string | null>(null);
  const spaceAnswer = useRef<(workspaceId: string | null) => void>(null);
  const editWorkspace = useCallback((id?: string) => new Promise<string | null>((resolve) => {
    if (spaceAnswer.current || (id && !spaces.some((w) => w.id === id))) return resolve(null);
    spaceAnswer.current = resolve;
    setEditing(id ?? "new");
  }), [spaces]);
  const answerSpace = (id: string | null) => {
    spaceAnswer.current?.(id);
    spaceAnswer.current = null;
    setEditing(null);
  };
  const { nativeBrowser } = useUserSettings();
  const plugin = plugins.data?.find((p) => p.id === pluginId && p.status === "enabled");
  const screen = plugin?.actions?.find((a) => a.location === "screen" && a.id === screenId);
  const isBrowserScreen = !!(plugin?.embedded && screen?.native_browser);
  const native = !!(nativeBrowser && isBrowserScreen && tauri());
  const webBrowser = isBrowserScreen && !native;
  const panel = useQuery({
    queryKey: ["plugin-screen", pluginId, screenId],
    enabled: !!screen && !native && !webBrowser,
    queryFn: () => api.pluginAction(pluginId, screenId, undefined, true),
    retry: false,
  });
  if (native) return <Suspense fallback={<p className="p-6">{t("router.loadingScreen")}</p>}><NativeBrowser pluginId={pluginId} /></Suspense>;
  if (webBrowser) return <Suspense fallback={<p className="p-6">{t("router.loadingScreen")}</p>}><WebBrowser pluginId={pluginId} /></Suspense>;
  if (plugins.isPending || (screen && panel.isPending)) return <p className="p-6">{t("router.loadingScreen")}</p>;
  if (!screen || !panel.data) return <p className="p-6 text-failed">{panel.error?.message || t("plugins.loadError")}</p>;
  const singleApp =
    !panel.data.text &&
    Object.keys(panel.data.fields).length === 0 &&
    panel.data.blocks?.length === 1 &&
    panel.data.blocks[0].type === "mcp_app" &&
    panel.data.blocks[0].full_bleed
      ? panel.data.blocks[0]
      : null;
  if (singleApp) {
    return (
      <section className="flex h-full min-h-0 flex-col">
        <Suspense fallback={<p className="p-6">{t("router.loadingScreen")}</p>}>
          <McpAppHost
            kind="plugin"
            sourceId={pluginId}
            uri={singleApp.uri}
            title={singleApp.title || screen.label}
            projectId={activeProjectId}
            screenProjectId={screenProject?.id}
            screenWorkspace={screenWorkspace}
            screenFolder={folder}
            projectsRevision={revision}
            onFolder={setPanelFolder}
            onOpenFile={openFile}
            onAddProject={addProject}
            onEditWorkspace={editWorkspace}
            fullBleed
          />
        </Suspense>
        {editing && <WorkspaceEditor initial={spaces.find((w) => w.id === editing)} close={() => answerSpace(null)}
          saved={(saved) => {
            // O recorte do topo é do usuário: só muda se apontava para o espaço excluído.
            if (!saved && scope === `workspace:${editing}`) setProjectScope("all");
            answerSpace(saved?.id ?? null);
          }} />}
        <ControlledAddProjectDialog open={adding} onClose={(project) => {
          answer.current?.(project?.id ?? null);
          answer.current = null;
          setAdding(false);
        }} />
      </section>
    );
  }
  return (
    <section className="h-full overflow-auto p-6">
      <p className="text-muted-fg text-sm">{pluginId}</p>
      <h1 className="mb-5 text-xl font-semibold">{screen.label}</h1>
      <PluginPanel key={pluginId + "/" + screenId} data={panel.data} plugin={pluginId} action={screenId} screen />
    </section>
  );
}
