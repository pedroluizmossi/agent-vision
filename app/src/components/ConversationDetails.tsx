import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import type { TaskWorktree } from "@/api";
import { cx } from "@/lib/cx";
import { ChatServers } from "./ChatServers";
import { BranchMeta, ChangesSection, DETAIL_HEADING, useFolderGit } from "./DetailSections";
import { Meta } from "./DetailMeta";
import { defineControl } from "@/lib/control-actions";

const closeAction = defineControl("conversationDetails.close", "contextMenu.actions");


export function DetailsPanel({ id, label, closeLabel, onClose, width, selector, children }: {
  id?: string;
  label: string;
  closeLabel?: string;
  onClose: () => void;
  width?: string;
  selector?: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const close = closeLabel ?? t("task.closeDetails");
  return (
    <aside id={id} aria-label={label} className={cx(
      "border-line bg-bg absolute inset-y-0 end-0 z-10 flex flex-col border-s shadow-lg lg:static lg:shadow-none",
      width ?? "w-[min(22rem,100%)] lg:w-80 xl:w-88",
    )}>
      <div className="border-line grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2 border-b px-3 py-2">
        {selector ?? <h2 className="text-sm font-medium">{label}</h2>}
        <Button aria-label={close} title={close} {...closeAction.button(onClose)}
          className="text-muted-fg size-7 self-start border-transparent bg-transparent p-0 shadow-none">
          <XIcon aria-hidden />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain">{children}</div>
    </aside>
  );
}

export function ConversationDetails({ cwd, worktree, messages, taskId, environment, usageLabel, usage, children }: {
  cwd: string | null;
  worktree?: TaskWorktree | null;
  messages: ReadonlyArray<UIMessage>;
  taskId?: string;
  environment: ReactNode;
  usageLabel?: string;
  usage: ReactNode;
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const { project, git } = useFolderGit(cwd, worktree);
  const usageTitle = usageLabel ?? t("chat.contextCost");
  return (
    <div className="flex flex-col gap-5 px-4 py-4">
      <section aria-label={t("chat.env")} className="flex flex-col gap-2">
        <h3 className={DETAIL_HEADING}>{t("chat.env")}</h3>
        <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
          <Meta label={t("task.directory")} value={cwd || t("session.noProject")} mono wide
            copy={cwd ? { text: cwd, label: t("chat.copyDirectory") } : undefined} />
          <BranchMeta worktree={worktree ?? null} git={git} />
          {environment}
        </dl>
      </section>
      <section aria-label={usageTitle} className="flex flex-col gap-2">
        <h3 className={DETAIL_HEADING}>{usageTitle}</h3>
        {usage}
      </section>
      <ChangesSection messages={messages} git={git} projectId={project?.id} roots={[worktree?.path, worktree?.repo, cwd]} />
      {project && <ChatServers projectId={project.id} taskId={taskId} />}
      {children}
    </div>
  );
}
