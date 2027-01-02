import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { api } from "@/api";
import { type Origin, ORIGINS } from "@/lib/origin";
import { saveBlob } from "@/lib/image-actions";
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
        origins: Object.fromEntries(ORIGINS.map((origin) => [origin, t(`origin.one.${origin}`)])) as Record<Origin, string>,
        attached: t("part.sent"),
        untitled: t("session.untitled"),
        tool: t("export.tool"),
        output: t("export.output"),
        session: t("export.session"),
        folder: t("export.folder"),
      });
      if (action === "download") {
        saveBlob(new Blob([md], { type: "text/markdown" }), `${t("export.sessionFile")}-${session.id.slice(0, 8)}.md`);
      } else {
        await navigator.clipboard.writeText(md);
        toast.success(t("export.copied"));
      }
    } catch (e) {
      toast.error(t("export.error"), { description: e instanceof Error ? e.message : undefined });
    }
  };
}
