import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { DownloadIcon } from "lucide-react";
import { useUserSettings } from "@/lib/settings-context";
import { bytes } from "@/lib/format";
import { interrupted } from "@/lib/daemon";
import { runAction } from "@/lib/actions";
import { openExternal } from "@/lib/links";
import { useWorkspaceStore } from "@/lib/task-workspace";
import { skippedVersion, skipVersion, updater, useReleases, useUpdate, useUpdater } from "@/lib/update";
import { ReleaseText } from "./ReleaseNotes";

const WAIT_POLL_MS = 5000;

/** O aviso de versão nova no cabeçalho. Some com a versão pulada, menos com um download em andamento. */
export function UpdateButton() {
  const { t } = useTranslation();
  const { updateCheck } = useUserSettings();
  const state = useUpdater();
  const update = useUpdate(updateCheck);
  const busy = state.phase !== "idle";
  const news = (update.app || update.daemon) && update.latest !== skippedVersion();
  if (!busy && !news) return null;
  const label = t(state.phase === "downloading" ? "update.button.downloading" : state.phase === "waiting" ? "update.button.waiting" : "update.button.available", {
    version: state.version ?? update.latest,
  });
  return (
    <Button aria-label={label} title={label} onClick={() => updater.setOpen(true)} className="text-primary gap-1.5 border-transparent bg-transparent px-2 text-sm shadow-none">
      <DownloadIcon aria-hidden className={state.phase === "downloading" ? "animate-pulse motion-reduce:animate-none" : undefined} />
      <span className="max-lg:sr-only">{t("update.button.short")}</span>
    </Button>
  );
}

/** O diálogo da atualização e a espera pelas tarefas, que segue com ele fechado. */
export function UpdateHost() {
  const { t } = useTranslation();
  const { updateCheck } = useUserSettings();
  const state = useUpdater();
  const update = useUpdate(updateCheck || state.open);
  const store = useWorkspaceStore();
  const { phase } = state;
  const settled = phase === "ready" || phase === "waiting";
  const { stops, stopsDaemon } = update;
  const losses = useQuery({
    queryKey: ["update-interrupts"], queryFn: interrupted, enabled: stops && settled, refetchInterval: WAIT_POLL_MS, staleTime: 0, retry: false,
  });

  const install = () => {
    store.flush();
    void updater.install(stopsDaemon);
  };

  useEffect(() => {
    if (phase !== "waiting") return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const check = async () => {
      // Sem resposta do daemon não dá para dizer que está livre: continua esperando.
      const free = !stops || await interrupted().then((now) => now.tasks === 0, () => false);
      if (stopped) return;
      if (!free) {
        timer = setTimeout(() => void check(), WAIT_POLL_MS);
        return;
      }
      store.flush();
      void updater.install(stopsDaemon);
    };
    void check();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [phase, stops, stopsDaemon, store]);

  const { support, latest } = update;
  const version = state.version ?? latest;
  const notes = update.status.data?.notes_url;
  const release = useReleases(state.open, latest).data?.releases.find((r) => r.version === version);
  const tasks = losses.data?.tasks ?? 0;
  const services = losses.data?.services ?? 0;
  const downloads = update.app && support?.package != null;

  return (
    <Dialog open={state.open} onOpenChange={updater.setOpen}>
      <DialogBackdrop />
      <DialogContent className="modal-md">
        <DialogTitle className="text-lg font-semibold">{t("update.title", { version })}</DialogTitle>
        <DialogDescription className="text-muted-fg text-sm">
          {update.app ? t("update.using", { version: support?.version }) : t("update.usingDaemon", { version: update.status.data?.current })}
        </DialogDescription>
        <div className="flex min-w-0 flex-col gap-3 text-sm">
          {release && (
            <section aria-label={t("update.whatsNew")} tabIndex={0} className="border-line max-h-[min(24rem,45dvh)] overflow-y-auto overscroll-contain rounded-md border px-4 py-3">
              <ReleaseText release={release} />
            </section>
          )}
          <Button className="self-start border-transparent bg-transparent px-0 underline shadow-none" onClick={() => {
            updater.setOpen(false);
            runAction("help.news");
          }}>
            {t("update.allNews")}
          </Button>
          {phase === "downloading" && (
            <Progress value={state.total ? state.downloaded : null} max={state.total ?? 100} aria-label={t("update.downloading")}>
              <p className="text-muted-fg mb-1 text-xs">
                {state.total ? t("update.progress", { done: bytes(state.downloaded), total: bytes(state.total) }) : t("update.downloading")}
              </p>
              <ProgressTrack className="bg-muted rounded-pill h-1 overflow-hidden">
                <ProgressIndicator className="bg-running rounded-pill h-full data-indeterminate:w-1/3 data-indeterminate:motion-safe:animate-pulse" />
              </ProgressTrack>
            </Progress>
          )}
          {settled && (
            <div className="flex flex-col gap-1">
              <p role="status">{t(phase === "waiting" ? "update.waiting" : "update.ready")}</p>
              {tasks > 0 && <p className="text-waiting">{t("update.stopsTasks", { count: tasks })}</p>}
              {services > 0 && <p className="text-waiting">{t("update.stopsServices", { count: services })}</p>}
              {!stops && <p className="text-muted-fg">{t(update.follows ? "update.daemonFollows" : "update.tasksGoOn")}</p>}
              {support?.asks_password && <p className="text-muted-fg">{t("update.password")}</p>}
            </div>
          )}
          {phase === "installing" && <p role="status">{t("update.installing")}</p>}
          {phase === "idle" && update.app && !downloads && <p className="text-muted-fg">{t("update.manual")}</p>}
          {update.daemon && (
            <p className="text-muted-fg">
              {t("update.daemon", { version: update.status.data?.current })} <code className="font-mono">av update --restart</code>
            </p>
          )}
          {state.error && <p role="alert" className="text-failed">{t("update.failed", { reason: state.error })}</p>}
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          {phase === "idle" && latest && (
            <Button className="me-auto border-transparent bg-transparent shadow-none" onClick={() => skipVersion(latest)}>{t("update.skip")}</Button>
          )}
          <DialogClose>{t("update.close")}</DialogClose>
          {phase === "idle" && downloads && <Button data-variant="solid" onClick={() => void updater.download()}>{t("update.download")}</Button>}
          {phase === "idle" && update.app && !downloads && notes && (
            <Button data-variant="solid" onClick={() => void openExternal(notes)}>{t("update.openPage")}</Button>
          )}
          {phase === "waiting" && <Button onClick={() => updater.wait(false)}>{t("update.stopWaiting")}</Button>}
          {phase === "ready" && tasks > 0 && <Button onClick={() => updater.wait(true)}>{t("update.whenIdle")}</Button>}
          {settled && <Button data-variant="solid" onClick={install}>{t("update.restart")}</Button>}
        </div>
      </DialogContent>
    </Dialog>
  );
}
