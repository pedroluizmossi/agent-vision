import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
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
        session: t("export.session"),
        folder: t("export.folder"),
      });
      if (action === "download") {
        const url = URL.createObjectURL(new Blob([md], { type: "text/markdown" }));
        const link = document.createElement("a");
        link.href = url;
        link.download = `${t("export.sessionFile")}-${session.id.slice(0, 8)}.md`;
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
