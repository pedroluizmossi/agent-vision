// O painel de detalhes da sessão local, com as mesmas seções do chat e da tarefa no que a sessão tem: onde ela roda,
// modelos e custo indexados pelo daemon, o que a conversa mudou e os servidores do projeto. Contexto, ferramentas,
// subtarefas e anotações são de tarefa e ficam de fora.
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import type { LocalSession } from "@/api";
import { ChatServers } from "./ChatServers";
import { Meta } from "./DetailMeta";
import { BranchMeta, ChangesSection, DETAIL_HEADING, useFolderGit } from "./DetailSections";
import { SessionStatsPanel } from "./SessionStats";

export function SessionDetails({ session, messages, onClose }: {
  session: LocalSession;
  messages: ReadonlyArray<UIMessage>;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const { project, git } = useFolderGit(session.cwd);
  const updatedAt = new Date(session.updated_at_ms);

  return (
    <aside
      aria-label={t("session.details")}
      className="border-line bg-bg absolute inset-y-0 end-0 z-10 flex w-[min(22rem,100%)] flex-col border-s shadow-lg lg:static lg:w-80 lg:shadow-none xl:w-88"
    >
      <div className="border-line flex items-center justify-between gap-2 border-b px-3 py-2">
        <h2 className="text-sm font-medium">{t("session.details")}</h2>
        <Button aria-label={t("session.hideDetails")} title={t("session.hideDetails")} onClick={onClose}
          className="text-muted-fg size-7 border-transparent bg-transparent p-0 shadow-none">
          <XIcon aria-hidden />
        </Button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto overscroll-y-contain px-4 py-4">
        <section aria-label={t("chat.env")} className="flex flex-col gap-2">
          <h3 className={DETAIL_HEADING}>{t("chat.env")}</h3>
          <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
            <Meta label={t("task.directory")} value={session.cwd || t("session.noProject")} mono wide />
            <BranchMeta worktree={null} git={git} />
            <Meta
              label={t("session.lastActivity")}
              value={<time dateTime={updatedAt.toISOString()}>{updatedAt.toLocaleString(i18n.resolvedLanguage, { dateStyle: "short", timeStyle: "short" })}</time>}
              wide
            />
            <Meta label={t("session.id")} value={session.id} mono wide />
          </dl>
        </section>

        <section aria-label={t("session.usage")} className="flex flex-col gap-2">
          <h3 className={DETAIL_HEADING}>{t("session.usage")}</h3>
          <SessionStatsPanel agent={session.agent} sessionId={session.id} />
        </section>

        <ChangesSection messages={messages} git={git} />
        {project && <ChatServers projectId={project.id} />}
      </div>
    </aside>
  );
}
