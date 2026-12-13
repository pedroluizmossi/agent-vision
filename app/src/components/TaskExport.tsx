import { targetAction } from "@/lib/context-menus/registry";
import { Fragment } from "react";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { ClipboardCopyIcon, DownloadIcon, FileTextIcon, LinkIcon, MessageSquareTextIcon } from "lucide-react";
import { api, type Task } from "@/api";
import { shortId } from "@/lib/format";

export type ExportAction = "copy" | "copy-chat" | "download" | "link";

export const EXPORT_ITEMS: { action: ExportAction; id: string; label: string; icon: typeof FileTextIcon; separated?: boolean }[] = [
  { action: "copy", id: "markdown", label: "export.copy", icon: ClipboardCopyIcon },
  { action: "copy-chat", id: "conversation", label: "export.copyChat", icon: MessageSquareTextIcon },
  { action: "download", id: "export", label: "export.download", icon: DownloadIcon },
  { action: "link", id: "link", label: "export.copyLink", icon: LinkIcon, separated: true },
];

/** Endereço completo da tarefa no app, para colar em outro lugar e voltar a ela. */
export function taskLink(id: string, location: Pick<Location, "origin" | "pathname"> = window.location): string {
  return `${location.origin}${location.pathname}#/tasks/${id}`;
}

/** Exporta a conversa da tarefa em Markdown (copiar, com ou sem ferramentas, ou baixar) e copia o link dela. */
export function useTaskExport(task: Task) {
  const { t } = useTranslation();
  return async (action: ExportAction) => {
    try {
      if (action === "link") {
        await navigator.clipboard.writeText(taskLink(task.id));
        toast.success(t("export.linkCopied"));
        return;
      }
      const markdown = await api.exportTask(task.id, action !== "copy-chat");
      if (action === "download") {
        const url = URL.createObjectURL(new Blob([markdown], { type: "text/markdown" }));
        const link = document.createElement("a");
        link.href = url;
        link.download = `tarefa-${shortId(task.id)}.md`;
        link.click();
        URL.revokeObjectURL(url);
      } else {
        await navigator.clipboard.writeText(markdown);
        toast.success(t("export.copied"));
      }
    } catch (e) {
      toast.error(t(action === "link" ? "export.linkError" : "export.error"), { description: e instanceof Error ? e.message : undefined });
    }
  };
}

export function ExportMenu({ task }: { task: Task }) {
  const { t } = useTranslation();
  const run = useTaskExport(task);
  return (
    <Menu>
      <MenuTrigger>
        <FileTextIcon aria-hidden /> {t("export.menu")}
      </MenuTrigger>
      <MenuContent className="min-w-56">
        {EXPORT_ITEMS.map(({ action, id, label, icon: Icon, separated }) => (
          <Fragment key={action}>
            {separated && <MenuSeparator />}
            <MenuItem value={action} {...targetAction({ kind: "task", task, exportTask: run }, id).item}>
              <Icon aria-hidden className="size-3.5" />
              {t(label)}
            </MenuItem>
          </Fragment>
        ))}
      </MenuContent>
    </Menu>
  );
}
