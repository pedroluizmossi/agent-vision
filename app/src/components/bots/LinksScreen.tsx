import { RowMenu } from "@/components/menus/ActionMenu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ArrowRightIcon, PencilIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { BotLink, LinkSummary } from "@/api";
import { ActionButton, ActionMenuItem } from "@/components/ActionButton";
import { BotsArea, PRIMARY } from "@/components/bots/BotsArea";
import { LinkDialog } from "@/components/bots/LinkDialog";
import { ProjectIcon } from "@/components/ProjectIcon";
import { linkSentences, linkTitle } from "@/lib/bots";
import { useLinks, useProjects } from "@/lib/daemon";
import { linkInputOf, projectName } from "@/lib/bot-links";

/** `#/links`: os vínculos entre projetos, cada um com o que permite em frases e os bots que o usam. */
export function LinksScreen() {
  const { t } = useTranslation();
  const links = useLinks();
  // Criar é o formulário daqui; editar e apagar são ações do vínculo (`LinkActionHost`).
  const [creating, setCreating] = useState(false);
  const list = links.data ?? [];
  return (
    <BotsArea
      title={t("links.screen.title")}
      subtitle={t("links.screen.subtitle")}
      actions={(
        <Button onClick={() => setCreating(true)} className={PRIMARY}>
          <PlusIcon aria-hidden className="size-4" /> <span>{t("links.action.new")}</span>
        </Button>
      )}
    >
      {links.isLoadingError ? (
        <p role="alert" className="text-failed text-sm">{links.error.message}</p>
      ) : links.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("botLinks.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("links.screen.empty")}</p>
      ) : (
        <ul aria-label={t("links.screen.list")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(24rem,1fr))]">
          {list.map((summary) => <LinkCard key={summary.link.id} summary={summary} />)}
        </ul>
      )}
      <LinkDialog open={creating} editing={null} onClose={() => setCreating(false)} />
    </BotsArea>
  );
}

function LinkCard({ summary }: { summary: LinkSummary }) {
  const { t } = useTranslation();
  const projects = useProjects().data;
  const { link, bots } = summary;
  const title = linkTitle(link, projects);
  const target = { kind: "link" as const, summary };
  const edit = t("links.action.edit", { name: title });
  const remove = t("links.action.delete", { name: title });
  return (
    <RowMenu items={<>
      <ActionMenuItem id="link.edit" target={target}>{edit}</ActionMenuItem>
      <ActionMenuItem id="link.delete" target={target}>{remove}</ActionMenuItem>
    </>}><li aria-label={title} className="border-line flex flex-col gap-2 rounded-lg border p-4">
      <div className="flex items-start gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="truncate text-sm font-semibold" title={title}>{title}</span>
          <LinkEnds link={link} />
        </div>
        <ActionButton id="link.edit" target={target} aria-label={edit} hint={edit}>
          <PencilIcon aria-hidden className="size-4" />
        </ActionButton>
        <ActionButton id="link.delete" target={target} aria-label={remove} hint={remove}>
          <Trash2Icon aria-hidden className="size-4" />
        </ActionButton>
      </div>
      <ul className="text-muted-fg list-disc ps-5 text-xs">
        {linkSentences(t, linkInputOf(link), projects).map((sentence) => <li key={sentence}>{sentence}</li>)}
      </ul>
      <p className="text-xs">
        {bots.length === 0 ? (
          <span className="text-muted-fg">{t("links.card.unused")}</span>
        ) : (
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span className="text-muted-fg">{t("links.card.usedBy")}</span>
            {bots.map((bot) => (
              <Link key={bot.id} to="/bots/$botId" params={{ botId: bot.id }} className="hover:text-primary font-medium">{bot.name}</Link>
            ))}
          </span>
        )}
      </p>
    </li></RowMenu>
  );
}

/** "api → docs (portal)", com o ícone de cada projeto. */
export function LinkEnds({ link }: { link: Pick<BotLink, "from_project" | "to_project" | "role"> }) {
  const projects = useProjects().data;
  const from = projectName(projects, link.from_project);
  const to = projectName(projects, link.to_project);
  return (
    <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-1.5 text-xs">
      <ProjectIcon name={from} className="size-3.5" /> <span className="truncate">{from}</span>
      <ArrowRightIcon aria-hidden className="size-3.5" />
      <ProjectIcon name={to} className="size-3.5" /> <span className="truncate">{to}</span>
      {link.role && <span className="border-line rounded-pill border px-1.5 leading-5">{link.role}</span>}
    </span>
  );
}
