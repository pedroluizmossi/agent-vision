import { MenuItem } from "@ui-sdk/react/menu";
import { RowMenu } from "@/components/menus/ActionMenu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, CheckIcon, CopyIcon, KeyRoundIcon, PlusIcon, Trash2Icon } from "lucide-react";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import type { ApiToken, CreatedApiToken } from "@/api";
import { runsAgents, scopeLabel, useApiScopes, useApiTokens, useCreateApiToken, useRevokeApiToken } from "@/lib/api-tokens";
import { dateTime } from "@/lib/format";
import { defineControl } from "@/lib/control-actions";

const newAction = defineControl("apiTokensPanel.new", "apiTokens.new");
const revokeConfirmAction = defineControl("apiTokensPanel.revokeConfirm", "apiTokens.revokeConfirm");
const scopesAction = defineControl("apiTokensPanel.scopes", "apiTokens.scopes");
const revokeAction = defineControl("apiTokensPanel.revoke", "apiTokens.revoke");
const copyAction = defineControl("apiTokensPanel.copy", "contextMenu.actions");


/** O daemon recusa nomes maiores (`POST /api/tokens`). */
const NAME_MAX = 64;

/**
 * Tokens com escopo para sistemas externos: lista, criação (o valor aparece uma vez só) e revogação. As
 * recusas do daemon (nome, escopos, limite de 50 tokens) aparecem com o texto que ele manda.
 */
