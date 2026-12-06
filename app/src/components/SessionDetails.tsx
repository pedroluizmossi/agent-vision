import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import type { LocalSession } from "@/api";
import { ConversationDetails, DetailsPanel } from "./ConversationDetails";
import { Meta } from "./DetailMeta";
import { SessionStatsPanel } from "./SessionStats";

export function SessionDetails({ session, messages, onClose }: {
  session: LocalSession;
  messages: ReadonlyArray<UIMessage>;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const updatedAt = new Date(session.updated_at_ms);

  return (
    <DetailsPanel label={t("session.details")} closeLabel={t("session.hideDetails")} onClose={onClose}>
      <ConversationDetails cwd={session.cwd} messages={messages}
        environment={<>
          <Meta
            label={t("session.lastActivity")}
            value={<time dateTime={updatedAt.toISOString()}>{updatedAt.toLocaleString(i18n.resolvedLanguage, { dateStyle: "short", timeStyle: "short" })}</time>}
            wide
          />
          <Meta label={t("session.id")} value={session.id} mono wide />
        </>}
        usageLabel={t("session.usage")}
        usage={<SessionStatsPanel agent={session.agent} sessionId={session.id} />}
      />
    </DetailsPanel>
  );
}
