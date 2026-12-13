import { MenuItem } from "@ui-sdk/react/menu";
import { RowMenu } from "@/components/menus/ActionMenu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ArrowRightIcon, PencilIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { ApiError, type BotLink, type LinkSummary } from "@/api";
import { BotsArea, PRIMARY } from "@/components/bots/BotsArea";
import { LinkDialog } from "@/components/bots/LinkDialog";
import { ProjectIcon } from "@/components/ProjectIcon";
import { linkSentences, linkTitle } from "@/lib/bots";
import { useDeleteLink, useLinks, useProjects } from "@/lib/daemon";
import { linkInputOf, projectName } from "@/lib/docbot";
import { defineControl } from "@/lib/control-actions";

const newAction = defineControl("linksScreen.new", "links.action.new");
const editAction = defineControl("linksScreen.edit", "links.action.edit");
const deleteAction = defineControl("linksScreen.delete", "links.action.delete");
const confirmAction = defineControl("linksScreen.confirm", "links.delete.confirm");


/** `#/links`: os vínculos entre projetos, cada um com o que permite em frases e os bots que o usam. */
export function LinksScreen() {
  const { t } = useTranslation();
  const links = useLinks();
  const [editing, setEditing] = useState<LinkSummary | null>(null);
  const [creating, setCreating] = useState(false);
  const list = links.data ?? [];
  return (
    <BotsArea
      title={t("links.screen.title")}
      subtitle={t("links.screen.subtitle")}
      actions={(
        <Button {...newAction.button(() => setCreating(true))} className={PRIMARY}>
          <PlusIcon aria-hidden className="size-4" /> <span>{t("links.action.new")}</span>
        </Button>
      )}
    >
      {links.isError ? (
        <p role="alert" className="text-failed text-sm">{links.error.message}</p>
      ) : links.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("links.screen.empty")}</p>
      ) : (
        <ul aria-label={t("links.screen.list")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(24rem,1fr))]">
          {list.map((summary) => <LinkCard key={summary.link.id} summary={summary} onEdit={() => setEditing(summary)} />)}
        </ul>
      )}
      <LinkDialog
        open={creating || editing !== null}
        editing={editing?.link ?? null}
        usedBy={editing?.bots.map((b) => b.name)}
        onClose={() => { setCreating(false); setEditing(null); }}
      />
    </BotsArea>
  );
}

function LinkCard({ summary, onEdit }: { summary: LinkSummary; onEdit: () => void }) {
  const { t } = useTranslation();
  const projects = useProjects().data;
  const { link, bots } = summary;
  const title = linkTitle(link, projects);
  const [deleting, setDeleting] = useState(false);
  const editActionProps = editAction.bind(onEdit);
  return (
    <RowMenu items={<>
      <MenuItem {...editActionProps.item}>{t("links.action.edit", { name: title })}</MenuItem>
      <MenuItem className="text-failed" {...deleteAction.item(() => setDeleting(true))}>{t("links.action.delete", { name: title })}</MenuItem>
    </>}><li aria-label={title} className="border-line flex flex-col gap-2 rounded-lg border p-4">
      <div className="flex items-start gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="truncate text-sm font-semibold" title={title}>{title}</span>
          <LinkEnds link={link} />
        </div>
        <Button aria-label={t("links.action.edit", { name: title })} title={t("links.action.edit", { name: title })} {...editActionProps.button}>
          <PencilIcon aria-hidden className="size-4" />
        </Button>
        <DeleteLink open={deleting} setOpen={setDeleting} link={link} title={title} bots={bots} />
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

function DeleteLink({ open, setOpen, link, title, bots }: { open: boolean; setOpen: (open: boolean) => void; link: BotLink; title: string; bots: LinkSummary["bots"] }) {
  const { t } = useTranslation();
  const remove = useDeleteLink();
  const [error, setError] = useState<string | null>(null);
  const usedBy = bots.length > 0 ? t("links.delete.usedBy", { bots: bots.map((b) => b.name).join(", ") }) : undefined;
  const confirm = async () => {
    setError(null);
    try {
      await remove.mutateAsync(link.id);
      setOpen(false);
    } catch (e) {
      setError(e instanceof ApiError && e.code === "link_in_use"
        ? t("links.inUse", { bots: bots.map((b) => b.name).join(", ") || e.message, count: Math.max(1, bots.length) })
        : e instanceof Error ? e.message : t("links.deleteError"));
    }
  };
  return (
    <AlertDialog open={open} onOpenChange={(next) => { setOpen(next); if (!next) setError(null); }}>
      <AlertDialogTrigger aria-label={t("links.action.delete", { name: title })} title={t("links.action.delete", { name: title })}>
        <Trash2Icon aria-hidden className="size-4" />
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("links.delete.title", { name: title })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          {usedBy ?? t("links.delete.hint")}
        </AlertDialogDescription>
        {error && <p role="alert" className="text-failed text-sm">{error}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("docbot.cancel")}</AlertDialogClose>
          {/* Em uso, o agent-vision recusa: o botão fica desligado e a dica diz de quais bots tirar. */}
          <Button {...confirmAction.button(() => void confirm(), { disabled: remove.isPending || !!usedBy, confirm: t("links.delete.title", { name: title }) })} title={usedBy} className="text-failed">
            {t("links.delete.confirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
