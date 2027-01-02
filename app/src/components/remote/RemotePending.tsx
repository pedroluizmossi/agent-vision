import { useTranslation } from "react-i18next";
import { RotateCcwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { ApiError, type PendingAction, type RemoteTask } from "@/api";
import { useDropRemoteAction, useRemoteAction } from "@/lib/daemon";
import { remoteBlock } from "@/lib/remote-tasks";

const iconButton = "text-muted-fg h-auto shrink-0 border-transparent bg-transparent p-0.5 shadow-none";

/** O que foi pedido daqui e a máquina ainda não confirmou: o que espera se retira, e o que ela recusou se dispensa ou se repete. */
export function RemotePending({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  const drop = useDropRemoteAction(remote.id);
  const act = useRemoteAction(remote.id);
  if (!remote.pending.length) return null;
  const busy = drop.isPending || act.isPending;
  const failed = (e: Error) => toast.error(t("remote.pending.error"), { description: e.message });
  const again = async (item: PendingAction) => {
    try {
      // A nova primeiro: se ela não sair, a recusada continua à vista.
      await act.mutateAsync(item.action);
      await drop.mutateAsync(item.id);
    } catch (e) {
      // Cancelar e apagar: o daemon já pôs a tentativa nova no lugar da recusada.
      if (e instanceof ApiError && e.code === "action_not_found") return;
      failed(e as Error);
    }
  };
  const refused = remote.pending.filter((item) => item.error).length;
  const waiting = remote.pending.length - refused;
  const title = [
    waiting > 0 && t("remote.pending.title", { count: waiting, machine: remote.machine_name }),
    refused > 0 && t("remote.pending.refusedTitle", { count: refused }),
  ].filter(Boolean).join(" · ");
  return (
    <section aria-label={title} className="flex flex-col gap-1.5">
      <h3 className="text-muted-fg text-xs font-medium">{title}</h3>
      <ul className="flex max-h-44 flex-col gap-1 overflow-y-auto overscroll-y-contain">
        {remote.pending.map((item) => {
          const { action } = item;
          const text = action.type === "message" ? action.text
            : action.type === "answer" ? t("remote.pending.answer", { number: action.number, text: action.text ?? action.option ?? "" })
            : t(`remote.pending.${action.type}`);
          const blocked = item.error ? remoteBlock(remote, action.type) : null;
          const why = blocked && t(blocked, { machine: remote.machine_name });
          return (
            <li key={item.id} className="bg-muted flex items-start gap-2 rounded-md px-3 py-1.5 text-sm">
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate" title={text}>{text}</span>
                {item.error && <span role="alert" className="text-failed text-xs break-words">{t("remote.pending.refused", { error: item.error })}</span>}
                {why && <span className="text-muted-fg text-xs">{why}</span>}
              </span>
              {item.error && (
                <Button className={iconButton} aria-label={t("remote.pending.retry")} title={why ?? t("remote.pending.retry")} disabled={busy || !!why} onClick={() => void again(item)}>
                  <RotateCcwIcon aria-hidden className="size-3.5" />
                </Button>
              )}
              {(item.error || !remote.detached) && (
                <Button className={iconButton} disabled={busy} onClick={() => drop.mutate(item.id, { onError: failed })}
                  aria-label={t(item.error ? "remote.pending.dismiss" : "remote.pending.withdraw")} title={t(item.error ? "remote.pending.dismiss" : "remote.pending.withdraw")}>
                  <XIcon aria-hidden className="size-3.5" />
                </Button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