export function ApiTokensPanel() {
  const { t } = useTranslation();
  const tokens = useApiTokens();
  const revoke = useRevokeApiToken();
  const [creating, setCreating] = useState(false);
  const [revoking, setRevoking] = useState<ApiToken | null>(null);
  const list = tokens.data ?? [];

  const confirmRevoke = async (token: ApiToken) => {
    try {
      await revoke.mutateAsync(token.id);
      toast.success(t("apiTokens.revoked", { name: token.name }));
    } catch {
      // O erro aparece abaixo da lista.
    }
  };

  return (
    <section aria-labelledby="api-tokens-title" className="flex flex-col gap-3">
      <div className="flex items-start justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <h3 id="api-tokens-title" className="text-sm font-medium">{t("apiTokens.title")}</h3>
          <p className="text-muted-fg text-sm">{t("apiTokens.description")}</p>
        </div>
        <Button
          {...newAction.button(() => {
            revoke.reset();
            setCreating(true);
          })}
          className="bg-primary text-primary-fg border-primary shrink-0"
        >
          <PlusIcon aria-hidden /> {t("apiTokens.new")}
        </Button>
      </div>

      {tokens.isError ? (
        <p role="alert" className="text-failed text-sm">{tokens.error.message || t("apiTokens.loadError")}</p>
      ) : tokens.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("apiTokens.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("apiTokens.empty")}</p>
      ) : (
        <ul className="flex flex-col gap-2" aria-label={t("apiTokens.list")}>
          {list.map((token) => (
            <TokenRow key={token.id} token={token} onRevoke={() => setRevoking(token)} />
          ))}
        </ul>
      )}
      {revoke.isError && (
        <p role="alert" className="text-failed text-sm">
          {t("projects.errorWithDetail", { message: t("apiTokens.revokeError"), detail: revoke.error.message })}
        </p>
      )}

      <CreateTokenDialog open={creating} onClose={() => setCreating(false)} />

      <AlertDialog open={revoking !== null} onOpenChange={(next) => !next && setRevoking(null)}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <div className="space-y-1">
            <AlertDialogTitle className="text-lg font-semibold">
              {t("apiTokens.revokeTitle", { name: revoking?.name ?? "" })}
            </AlertDialogTitle>
            <AlertDialogDescription className="text-muted-fg text-sm">{t("apiTokens.revokeDescription")}</AlertDialogDescription>
          </div>
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
            <AlertDialogClose
              value="confirm"
              className="text-failed"
              {...revokeConfirmAction.button(() => {
                if (revoking) void confirmRevoke(revoking);
              })}
            >
              {t("apiTokens.revokeConfirm")}
            </AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}

function TokenRow({ token, onRevoke }: { token: ApiToken; onRevoke: () => void }) {
  const { t } = useTranslation();
  const known = useApiScopes().data;
  const [details, setDetails] = useState(false);
  const revokeActionProps = revokeAction.bind(onRevoke);
  return (
    <RowMenu items={<>
      <MenuItem {...scopesAction.item(() => setDetails(!details))}>{t("apiTokens.scopes")}</MenuItem>
      <MenuItem className="text-failed" {...revokeActionProps.item}>{t("apiTokens.revoke")}</MenuItem>
    </>}><li aria-label={token.name} className="border-line flex items-start justify-between gap-3 rounded-lg border p-3">
      <div className="flex min-w-0 flex-col gap-1.5">
        <span className="flex items-center gap-1.5 text-sm font-medium break-all">
          <KeyRoundIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
          {token.name}
        </span>
        <ul className="flex flex-wrap gap-1" aria-label={t("apiTokens.scopes")}>
          {token.scopes.map((scope) => (
            <li
              key={scope}
              title={scopeLabel(t, scope, known)}
              className="border-line bg-muted text-muted-fg rounded-pill border px-2 font-mono text-xs leading-5"
            >
              {details ? scopeLabel(t, scope, known) : scope}
            </li>
          ))}
        </ul>
        <p className="text-muted-fg text-xs tabular-nums">
          {t("apiTokens.createdAt", { date: dateTime(token.created_at) })}
          {" · "}
          {token.last_used_at ? t("apiTokens.lastUsed", { date: dateTime(token.last_used_at) }) : t("apiTokens.neverUsed")}
        </p>
      </div>
      <Button {...revokeActionProps.button} aria-label={t("apiTokens.revokeLabel", { name: token.name })} className="text-failed shrink-0">
        <Trash2Icon aria-hidden /> <span>{t("apiTokens.revoke")}</span>
      </Button>
    </li></RowMenu>
  );
}

/**
 * Formulário de criação e, depois de criar, o valor do token. O valor fica só no estado deste diálogo
 * (a mutação é zerada na hora) e some quando ele fecha.
 */
function CreateTokenDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  const create = useCreateApiToken();
  const known = useApiScopes();
  const all = known.data?.map((s) => s.name) ?? [];
  const [name, setName] = useState("");
  const [scopes, setScopes] = useState<string[]>([]);
  const [created, setCreated] = useState<CreatedApiToken | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const close = () => {
    setName("");
    setScopes([]);
    setCreated(null);
    setError(null);
    setCopied(false);
    create.reset();
    onClose();
  };
  const toggle = (scope: string, on: boolean) =>
    setScopes((current) => (on ? all.filter((s) => s === scope || current.includes(s)) : current.filter((s) => s !== scope)));
  const valid = name.trim().length > 0 && scopes.length > 0;

  const submit = async () => {
    if (!valid || create.isPending) return;
    setError(null);
    try {
      const token = await create.mutateAsync({ name: name.trim(), scopes });
      create.reset();
      setCreated(token);
    } catch (e) {
      setError(e instanceof Error && e.message ? e.message : t("apiTokens.create.error"));
    }
  };
  const copy = () =>
    created &&
    navigator.clipboard.writeText(created.token).then(
      () => setCopied(true),
      (e: unknown) => toast.error(t("task.copyError"), { description: e instanceof Error ? e.message : undefined }),
    );

  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        {created ? (
          <div className="flex flex-col gap-4">
            <div className="space-y-1">
              <DialogTitle className="text-lg font-semibold">{t("apiTokens.created.title", { name: created.name })}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">{t("apiTokens.created.description")}</DialogDescription>
            </div>
            <p role="note" className="border-primary bg-primary/10 flex items-start gap-2 rounded-lg border p-3 text-sm">
              <AlertTriangleIcon aria-hidden className="text-primary mt-0.5 size-4 shrink-0" />
              <span>{t("apiTokens.created.once")}</span>
            </p>
            <div className="flex items-center gap-2">
              <code aria-label={t("apiTokens.created.value")} className="bg-muted min-w-0 flex-1 rounded-sm px-2 py-1.5 font-mono text-xs break-all select-all">
                {created.token}
              </code>
              <Button {...copyAction.button(() => void copy())} className="shrink-0">
                {copied ? <CheckIcon aria-hidden /> : <CopyIcon aria-hidden />}
                <span>{t(copied ? "apiTokens.created.copied" : "apiTokens.created.copy")}</span>
              </Button>
            </div>
            <div className="flex justify-end">
              <DialogClose className="bg-primary text-primary-fg border-primary">{t("apiTokens.created.done")}</DialogClose>
            </div>
          </div>
        ) : (
          <form
            className="flex flex-col gap-4"
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
          >
            <div className="space-y-1">
              <DialogTitle className="text-lg font-semibold">{t("apiTokens.create.title")}</DialogTitle>
              <DialogDescription className="text-muted-fg text-sm">{t("apiTokens.create.description")}</DialogDescription>
            </div>
            <Field>
              <FieldLabel>{t("apiTokens.create.name")}</FieldLabel>
              <Input
                value={name}
                maxLength={NAME_MAX}
                placeholder={t("apiTokens.create.namePlaceholder")}
                onChange={(e) => {
                  setName(e.currentTarget.value);
                  setError(null);
                }}
              />
              <FieldDescription>{t("apiTokens.create.nameHint", { max: NAME_MAX })}</FieldDescription>
            </Field>
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1 text-sm">{t("apiTokens.scopes")}</legend>
              {known.isPending && <p role="status" className="av-shimmer text-muted-fg text-xs">{t("apiTokens.create.scopesLoading")}</p>}
              {known.isError && <p role="alert" className="text-failed text-xs">{known.error.message}</p>}
              {all.map((scope) => (
                <label key={scope} className="flex items-start gap-2 text-sm">
                  <Checkbox
                    checked={scopes.includes(scope)}
                    onCheckedChange={(v) => {
                      toggle(scope, v === true);
                      setError(null);
                    }}
                    className="mt-0.5"
                  >
                    <CheckboxIndicator>
                      <CheckIcon aria-hidden="true" />
                    </CheckboxIndicator>
                  </Checkbox>
                  <span className="flex min-w-0 flex-col">
                    <code className="font-mono text-xs">{scope}</code>
                    <span className="text-muted-fg text-xs">{scopeLabel(t, scope, known.data)}</span>
                    {runsAgents(scope) && (
                      <span className="text-failed mt-0.5 flex items-start gap-1 text-xs">
                        <AlertTriangleIcon aria-hidden className="mt-0.5 size-3 shrink-0" />
                        {t("apiTokens.create.runsAgents")}
                      </span>
                    )}
                  </span>
                </label>
              ))}
              <p className="text-muted-fg text-xs">{t("apiTokens.create.scopesHint")}</p>
            </fieldset>
            {error && <p role="alert" className="text-failed text-sm">{error}</p>}
            <div className="flex justify-end gap-2">
              <DialogClose>{t("projects.cancel")}</DialogClose>
              <Button type="submit" disabled={!valid || create.isPending} className="bg-primary text-primary-fg border-primary">
                {t("apiTokens.create.submit")}
              </Button>
            </div>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
