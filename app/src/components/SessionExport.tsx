import { targetAction } from "@/lib/context-menus/registry";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { ClipboardCopyIcon, DownloadIcon, FileTextIcon } from "lucide-react";
import { api } from "@/api";
import type { LocalSession } from "@/lib/sessions";
import { sessionMarkdown } from "@/lib/session-markdown";

/** Exporta a conversa de uma sessão local em Markdown: copiar ou baixar. */
export function useSessionExport() {
  const { t } = useTranslation();
  return async (session: LocalSession, action: string) => {
    try {
      const events = await api.sessionConversation(session.agent, session.id);
      const md = sessionMarkdown(session, events, {
        you: t("export.you"),
        untitled: t("session.untitled"),
        tool: t("export.tool"),
        output: t("export.output"),
      });
      if (action === "download") {
        const url = URL.createObjectURL(new Blob([md], { type: "text/markdown" }));
        const link = document.createElement("a");
        link.href = url;
        link.download = `sessao-${session.id.slice(0, 8)}.md`;
        link.click();
        URL.revokeObjectURL(url);
      } else {
        await navigator.clipboard.writeText(md);
        toast.success(t("export.copied"));
      }
    } catch (e) {
      toast.error(t("export.error"), { description: e instanceof Error ? e.message : undefined });
    }
  };
}

export function SessionExport({ session }: { session: LocalSession }) {
  const { t } = useTranslation();
  const run = useSessionExport();
  return (
    <Menu>
      <MenuTrigger>
        <FileTextIcon aria-hidden /> {t("export.menu")}
      </MenuTrigger>
      <MenuContent className="min-w-48">
        <MenuItem value="copy" {...targetAction({ kind: "session", session, markdown: () => run(session, "copy") }, "markdown").item}><ClipboardCopyIcon aria-hidden className="size-3.5" />{t("export.copy")}</MenuItem>
        <MenuItem value="download" {...targetAction({ kind: "session", session, download: () => run(session, "download") }, "download").item}><DownloadIcon aria-hidden className="size-3.5" />{t("export.download")}</MenuItem>
      </MenuContent>
    </Menu>
  );
}
