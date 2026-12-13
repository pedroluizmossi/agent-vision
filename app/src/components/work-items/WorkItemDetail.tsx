import { useEffect, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import {
  ArrowLeftIcon,
  BanIcon,
  BotIcon,
  ChevronRightIcon,
  CornerLeftUpIcon,
  ExternalLinkIcon,
  GitPullRequestIcon,
  LinkIcon,
  ListTreeIcon,
  MessageSquareIcon,
  PaperclipIcon,
  SendIcon,
  XIcon,
  type LucideIcon,
} from "lucide-react";
import type { IntegrationProvider, WorkItem, WorkItemComment, WorkItemRelative } from "@/api";
import { cx } from "@/lib/cx";
import { workItemQuery } from "@/lib/daemon";
import { bytes, count, dateTime, localDay } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { itemNumber } from "@/lib/work-item-sources";
import { unseenItems, useMarkWorkItemSeen, useWorkWatch } from "@/lib/work-watch";
import type { ItemSource } from "@/lib/work-items";
import { WorkItemMarkdown } from "../WorkItemMarkdown";
import { ProviderIcon, delegateWorkItem, workItemNumber } from "../WorkItems";
import { RunList, RunTotals, useItemRuns } from "./WorkItemRuns";
import { WorkItemKind } from "./WorkItemKind";
import { StateMenu } from "./WorkItemState";
import { defineControl } from "@/lib/control-actions";

const backAction = defineControl("workItemDetail.back", "workItems.back");
const closeDetailAction = defineControl("workItemDetail.closeDetail", "workItems.closeDetail");
const delegateAction = defineControl("workItemDetail.delegate", "workItems.delegate");
const openInBrowserAction = defineControl("workItemDetail.openInBrowser", "workItems.openInBrowser");
const pullAction = defineControl("workItemDetail.pull", "workItems.pull");
const relativeAction = defineControl("workItemDetail.relative", "contextMenu.actions");


const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

function open(url: string, message: string) {
  openExternal(url).catch((e: Error) => toast.error(message, { description: e.message }));
}

/** O item aberto; `beside` quando divide a janela com a lista, em vez de tomar o lugar dela. */
export function WorkItemDetail({ projectId, provider, source, id, beside, onBack, onOpenItem }: {
  projectId: string;
  provider: IntegrationProvider;
  source: ItemSource | undefined;
  id: string;
  beside: boolean;
  onBack: () => void;
  onOpenItem: (id: string) => void;
}) {
  const { t } = useTranslation();
  const item = useQuery(workItemQuery(projectId, provider, id));
  const data = item.data;
  // Abrir o item apaga o ponto de novo dele.
  const watch = useWorkWatch();
  const unseen = unseenItems(watch.data, provider).has(id);
  const { mutate: markSeen } = useMarkWorkItemSeen();
  useEffect(() => {
    if (unseen) markSeen({ provider, id });
  }, [unseen, provider, id, markSeen]);
  const runs = useItemRuns(projectId, source, id);
  const { summary } = runs;
  const images = { projectId, provider, id };
  return (
    <article aria-label={data ? `${workItemNumber(data)} ${data.title}` : undefined} className="flex flex-col gap-4 p-3">
      {!beside && (
        <div>
          <Button {...backAction.button(onBack)} className={cx(ghost, "gap-1 text-xs")}>
            <ArrowLeftIcon aria-hidden className="size-3.5" /> {t("workItems.back")}
          </Button>
        </div>
      )}
      {beside && (
        // Fica à mão ao rolar, sem gastar uma linha.
        <div className="sticky top-2 z-1 -mb-4 flex h-0 justify-end">
          <Button aria-label={t("workItems.closeDetail")} title={t("workItems.closeDetail")} {...closeDetailAction.button(onBack)} className={cx(ghost, "bg-bg h-7")}>
            <XIcon aria-hidden className="size-4" />
          </Button>
        </div>
      )}
      {item.isError && !data ? (
        <p role="alert" className="text-failed text-sm">{item.error.message}</p>
      ) : !data ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workItems.loading")}</p>
      ) : (
        <>
          <header className={cx("flex flex-col gap-2", beside && "pe-10")}>
            {item.isError && (
              <p role="alert" className="text-failed text-xs">{t("workWatch.staleItem", { error: item.error.message })}</p>
            )}
            <span className="text-muted-fg flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
              <ProviderIcon provider={data.provider} className="size-3.5" />
              <WorkItemKind kind={data.kind} />
              <span className="tabular-nums">{workItemNumber(data)}</span>
              {(data.column ?? data.state) && <span>{[data.column, data.state].filter(Boolean).join(" · ")}</span>}
              {data.assignees.length > 0 && <span>{data.assignees.join(", ")}</span>}
            </span>
            <h3 className="text-base font-semibold">{data.title}</h3>
            {data.labels.length > 0 && (
              <ul aria-label={t("workItems.labels")} className="flex flex-wrap gap-1">
                {data.labels.map((label) => (
                  <li key={label} className="bg-muted rounded-pill px-2 py-px text-xs">{label}</li>
                ))}
              </ul>
            )}
            <div className="flex flex-wrap gap-2">
              <Button className="bg-primary text-primary-fg border-primary h-auto px-2.5 py-1 text-sm" {...delegateAction.button(() => delegateWorkItem(projectId, data))}>
                <SendIcon aria-hidden className="size-3.5" /> {t("workItems.delegate")}
              </Button>
              {data.url && (
                <Button className="h-auto px-2.5 py-1 text-sm" {...openInBrowserAction.button(() => open(data.url, t("workItems.openError")))}>
                  <ExternalLinkIcon aria-hidden className="size-3.5" /> {t("workItems.openInBrowser")}
                </Button>
              )}
              <StateMenu projectId={projectId} provider={provider} item={data} />
            </div>
          </header>

          {data.blocked && (
            <p role="note" className="border-failed text-failed flex items-start gap-2 rounded-md border px-2.5 py-2 text-sm">
              <BanIcon aria-hidden className="mt-0.5 size-4 shrink-0" />
              <span className="min-w-0 break-words">{data.blocked_reason ? t("workItems.blockedReason", { reason: data.blocked_reason }) : t("workItems.blocked")}</span>
            </p>
          )}

          <Facts item={data} />

          <Shortcuts
            sections={[
              { id: "children", icon: ListTreeIcon, title: t("workItems.children"), total: data.children.length },
              { id: "related", icon: LinkIcon, title: t("workItems.related"), total: data.related.length },
              { id: "pulls", icon: GitPullRequestIcon, title: t("workItems.pulls"), total: data.pulls.length },
              { id: "tasks", icon: BotIcon, title: t("workItems.linkedTasks"), total: summary?.count ?? 0 },
              { id: "attachments", icon: PaperclipIcon, title: t("workItems.attachments"), total: data.attachments.length },
              { id: "comments", icon: MessageSquareIcon, title: t("workItems.comments"), total: data.comments.length },
            ]}
          />

          {data.parent && (
            <Section id="parent" icon={CornerLeftUpIcon} title={t("workItems.parent")}>
              <div className={CARD}><RelativeButton provider={provider} relative={data.parent} onOpen={onOpenItem} /></div>
            </Section>
          )}

          {data.body?.trim() ? (
            <WorkItemMarkdown text={data.body} source={images} />
          ) : (
            <p className="text-muted-fg text-sm">{t("workItems.noDescription")}</p>
          )}

          {data.children.length > 0 && (
            <Section id="children" icon={ListTreeIcon} title={t("workItems.children")} count={data.children.length}>
              <ul className={CARD}>
                {data.children.map((child) => (
                  <li key={child.id}><RelativeButton provider={provider} relative={child} onOpen={onOpenItem} /></li>
                ))}
              </ul>
            </Section>
          )}

          {data.related.length > 0 && (
            <Section id="related" icon={LinkIcon} title={t("workItems.related")} count={data.related.length}>
              <ul className={CARD}>
                {data.related.map((item) => (
                  <li key={item.id}><RelativeButton provider={provider} relative={item} onOpen={onOpenItem} /></li>
                ))}
              </ul>
            </Section>
          )}

          {data.pulls.length > 0 && (
            <Section id="pulls" icon={GitPullRequestIcon} title={t("workItems.pulls")} count={data.pulls.length}>
              <ul className={CARD}>
                {data.pulls.map((pull) => (
                  <li key={pull.url ?? pull.number}>
                    <button
                      type="button"
                      {...pullAction.button(() => open(pull.url ?? data.url, t("workItems.openError")))}
                      className={cx(ROW, "hover:bg-muted cursor-pointer")}
                    >
                      <GitPullRequestIcon aria-hidden className="text-completed size-4 shrink-0" />
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="font-medium">{t("workItems.pull", { number: pull.number })}</span>
                        {!pull.url && <span className="text-muted-fg text-xs">{t("workItems.pullNoRepo")}</span>}
                      </span>
                      <ExternalLinkIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
                    </button>
                  </li>
                ))}
              </ul>
            </Section>
          )}

          <Section id="tasks" icon={BotIcon} title={t("workItems.linkedTasks")} count={summary?.count}>
            {runs.failed ? (
              <p role="alert" className="text-failed text-sm">{t("workItems.tasksError")}</p>
            ) : runs.pending ? (
              <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workItems.tasksLoading")}</p>
            ) : summary?.count ? (
              <>
                <RunTotals summary={summary} />
                <RunList tasks={summary.tasks} />
              </>
            ) : (
              <p className="text-muted-fg text-sm">{t("workItems.noTasks")}</p>
            )}
            {!!summary?.mentions.length && (
              <>
                <h5 className="text-muted-fg pt-1 text-xs font-medium">{t("workItems.mentionCount", { count: summary.mentions.length })}</h5>
                <RunList tasks={summary.mentions} />
              </>
            )}
          </Section>

          {data.attachments.length > 0 && (
            <Section id="attachments" icon={PaperclipIcon} title={t("workItems.attachments")} count={data.attachments.length}>
              <ul className={CARD}>
                {data.attachments.map((file) => (
                  <li key={file.url}>
                    <button
                      type="button"
                      title={t("workItems.openInBrowser")}
                      {...openInBrowserAction.button(() => open(file.url, t("workItems.openError")))}
                      className={cx(ROW, "hover:bg-muted cursor-pointer")}
                    >
                      <PaperclipIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                      <span className="min-w-0 flex-1 truncate font-medium">{file.name}</span>
                      {file.size !== null && <span className="text-muted-fg shrink-0 text-xs tabular-nums">{bytes(file.size)}</span>}
                    </button>
                  </li>
                ))}
              </ul>
            </Section>
          )}

          {data.comments.length > 0 && (
            <Section id="comments" icon={MessageSquareIcon} title={t("workItems.comments")} count={data.comments.length}>
              <ol className="flex flex-col gap-3">
                {data.comments.map((comment, i) => (
                  <li key={`${comment.created_at}-${i}`}>
                    <Comment comment={comment}><WorkItemMarkdown text={comment.body} source={images} /></Comment>
                  </li>
                ))}
              </ol>
            </Section>
          )}
        </>
      )}
    </article>
  );
}

