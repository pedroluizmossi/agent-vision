import { registerPluginActions, resolveAction, useActionCatalog, type ActionDef } from "@/lib/actions";
import { MenuItem, MenuSeparator } from "@ui-sdk/react/menu";
import { useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { PluginPanelData, PluginInteraction, PluginMenuContext } from "@/api";
import { toast } from "@ui-sdk/react/toast";
import { api, type PluginAction, type PluginInfo } from "@/api";
import { PLUGINS_KEY, usePlugins } from "@/lib/plugins";

type Source = { task?: string; context?: PluginMenuContext };

function authorized(list: PluginInfo[] | undefined, plugin: string, action: string, location: PluginAction["location"]) {
  return list?.some((p) => p.id === plugin && p.status === "enabled" &&
    p.actions?.some((a) => a.id === action && a.location === location)) ?? false;
}

function matchesSource(value: unknown, location: NonNullable<ActionDef["pluginMenu"]>): value is Source {
  if (!value || typeof value !== "object") return false;
  if (location === "task") return "task" in value && typeof value.task === "string" && !("context" in value);
  return "context" in value && !!value.context && typeof value.context === "object"
    && "surface" in value.context && value.context.surface === location;
}

export function PluginMenuItems({ source, separate }: { source: Source; separate?: boolean }) {
  const location = source.context?.surface ?? "task";
  const items = useActionCatalog(true).flatMap((def) => {
    if (def.pluginMenu !== location) return [];
    const item = resolveAction(def.id, source, "menu");
    return item ? [item] : [];
  });
  if (!items.length) return null;
  return <>
    {separate && <MenuSeparator />}
    {items.map(({ id, def, disabled, run }) =>
      <MenuItem key={id} disabled={disabled} onSelect={() => { run(); }}>{def.label}</MenuItem>)}
  </>;
}

// Um único dono dos diálogos. Nenhuma linha registra um handler que possa capturar outra linha.
export function PluginActionHost() {
  const navigate = useNavigate();
  const { data } = usePlugins();
  const client = useQueryClient();
  const { t } = useTranslation();
  const [panel, setPanel] = useState<{ title: string; data: PluginPanelData; plugin: string; action: string; task?: string; menuContext?: PluginMenuContext }>();
  useEffect(() => {
    if (!panel) return;
    const location = panel.menuContext?.surface ?? (panel.task ? "task" : "palette");
    if (!authorized(data, panel.plugin, panel.action, location)) setPanel(undefined);
  }, [data, panel]);

  useEffect(() => {
    const definitions: ActionDef[] = [];
    for (const plugin of data ?? []) {
      if (plugin.status !== "enabled") continue;
      for (const action of plugin.actions ?? []) {
        const location = action.location;
        if (location === "dashboard" || location === "chat" || location === "message") continue;
        const menu = location === "palette" || location === "screen" ? undefined : location;
        const title = plugin.id + " · " + action.label;
        // A autorização pode mudar antes do clique. A validação final continua no daemon.
        const allowed = () => authorized(client.getQueryData<PluginInfo[]>(PLUGINS_KEY), plugin.id, action.id, location);
        definitions.push({
          id: "plugin." + plugin.id + "/" + action.id, title: "plugins.title", label: title,
          category: "view", contextual: !!menu, pluginMenu: menu,
          visible: ({ payload }) => menu ? matchesSource(payload, menu) : payload === undefined,
          enabled: allowed,
          run: ({ payload }) => {
            if (location === "screen") {
              void navigate({ to: "/plugins/$pluginId/$screenId", params: { pluginId: plugin.id, screenId: action.id } });
              return;
            }
            const source = menu && matchesSource(payload, menu) ? payload : undefined;
            const task = source?.task;
            const menuContext = source?.context;
            const request = menuContext ? api.pluginAction(plugin.id, action.id, task, false, undefined, menuContext)
              : api.pluginAction(plugin.id, action.id, task);
            void request.then((result) => {
              if (allowed()) setPanel({ title, data: result, plugin: plugin.id, action: action.id, task, menuContext });
            }).catch((error: Error) => toast.error(error.message));
          },
        });
      }
    }
    return registerPluginActions(definitions);
  }, [data, client, navigate]);

  return panel && (
    <Dialog open onOpenChange={(open) => { if (!open) setPanel(undefined); }}>
      <DialogBackdrop />
      <DialogContent className="modal-md max-h-[80dvh] overflow-auto">
        <DialogTitle>{panel.title}</DialogTitle>
        <PluginPanel {...panel} dismiss={() => setPanel(undefined)} />
        <DialogClose>{t("shortcuts.close")}</DialogClose>
      </DialogContent>
    </Dialog>
  );
}

const PluginBlocks = lazy(() => import("./PluginBlocks"));

export type PanelContext = { surface: "dashboard" | "chat"; project_id?: string };
export const surfaceKey = (plugin: string, action: string, task?: string, project?: string) =>
  ["plugin-surface", plugin, action, task, project];

export function PluginPanel({ data: original, plugin, action, task, screen = false, dismiss, context, menuContext }: {
  menuContext?: PluginMenuContext;
  context?: PanelContext;
  dismiss?: () => void;
  data: PluginPanelData; plugin: string; action: string; task?: string; screen?: boolean;
}) {
  const client = useQueryClient();
  const update = useMutation({
    onSuccess: (value) => {
      const key = surfaceKey(plugin, action, task, context?.project_id);
      if (context) client.setQueryData(key, value);
      void client.invalidateQueries({ queryKey: ["plugin-surface", plugin],
        predicate: (q) => !context || !key.every((v, i) => v === q.queryKey[i]) });
      if (screen && !context) client.setQueryData(["plugin-screen", plugin, action], value);
      else void client.invalidateQueries({ queryKey: ["plugin-screen", plugin] });
      void client.invalidateQueries({ queryKey: ["plugin-badge", plugin] });
    },
    mutationFn: (input: PluginInteraction) => {
      if (menuContext) return api.pluginAction(plugin, action, task, false, input, menuContext);
      if (context) return api.pluginAction(plugin, action, task, true, input, context);
      return api.pluginAction(plugin, action, task, screen, input);
    },
  });
  const [result, setResult] = useState<PluginPanelData>();
  const data = screen ? original : result ?? original;
  return (
    <div className="space-y-3 text-sm wrap-anywhere">
      {data.text && <p className="whitespace-pre-wrap">{data.text}</p>}
      <dl className="divide-line divide-y">
        {Object.entries(data.fields).map(([key, value]) => (
          <div className="grid grid-cols-2 gap-3 py-2" key={key}>
            <dt className="text-muted-fg">{key}</dt><dd>{value}</dd>
          </div>
        ))}
      </dl>
      {!!data.blocks?.length && <Suspense fallback={null}>
        <PluginBlocks dismiss={dismiss} blocks={data.blocks} busy={update.isPending}
          send={(input) => update.mutate(input, { onSuccess: setResult })} />
      </Suspense>}
      {update.isError && <p role="alert" className="text-failed">{update.error.message}</p>}
    </div>
  );
}
