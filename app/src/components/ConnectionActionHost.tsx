import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import type { Connection } from "@/api";
import { ConnectionDialog } from "@/components/settings/ConnectionDialog";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { connectionOf } from "@/lib/actions/connections";
import { useConnectionRefs, useDeleteConnection, useSaveConnection } from "@/lib/connections";

/** Quem executa as ações de conexão (`lib/actions/connections.ts`), montado uma vez no shell. */
export function ConnectionActionHost() {
  const { t } = useTranslation();
  const save = useSaveConnection();
  const { busy, track } = useBusyKeys();
  const [editing, setEditing] = useState<Connection>();
  const [deleting, setDeleting] = useState<Connection>();

  useTargetHandler("connection.toggle", connectionOf, ({ connection: c }) =>
    track(`save:${c.name}`, () => save.mutateAsync({ previous: c.name, input: { ...c, enabled: !c.enabled } }))
      .catch((e: Error) => void toast.error(t("connections.saveError"), { description: e.message })),
  ({ connection }) => !busy.has(`save:${connection.name}`));
  useTargetHandler("connection.edit", connectionOf, ({ connection }) => setEditing(connection));
  useTargetHandler("connection.delete", connectionOf, ({ connection }) => setDeleting(connection));

  return <>
    {editing && <ConnectionDialog key={editing.name} open editing={editing} onClose={() => setEditing(undefined)} />}
    {deleting && <DeleteConnection key={deleting.name} connection={deleting} close={() => setDeleting(undefined)} />}
  </>;
}

function DeleteConnection({ connection, close }: { connection: Connection; close: () => void }) {
  const { t } = useTranslation();
  const remove = useDeleteConnection();
  const refs = useConnectionRefs(connection.name);
  const usedBy = [...refs.presets, ...refs.projects, ...refs.workspaces];
  const title = t("connections.deleteTitle", { name: connection.name });
  return (
    <AlertDialog open onOpenChange={(open) => { if (!open) close(); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{title}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          {usedBy.length > 0 ? t("skills.deleteRefs", { names: usedBy.join(", ") }) : t("connections.deleteHint")}
        </AlertDialogDescription>
        {remove.error && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("connections.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={title}
            onClick={() => void remove.mutateAsync(connection.name).then(close, () => undefined)}>
            {t("connections.confirmDelete")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