/** O que o item tem depois da descrição, que pode ser longa: cada atalho rola até a seção e leva o foco. */
function Shortcuts({ sections }: { sections: { id: SectionId; icon: LucideIcon; title: string; total: number }[] }) {
  const { t } = useTranslation();
  const present = sections.filter((section) => section.total > 0);
  if (present.length === 0) return null;
  return (
    <nav aria-label={t("workItems.sections")} className="flex flex-wrap gap-2">
      {present.map(({ id, icon: Icon, title, total }) => (
        <Button
          key={id}
          className="bg-muted h-auto gap-1.5 px-2.5 py-1 text-xs"
          onClick={(e) => {
            const section = e.currentTarget.closest("article")?.querySelector<HTMLElement>(`[data-section="${id}"]`);
            section?.focus({ preventScroll: true });
            section?.scrollIntoView?.({ block: "start" });
          }}
        >
          <Icon aria-hidden className="text-primary size-3.5" />
          <span>{title}</span>
          <span className="font-semibold tabular-nums">{count(total)}</span>
        </Button>
      ))}
    </nav>
  );
}

/** Prioridade, iteração, datas e quem criou: só o que a fonte informou. */
function Facts({ item }: { item: WorkItem }) {
  const { t } = useTranslation();
  const facts = [
    [t("workItems.priority"), item.priority],
    [t("workItems.iteration"), item.sprint],
    [t("workItems.inStateSince"), item.state_changed_at && dateTime(item.state_changed_at)],
    [t("workItems.dueDate"), item.due_at && localDay(item.due_at)],
    [t("workItems.createdBy"), item.created_by],
    [t("workItems.createdAt"), item.created_at && dateTime(item.created_at)],
  ].filter(([, value]) => value !== null && value !== "");
  if (facts.length === 0) return null;
  return (
    <dl className="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-x-4 gap-y-2">
      {facts.map(([label, value]) => (
        <div key={label} className="min-w-0">
          <dt className="text-muted-fg text-xs">{label}</dt>
          <dd className="text-sm break-words">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Cada comentário é um cartão, com quem escreveu e quando numa faixa própria: o texto pode trazer títulos e linhas. */
function Comment({ comment, children }: { comment: WorkItemComment; children: ReactNode }) {
  const { t } = useTranslation();
  const author = comment.author ?? t("workItems.unknownAuthor");
  const initials = author.split(/\s+/).filter(Boolean).map((word) => [...word][0]!);
  return (
    <article aria-label={t("workItems.commentBy", { author })} className="border-line overflow-hidden rounded-md border">
      <header className="bg-muted border-line flex min-w-0 items-center gap-2 border-b px-2.5 py-1.5">
        <span aria-hidden className="bg-bg border-line rounded-pill grid size-6 shrink-0 place-items-center border text-[0.625rem] font-semibold uppercase">
          {initials[0]}{initials.length > 1 && initials.at(-1)}
        </span>
        <span className="min-w-0 flex-1 truncate text-sm font-semibold">{author}</span>
        {comment.created_at && (
          <time dateTime={comment.created_at} className="text-muted-fg shrink-0 text-xs tabular-nums">{dateTime(comment.created_at)}</time>
        )}
      </header>
      <div className="px-2.5 py-2">{children}</div>
    </article>
  );
}

/** Seção do detalhe: título forte com ícone e contagem, separada do texto que vem antes. */
function Section({ id, icon: Icon, title, count: total, children }: {
  id: SectionId;
  icon: LucideIcon;
  title: string;
  count?: number;
  children: ReactNode;
}) {
  return (
    <section aria-label={title} data-section={id} tabIndex={-1} className="border-line flex scroll-mt-2 flex-col gap-2 border-t pt-4 outline-none">
      <h4 className="flex items-center gap-2 text-sm font-semibold">
        <Icon aria-hidden className="text-primary size-4 shrink-0" />
        {title}
        {!!total && <span className="bg-muted rounded-pill px-2 py-px text-xs font-medium tabular-nums">{count(total)}</span>}
      </h4>
      {children}
    </section>
  );
}

type SectionId = "parent" | "children" | "related" | "pulls" | "tasks" | "attachments" | "comments";

/** Uma lista em cartão, com uma linha por item. */
const CARD = "border-line divide-line bg-muted/40 flex flex-col divide-y overflow-hidden rounded-md border";
const ROW = "flex w-full min-w-0 items-center gap-2 px-3 py-2 text-start text-sm";

function RelativeButton({ provider, relative, onOpen }: {
  provider: IntegrationProvider;
  relative: WorkItemRelative;
  onOpen: (id: string) => void;
}) {
  return (
    <button type="button" title={relative.title} {...relativeAction.button(() => onOpen(relative.id))} className={cx(ROW, "hover:bg-muted cursor-pointer")}>
      <WorkItemKind kind={relative.kind} />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="line-clamp-2 font-medium break-words">{relative.title}</span>
        <span className="text-muted-fg text-xs tabular-nums">{itemNumber(provider, relative.id, relative.kind)}</span>
      </span>
      {relative.state && <span className="border-line rounded-pill shrink-0 border px-2 py-px text-xs">{relative.state}</span>}
      <ChevronRightIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
    </button>
  );
}
