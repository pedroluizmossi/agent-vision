import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, HistoryIcon, KeyRoundIcon, PencilIcon, PlusIcon, ShieldCheckIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import type { VaultEntry } from "@/api";
import { cx } from "@/lib/cx";
import { useDeleteVaultSecret, useSetVaultSecret, useVault, useVaultHistory } from "@/lib/daemon/vault";
import { count, dateTime } from "@/lib/format";
import { missingSecrets, validVaultName, vaultUseLabel } from "@/lib/vault";

export function VaultPanel() {
  const { t } = useTranslation();
  const vault = useVault();
  // `undefined`: fechado; `null`: segredo novo; um nome: trocar o valor dele.
  const [editing, setEditing] = useState<string | null | undefined>(undefined);
  const [deleting, setDeleting] = useState<VaultEntry | null>(null);
  const [history, setHistory] = useState<string | null>(null);
  const list = vault.data?.secrets ?? [];
  const missing = missingSecrets(list);
  const first = missing[0];

  return (
    <section aria-labelledby="vault-title" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id="vault-title" className="text-sm font-medium">{t("vault.title")}</h3>
          <p className="text-muted-fg text-sm">{t("vault.description")}</p>
          {vault.data && list.length > 0 && (
            <p className="text-muted-fg text-xs tabular-nums" data-testid="vault-summary">
              {t("vault.summary", { count: list.length, n: count(list.length) })}
              {missing.length > 0 && <> · <span className="text-failed">{t("vault.summaryMissing", { count: missing.length, n: count(missing.length) })}</span></>}
            </p>
          )}
        </div>
        <Button disabled={vault.data?.keyring === false} onClick={() => setEditing(null)} className="bg-primary text-primary-fg border-primary shrink-0">
          <PlusIcon aria-hidden className="size-4" /> {t("vault.new")}
        </Button>
      </div>

      {vault.data && !vault.data.keyring && (
        <p role="note" className="border-line bg-muted flex items-start gap-2 rounded-lg border p-3 text-sm">
          <AlertTriangleIcon aria-hidden className="text-failed mt-0.5 size-4 shrink-0" />
          <span>{t("vault.noKeyring")}</span>
        </p>
      )}

      {first && (
        <div role="alert" className="border-failed/40 bg-failed/5 flex flex-wrap items-start gap-2 rounded-lg border p-3 text-sm">
          <AlertTriangleIcon aria-hidden className="text-failed mt-0.5 size-4 shrink-0" />
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            <strong className="font-medium">{t("vault.alert.title", { name: first.name })}</strong>
            <span className="text-muted-fg">
              {t("vault.alert.text", { use: vaultUseLabel(t, first.used_by[0]) })}
              {missing.length > 1 && ` ${t("vault.alert.more", { count: missing.length - 1, n: count(missing.length - 1) })}`}
            </span>
          </div>
          {vault.data?.keyring !== false && (
            <Button onClick={() => setEditing(first.name)} aria-label={t("vault.alert.setLabel", { name: first.name })}>
              {t("vault.alert.set")}
            </Button>
          )}
        </div>
      )}

      {vault.isRefetchError && <p role="alert" className="text-failed text-sm">{vault.error.message}</p>}
      {vault.isLoadingError ? (
        <p role="alert" className="text-failed text-sm">{vault.error.message}</p>
      ) : vault.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("vault.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("vault.empty")}</p>
      ) : (
        <ul aria-label={t("vault.list")} className="flex flex-col gap-2">
          {list.map((entry) => (
            <VaultRow
              key={entry.name}
              entry={entry}
              keyring={vault.data?.keyring ?? true}
              onEdit={() => setEditing(entry.name)}
              onDelete={() => setDeleting(entry)}
              onHistory={() => setHistory(entry.name)}
            />
          ))}
        </ul>
      )}

      <p className="text-muted-fg flex items-start gap-1.5 text-xs">
        <ShieldCheckIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
        <span>{t("vault.footnote")}</span>
      </p>

      <SecretDialog name={editing} onClose={() => setEditing(undefined)} />
      <DeleteSecretDialog entry={deleting} onClose={() => setDeleting(null)} />
      <HistoryDialog name={history} onClose={() => setHistory(null)} />
    </section>
  );
}

