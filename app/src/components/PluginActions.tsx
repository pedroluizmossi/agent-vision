import { registerPluginAction, useActionHandler } from "@/lib/actions";
import { lazy, Suspense, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { PluginPanelData, PluginInteraction, PluginMenuContext } from "@/api";
import { toast } from "@ui-sdk/react/toast";
import { api, type PluginAction } from "@/api";
import { usePlugins } from "@/lib/plugins";

export function PluginShortcut({ id, label, run }: { id: string; label: string; run: () => void }) {
  useEffect(() => registerPluginAction(id, label), [id, label]);
  useActionHandler(id, run);
  return null;
}

export function usePluginActions(location: PluginAction["location"], enabled: boolean, task?: string, menuContext?: PluginMenuContext) {
  const { t } = useTranslation();
  const [panel, setPanel] = useState<{ title: string; data: PluginPanelData; plugin: string; action: string; task?: string; menuContext?: PluginMenuContext }>();
  const { data } = usePlugins(enabled);
  const items = (data ?? []).flatMap((p) => p.status === "enabled" ? (p.actions ?? [])
    .filter((a) => a.location === location || (location === "palette" && a.location === "screen"))
    .map((a) => ({ ...a, plugin: p.id, key: p.id + "/" + a.id, title: p.id + " · " + a.label })) : []);
  const run = (item: (typeof items)[number]) => {
    void (menuContext ? api.pluginAction(item.plugin, item.id, task, false, undefined, menuContext) : api.pluginAction(item.plugin, item.id, task))
      .then((result) => setPanel({ title: item.title, data: result, plugin: item.plugin, action: item.id, task, menuContext }))
      .catch((error: Error) => toast.error(error.message));
  };
  const dialog = panel && (
    <Dialog open onOpenChange={(open) => { if (!open) setPanel(undefined); }}>
      <DialogBackdrop />
      <DialogContent className="modal-md max-h-[80dvh] overflow-auto">
        <DialogTitle>{panel.title}</DialogTitle>
        <PluginPanel {...panel} dismiss={() => setPanel(undefined)} />
        <DialogClose>{t("shortcuts.close")}</DialogClose>
      </DialogContent>
    </Dialog>
  );
  return { items, run, dialog };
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
