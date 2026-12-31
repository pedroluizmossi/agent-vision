// As faixas do topo sobre o daemon: fora do ar, e na versão anterior depois de o app se atualizar (ADR 0112).
import { useEffect, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import { DAEMON_ADDR } from "@/api";
import { useDaemonPreparing } from "@/components/PreparingNotice";
import { OpenLogsButton } from "@/components/settings/system/SystemLogs";
import { cx } from "@/lib/cx";
import { daemonProcess, interrupted, useDaemonProcess, useOwnDaemon } from "@/lib/daemon";
import { tauri } from "@/lib/tauri";
import { APP_VERSION } from "@/lib/version";

/** Depois de uma queda, quanto espera o daemon voltar sozinho (o systemd o sobe em 1 s) antes de o app o abrir. */
const REOPEN_AFTER_MS = 4000;
const LOAD_POLL_MS = 5000;

const CODE = { addressCode: <code className="font-mono" />, commandCode: <code className="font-mono" /> };

/** Sem conexão com o daemon. No app desktop ele volta sozinho, se era o do app, ou por um clique. */
export function DaemonOffline() {
  const { t } = useTranslation();
  const { phase, asked, error } = useDaemonProcess();
  const reopens = useOwnDaemon() && !asked && phase === "idle" && error === null;
  useEffect(() => {
    if (!reopens) return;
    const timer = setTimeout(daemonProcess.reopen, REOPEN_AFTER_MS);
    return () => clearTimeout(timer);
  }, [reopens]);
  const busy = phase !== "idle";
  const preparing = useDaemonPreparing(busy);

  if (!tauri()) {
    return (
      <p role="status" className="bg-failed/10 border-line border-b px-4 py-2 text-sm">
        <Trans i18nKey="router.daemonUnavailable" values={{ address: DAEMON_ADDR, command: "av daemon" }} components={CODE} />{" "}
        <span className="text-muted-fg">{t("news.appVersion", { version: APP_VERSION })}</span>
      </p>
    );
  }
  return (
    <div className={cx("border-line flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-b px-4 py-1.5 text-sm", busy ? "bg-waiting/10" : "bg-failed/10")}>
      <p role="status" className="min-w-0">
        {preparing ? t("router.preparing")
          : phase === "swapping" ? t("daemon.swapping", { version: APP_VERSION })
          : phase === "opening" ? t("daemon.opening")
          : <Trans i18nKey="daemon.offline" values={{ address: DAEMON_ADDR }} components={CODE} />}
        {error && <span className="text-failed"> {t("daemon.failed", { reason: error })}</span>}
      </p>
      {!busy && (
        <span className="flex items-center gap-1">
          <OpenLogsButton />
          <Button onClick={() => void daemonProcess.open()} className="h-auto px-2 py-1 text-xs">{t("daemon.open")}</Button>
        </span>
      )}
    </div>
  );
}

/** O daemon do app continuou na versão anterior depois de uma atualização: troca sozinho quando não houver o que perder, ou por um clique. */
export function DaemonBehind({ app, daemon }: { app: string; daemon: string }) {
  const { t } = useTranslation();
  const { phase, error } = useDaemonProcess();
  const [asking, setAsking] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const load = useQuery({
    queryKey: ["daemon-load"], queryFn: interrupted, refetchInterval: LOAD_POLL_MS, refetchIntervalInBackground: true, staleTime: 0, retry: false,
  }).data;
  const free = load !== undefined && load.tasks + load.services + load.terminals === 0;
  useEffect(() => {
    if (free) daemonProcess.swapOnce();
  }, [free]);

  // Sem nada rodando a troca já começou, e a faixa só piscaria.
  if (dismissed || !load || (free && !error)) return null;
  return (
    <div role="status" className="bg-waiting/10 border-line flex items-center justify-between gap-3 border-b px-4 py-1.5 text-sm">
      <p className="min-w-0">
        {t("daemon.behind", { app, daemon })}
        {error && <span className="text-failed"> {t("daemon.failed", { reason: error })}</span>}
      </p>
      <span className="flex shrink-0 items-center gap-1">
        <Button disabled={phase !== "idle"} onClick={() => (free ? void daemonProcess.swap() : setAsking(true))} className="h-auto px-2 py-1 text-xs">{t("daemon.swapNow")}</Button>
        <Button aria-label={t("news.dismiss")} title={t("news.dismiss")} onClick={() => setDismissed(true)}
          className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none">
          <XIcon aria-hidden />
        </Button>
      </span>
      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">{t("daemon.swapTitle")}</AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg flex flex-col gap-1 text-sm">
            {load.tasks > 0 && <span>{t("update.stopsTasks", { count: load.tasks })}</span>}
            {load.services > 0 && <span>{t("update.stopsServices", { count: load.services })}</span>}
            {load.terminals > 0 && <span>{t("daemon.stopsTerminals", { count: load.terminals })}</span>}
          </AlertDialogDescription>
          <div className="flex flex-wrap justify-end gap-2">
            <AlertDialogClose>{t("closeGuard.cancel")}</AlertDialogClose>
            <AlertDialogClose value="confirm" className="text-failed" onClick={() => void daemonProcess.swap()}>{t("daemon.swapConfirm")}</AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
