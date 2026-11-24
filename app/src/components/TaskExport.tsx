import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { ClipboardCopyIcon, DownloadIcon, FileTextIcon, MessageSquareTextIcon } from "lucide-react";
import { api, type Task } from "@/api";
import { shortId } from "@/lib/format";

type ExportAction = "copy" | "copy-chat" | "download";

/** Exporta a conversa da tarefa em Markdown: copiar (com ou sem ferramentas) ou baixar o arquivo. */
export function ExportMenu({ task }: { task: Task }) {
  const { t } = useTranslation();
  const run = async (action: ExportAction) => {
    try {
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
      toast.error(t("export.error"), { description: e instanceof Error ? e.message : undefined });
    }
  };
  return (
    <Menu onAction={(value) => void run(value as ExportAction)}>
      <MenuTrigger>
        <FileTextIcon aria-hidden /> {t("export.menu")}
      </MenuTrigger>
      <MenuContent className="min-w-56">
        <MenuItem value="copy">
          <ClipboardCopyIcon aria-hidden className="size-3.5" />
          {t("export.copy")}
        </MenuItem>
        <MenuItem value="copy-chat">
          <MessageSquareTextIcon aria-hidden className="size-3.5" />
          {t("export.copyChat")}
        </MenuItem>
        <MenuItem value="download">
          <DownloadIcon aria-hidden className="size-3.5" />
          {t("export.download")}
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
