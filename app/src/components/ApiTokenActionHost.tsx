import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { toast } from "@ui-sdk/react/toast";
import type { ApiToken } from "@/api";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { apiTokenOf } from "@/lib/actions/api-tokens";
import { useRevokeApiToken } from "@/lib/api-tokens";

/** Quem executa as ações de token (`lib/actions/api-tokens.ts`), montado uma vez no shell, com a confirmação. */
export function ApiTokenActionHost() {
  const { t } = useTranslation();
  const revoke = useRevokeApiToken();
  const { busy, track } = useBusyKeys();
  const [revoking, setRevoking] = useState<ApiToken>();
  useTargetHandler("apiToken.revoke", apiTokenOf, ({ token }) => setRevoking(token), ({ token }) => !busy.has(token.id));

  const confirm = (token: ApiToken) => track(token.id, () => revoke.mutateAsync(token.id)).then(
    () => void toast.success(t("apiTokens.revoked", { name: token.name })),
    (e: Error) => void toast.error(t("apiTokens.revokeError"), { description: e.message }),
  );

  return revoking && (
    <AlertDialog open onOpenChange={(open) => { if (!open) setRevoking(undefined); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <div className="space-y-1">
          <AlertDialogTitle className="text-lg font-semibold">{t("apiTokens.revokeTitle", { name: revoking.name })}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t("apiTokens.revokeDescription")}</AlertDialogDescription>
        </div>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed" data-agent-confirm={t("apiTokens.revokeTitle", { name: revoking.name })}
            onClick={() => void confirm(revoking)}>
            {t("apiTokens.revokeConfirm")}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
