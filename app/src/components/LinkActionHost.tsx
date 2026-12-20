import { Suspense, lazy, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { ApiError, type LinkSummary } from "@/api";
import { useTargetHandler } from "@/lib/action-host";
import { linkOf } from "@/lib/actions/links";
import { linkTitle } from "@/lib/bots";
import { useDeleteLink, useProjects } from "@/lib/daemon";

// O editor carrega só quando alguém pede: fica fora do pedaço principal, como a tela de vínculos.
const LinkDialog = lazy(() => import("@/components/bots/LinkDialog").then((m) => ({ default: m.LinkDialog })));

/** Quem executa as ações de vínculo (`lib/actions/links.ts`), montado uma vez no shell. */
export function LinkActionHost() {
  const [editing, setEditing] = useState<LinkSummary>();
  const [deleting, setDeleting] = useState<LinkSummary>();
  useTargetHandler("link.edit", linkOf, ({ summary }) => setEditing(summary));
  useTargetHandler("link.delete", linkOf, ({ summary }) => setDeleting(summary));
  return <>
    {editing && (
      <Suspense fallback={null}>
        <LinkDialog key={editing.link.id} open editing={editing.link} usedBy={editing.bots.map((b) => b.name)}
          onClose={() => setEditing(undefined)} />
      </Suspense>
    )}
    {deleting && <DeleteLink key={deleting.link.id} summary={deleting} close={() => setDeleting(undefined)} />}
  </>;
}

function DeleteLink({ summary: { link, bots }, close }: { summary: LinkSummary; close: () => void }) {
  const { t } = useTranslation();
  const title = linkTitle(link, useProjects().data);
  const remove = useDeleteLink();
  const [error, setError] = useState<string | null>(null);
  const names = bots.map((b) => b.name).join(", ");
  const usedBy = bots.length > 0 ? t("links.delete.usedBy", { bots: names }) : undefined;
  const confirm = async () => {
    setError(null);
    try {
      await remove.mutateAsync(link.id);
      close();
    } catch (e) {
      setError(e instanceof ApiError && e.code === "link_in_use"
        ? t("links.inUse", { bots: names || e.message, count: Math.max(1, bots.length) })
        : e instanceof Error ? e.message : t("links.deleteError"));
    }
  };
  return (
    <AlertDialog open onOpenChange={(open) => { if (!open) close(); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("links.delete.title", { name: title })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{usedBy ?? t("links.delete.hint")}</AlertDialogDescription>
        {error && <p role="alert" className="text-failed text-sm">{error}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("botLinks.cancel")}</AlertDialogClose>
          {/* Em uso, o agent-vision recusa: o botão fica desligado e a dica diz de quais bots tirar. */}
          <Button className="text-failed" title={usedBy} disabled={remove.isPending || !!usedBy}
            data-agent-confirm={t("links.delete.title", { name: title })} onClick={() => void confirm()}>
            {t("links.delete.confirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
