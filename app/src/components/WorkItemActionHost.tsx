import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { invalidateActions, useActionHandler } from "@/lib/actions";
import { workItemOf, type WorkItemTarget } from "@/lib/actions/work-items";
import { workItemQuery } from "@/lib/daemon";
import { openExternal } from "@/lib/links";
import { toolWindows } from "@/lib/tool-windows";
import { selectWorkItem } from "@/lib/work-items";
import { copyText } from "./menus/ActionMenu";
import { delegateWorkItem } from "./WorkItems";

/** Quem executa as ações de work item (`lib/actions/work-items.ts`), montado uma vez no shell. */
export function WorkItemActionHost() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const [delegating, setDelegating] = useState<string>();
  useEffect(() => { invalidateActions(); }, [delegating]);

  // A lista abaixo é fixa: os hooks rodam sempre na mesma ordem.
  const handle = (id: string, run: (target: WorkItemTarget) => unknown, enabled?: (target: WorkItemTarget) => boolean) =>
    useActionHandler(id, (ctx) => {
      const target = workItemOf(ctx);
      if (!target) return false;
      void run(target);
    }, enabled && ((ctx) => { const target = workItemOf(ctx); return !!target && enabled(target); }));

  handle("workItem.open", ({ projectId, provider, item }) => {
    selectWorkItem({ projectId, provider, id: item.id });
    toolWindows.show("workItems", { focus: true });
  });
  handle("workItem.copyId", ({ item }) => copyText(item.id));
  handle("workItem.copyUrl", ({ item }) => copyText(item.url));
  handle("workItem.openInBrowser", ({ item }) =>
    openExternal(item.url).catch((e: Error) => void toast.error(t("workItems.openError"), { description: e.message })));
  // A linha só tem o resumo do item: o Delegar recebe o item inteiro, lido (ou do cache) antes.
  handle("workItem.delegate", async ({ projectId, provider, item }) => {
    setDelegating(item.id);
    try {
      delegateWorkItem(projectId, await qc.fetchQuery(workItemQuery(projectId, provider, item.id)));
    } catch (e) {
      toast.error(t("workItems.loadError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setDelegating(undefined);
    }
  }, ({ item }) => item.id !== delegating);

  return null;
}
