// As referências (`@`) que foram com o pedido: uma linha por item embaixo do balão, fechada até o clique.

import { useTranslation } from "react-i18next";
import { CircleDotIcon, ExternalLinkIcon, FileTextIcon, GitBranchIcon, GitPullRequestIcon, ListTodoIcon, MessagesSquareIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Disclosure } from "@/components/Disclosure";
import { WorkItemMarkdown } from "@/components/WorkItemMarkdown";
import { readReference, type SentReference } from "@/lib/context-data";
import { openExternal } from "@/lib/links";

const ICON = { item: CircleDotIcon, pull: GitPullRequestIcon, task: ListTodoIcon, chat: MessagesSquareIcon, git: GitBranchIcon, other: FileTextIcon };

function Reference({ reference: { kind, label, head, body, url } }: { reference: SentReference }) {
  const { t } = useTranslation();
  const Icon = ICON[kind];
  return (
    <Disclosure className="border-line rounded-lg border text-sm" triggerClassName="px-3 py-1.5 font-normal [&>svg]:text-muted-fg" summary={<>
        <Icon aria-hidden className="size-3.5 shrink-0" />
        <span className="min-w-0 truncate text-xs">{label || t("context.gitStatus")}</span>
      </>}>
      <div className="border-line flex max-h-96 flex-col gap-2 overflow-auto border-t px-3 py-2">
        {head && <p className="text-muted-fg text-xs whitespace-pre-wrap wrap-anywhere">{head}</p>}
        {url && (
          <Button className="h-7 gap-1.5 self-start px-2 text-xs" onClick={() => void openExternal(url)}>
            <ExternalLinkIcon aria-hidden className="size-3.5" />{t("context.openItem")}
          </Button>
        )}
        {body && (kind === "item" || kind === "pull"
          ? <WorkItemMarkdown text={body} />
          : <pre className="text-xs whitespace-pre-wrap break-words">{body}</pre>)}
      </div>
    </Disclosure>
  );
}

export function SentContext({ references }: { references: string[] }) {
  const { t } = useTranslation();
  return (
    <ul aria-label={t("context.sent")} className="flex w-full max-w-[85%] flex-col items-end gap-1">
      {references.map((text, i) => <li key={i} className="max-w-full min-w-0"><Reference reference={readReference(text)} /></li>)}
    </ul>
  );
}