function VaultRow({ entry, keyring, onEdit, onDelete, onHistory }: {
  entry: VaultEntry;
  keyring: boolean;
  onEdit: () => void;
  onDelete: () => void;
  onHistory: () => void;
}) {
  const { t } = useTranslation();
  const missing = !entry.defined && (!entry.state || entry.state === "missing") && entry.used_by.length > 0;
  const state = entry.state === "locked" ? t("vault.locked") : entry.state === "unavailable" ? t("vault.unavailable") : entry.defined ? t("vault.defined") : missing ? t("vault.missing") : t("vault.notDefined");
  const edit = t(entry.defined ? "vault.changeLabel" : "vault.setLabel", { name: entry.name });
  const remove = t("vault.deleteLabel", { name: entry.name });
  const historyLabel = t("vault.history.label", { name: entry.name });
  // Um nome só citado (sem registro e sem valor) não tem o que apagar.
  const removable = entry.created_at !== null || entry.defined;
  return (
    <li aria-label={entry.name} className="border-line flex flex-col gap-1.5 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <KeyRoundIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
        <span className="font-mono text-sm font-medium break-all">{entry.name}</span>
        <span className={cx("rounded-pill px-2 py-0.5 text-xs", missing ? "bg-failed/10 text-failed" : "bg-muted")}>{state}</span>
        <span className="ml-auto flex items-center gap-1">
          <Button onClick={onHistory} aria-label={historyLabel} title={historyLabel}>
            <HistoryIcon aria-hidden className="size-4" />
          </Button>
          <Button disabled={!keyring} onClick={onEdit} aria-label={edit} title={edit}>
            <PencilIcon aria-hidden className="size-4" />
          </Button>
          {removable && (
            <Button disabled={!keyring} onClick={onDelete} aria-label={remove} title={remove} className="text-failed">
              <Trash2Icon aria-hidden className="size-4" />
            </Button>
          )}
        </span>
      </div>
      <p className="text-muted-fg text-xs">
        {entry.used_by.length > 0
          ? t("vault.usedBy", { list: entry.used_by.map((use) => vaultUseLabel(t, use)).join(", ") })
          : t("vault.unused")}
        {entry.created_at && <> · <span className="tabular-nums">{t("vault.createdAt", { date: dateTime(entry.created_at) })}</span></>}
        {entry.changed_at && <> · <span className="tabular-nums">{t("vault.changedAt", { date: dateTime(entry.changed_at) })}</span></>}
      </p>
      {entry.used_by.some((u) => u.kind === "service") && <p className="text-muted-fg text-xs">{t("vault.restart")}</p>}
    </li>
  );
}

export function SecretDialog({ name, onClose, onSaved }: { onSaved?: (name: string) => void; name: string | null | undefined; onClose: () => void }) {
  const { t } = useTranslation();
  const save = useSetVaultSecret();
  const vault = useVault(name !== undefined);
  const [newName, setNewName] = useState("");
  const [value, setValue] = useState("");
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<string | null>(null);
  const target = name ?? newName.trim();
  const nameOk = target !== "" && validVaultName(target);
  const valid = nameOk && value.trim() !== "" && confirm === target;
  const uses = vault.data?.secrets.find((s) => s.name === target)?.used_by ?? [];

  const close = () => {
    setNewName("");
    setValue("");
    setConfirm("");
    setError(null);
    save.reset();
    onClose();
  };
  const submit = async () => {
    if (!valid || save.isPending) return;
    setError(null);
    try {
      await save.mutateAsync({ name: target, value, confirmName: confirm });
      onSaved?.(target);
      toast.success(t("vault.saved", { name: target }));
      close();
    } catch (e) {
      // A mutação não guarda o valor depois de terminar.
      save.reset();
      setError(e instanceof Error && e.message ? e.message : t("vault.dialog.error"));
    }
  };

  return (
    <Dialog open={name !== undefined} onOpenChange={(next) => !next && close()}>
      <DialogBackdrop />
      <DialogContent className="modal-sm max-h-[calc(100dvh-2rem)] overflow-y-auto">
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            e.stopPropagation();
            void submit();
          }}
        >
          <div className="space-y-1">
            <DialogTitle className="text-lg font-semibold">
              {name ? t("vault.dialog.editTitle", { name }) : t("vault.dialog.newTitle")}
            </DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("vault.dialog.description")}</DialogDescription>
          </div>
          {name === null && (
            <Field>
              <FieldLabel>{t("vault.dialog.name")}</FieldLabel>
              <Input value={newName} onChange={(e) => setNewName(e.currentTarget.value)} placeholder="jira_token" autoComplete="off" spellCheck={false} className="font-mono" />
              <FieldDescription className={cx(newName.trim() !== "" && !nameOk && "text-failed")}>
                {newName.trim() !== "" && !nameOk ? t("vault.dialog.nameInvalid") : t("vault.dialog.nameHint")}
              </FieldDescription>
            </Field>
          )}
          {uses.length > 0 && (
            <div className="flex flex-col gap-1 text-sm">
              <p className="text-muted-fg">{t("vault.dialog.uses")}</p>
              <ul aria-label={t("vault.dialog.uses")} className="list-disc pl-5">
                {uses.map((use) => <li key={`${use.kind}:${use.name}`}>{vaultUseLabel(t, use)}</li>)}
              </ul>
            </div>
          )}
          <Field>
            <FieldLabel>{t("vault.dialog.value")}</FieldLabel>
            <Input type="password" value={value} onChange={(e) => setValue(e.currentTarget.value)} autoComplete="new-password" spellCheck={false} />
          </Field>
          <Field>
            <FieldLabel>{t("vault.dialog.confirm")}</FieldLabel>
            <Input value={confirm} onChange={(e) => setConfirm(e.currentTarget.value)} autoComplete="off" spellCheck={false} className="font-mono" />
            <FieldDescription>{t("vault.dialog.confirmHint", { name: target || "…" })}</FieldDescription>
          </Field>
          {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
          <div className="flex justify-end gap-2">
            <DialogClose type="button">{t("vault.dialog.cancel")}</DialogClose>
            <Button type="submit" disabled={!valid || save.isPending} className="bg-primary text-primary-fg border-primary">
              {t("vault.dialog.save")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Apaga o segredo depois de mostrar quem fica sem credencial. */
function DeleteSecretDialog({ entry, onClose }: { entry: VaultEntry | null; onClose: () => void }) {
  const { t } = useTranslation();
  const remove = useDeleteVaultSecret();
  const [error, setError] = useState<string | null>(null);
  const close = () => {
    setError(null);
    remove.reset();
    onClose();
  };
  const confirm = async () => {
    if (!entry || remove.isPending) return;
    setError(null);
    try {
      await remove.mutateAsync(entry.name);
      toast.success(t("vault.deleted", { name: entry.name }));
      close();
    } catch (e) {
      setError(e instanceof Error && e.message ? e.message : t("vault.delete.error"));
    }
  };

  return (
    <Dialog open={entry !== null} onOpenChange={(next) => !next && close()}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        {entry && (
          <div className="flex flex-col gap-4">
            <div className="space-y-1">
              <DialogTitle className="text-lg font-semibold">{t("vault.delete.title", { name: entry.name })}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">{t("vault.delete.description")}</DialogDescription>
            </div>
            {entry.used_by.length > 0 ? (
              <div className="flex flex-col gap-1 text-sm">
                <p>{t("vault.delete.uses")}</p>
                <ul aria-label={t("vault.delete.uses")} className="list-disc pl-5">
                  {entry.used_by.map((use) => (
                    <li key={`${use.kind}:${use.name}`}>{vaultUseLabel(t, use)}</li>
                  ))}
                </ul>
              </div>
            ) : (
              <p className="text-muted-fg text-sm">{t("vault.delete.noUses")}</p>
            )}
            {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
            <div className="flex justify-end gap-2">
              <DialogClose>{t("vault.dialog.cancel")}</DialogClose>
              <Button onClick={() => void confirm()} disabled={remove.isPending} className="bg-failed text-white border-failed">
                {t("vault.delete.confirm")}
              </Button>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}

/** O histórico de um nome: definido, trocado ou apagado, e quando. Nunca o valor. */
function HistoryDialog({ name, onClose }: { name: string | null; onClose: () => void }) {
  const { t } = useTranslation();
  const history = useVaultHistory(name);
  return (
    <Dialog open={name !== null} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-sm max-h-[calc(100dvh-2rem)] overflow-y-auto">
        {name && (
          <div className="flex flex-col gap-4">
            <div className="space-y-1">
              <DialogTitle className="text-lg font-semibold">{t("vault.history.title", { name })}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">{t("vault.history.description")}</DialogDescription>
            </div>
            {history.isError ? (
              <p role="alert" className="text-failed text-sm">{history.error.message}</p>
            ) : !history.data ? (
              <p role="status" className="av-shimmer text-muted-fg text-sm">{t("vault.loading")}</p>
            ) : history.data.length === 0 ? (
              <p className="text-muted-fg text-sm">{t("vault.history.empty")}</p>
            ) : (
              <ol aria-label={t("vault.history.list")} className="flex flex-col gap-1 text-sm">
                {history.data.map((event, index) => (
                  <li key={`${event.at}:${index}`} className="flex items-baseline justify-between gap-3">
                    <span className={cx(event.action === "deleted" && "text-failed")}>{t(`vault.history.${event.action}`)}</span>
                    <span className="text-muted-fg text-xs tabular-nums">{dateTime(event.at)}</span>
                  </li>
                ))}
              </ol>
            )}
            <div className="flex justify-end">
              <DialogClose>{t("vault.history.close")}</DialogClose>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
