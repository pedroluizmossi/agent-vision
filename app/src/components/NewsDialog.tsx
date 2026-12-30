// Novidades: a versão em uso, a procura por uma nova e as notas de cada uma (ADR 0064).
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { DownloadIcon, RefreshCwIcon, XIcon } from "lucide-react";
import { runAction, useDialogAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { dateMedium } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import { isNewer, justUpdated, updater, useReleases, useUpdate, useUpdateCheck, useVersions } from "@/lib/update";
import { OnGitHub, ReleaseText } from "./ReleaseNotes";
import { VersionTable } from "./VersionTable";
import { PlainButton } from "@/components/PlainButton";

const RELEASES_PAGE = "https://github.com/pedroluizmossi/agent-vision/releases";

export function NewsHost() {
  const [open, setOpen] = useState(false);
  const check = useUpdateCheck();
  useDialogAction("help.news", () => setOpen(true));
  useDialogAction("help.update", () => {
    setOpen(true);
    check.mutate();
  });
  useUpdatedNotice();
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogBackdrop />
      <DialogContent className="modal-lg flex h-[min(46rem,calc(100dvh-2rem))] flex-col gap-0 overflow-hidden p-0">
        {open && <News check={check} onClose={() => setOpen(false)} />}
      </DialogContent>
    </Dialog>
  );
}

/** Uma vez por versão, na primeira abertura depois de atualizar. */
function useUpdatedNotice() {
  const { t } = useTranslation();
  const { updateNews } = useUserSettings();
  const { app } = useVersions();
  const latest = useRef({ t, updateNews });
  latest.current = { t, updateNews };
  useEffect(() => {
    if (!justUpdated(app) || !latest.current.updateNews) return;
    const { t } = latest.current;
    toast(t("news.updated", { version: app }), {
      duration: 15_000,
      action: { label: t("news.seeChanges"), onAction: () => void runAction("help.news") },
    });
  }, [app]);
}

function News({ check, onClose }: { check: ReturnType<typeof useUpdateCheck>; onClose: () => void }) {
  const { t } = useTranslation();
  const { app } = useVersions();
  const update = useUpdate(useUserSettings().updateCheck);
  const list = useReleases(true, update.latest);
  const [chosen, setChosen] = useState<string | null>(null);
  const releases = list.data?.releases ?? [];
  const latest = update.latest ?? releases[0]?.version ?? null;
  const release = releases.find((r) => r.version === chosen) ?? releases[0];
  const off = list.data?.enabled === false;
  const available = update.app || update.daemon;
  const failed = check.error?.message ?? update.status.data?.error;
  return (
    <>
      <header className="border-line flex shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b py-3 ps-5 pe-3">
        <div className="flex min-w-0 flex-col gap-1">
          <DialogTitle className="text-lg font-semibold">{t("news.title")}</DialogTitle>
          <DialogDescription className="sr-only">{t("news.description")}</DialogDescription>
          <VersionTable latest={latest} />
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <span role="status" className={cx("text-sm", failed ? "text-failed" : "text-muted-fg")} title={failed ?? undefined}>
            {off ? t("update.off") : failed ? t("update.checkFailed") : update.latest && !available ? t("news.current") : null}
          </span>
          {available && (
            <Button data-variant="solid" onClick={() => {
              onClose();
              updater.setOpen(true);
            }}>
              <DownloadIcon aria-hidden /> {t("news.update", { version: update.latest })}
            </Button>
          )}
          <Button disabled={off || check.isPending} onClick={() => check.mutate()}>
            <RefreshCwIcon aria-hidden className={cx(check.isPending && "motion-safe:animate-spin")} />
            {t(check.isPending ? "update.checking" : "news.check")}
          </Button>
          <DialogClose aria-label={t("update.close")} title={t("update.close")} className="text-muted-fg border-transparent bg-transparent px-1.5 shadow-none">
            <XIcon aria-hidden />
          </DialogClose>
        </div>
      </header>
      {release ? (
        <div className="flex min-h-0 flex-1 max-sm:flex-col">
          <nav aria-label={t("news.versions")} className="border-line flex w-52 shrink-0 flex-col gap-0.5 overflow-y-auto overscroll-contain border-e p-2 max-sm:h-32 max-sm:w-full max-sm:border-e-0 max-sm:border-b">
            {releases.map((r) => {
              const mark = r.version === app ? "using" : isNewer(r.version, app) ? "new" : null;
              return (
                <PlainButton key={r.version} aria-current={r === release ? "true" : undefined} onClick={() => setChosen(r.version)}
                  className="hover:bg-muted/60 text-muted-fg aria-[current]:bg-muted aria-[current]:text-fg flex shrink-0 flex-col rounded-md px-2.5 py-1.5 text-start">
                  <span className="flex items-baseline justify-between gap-2 text-sm tabular-nums">
                    {r.version}{" "}
                    {mark && <span className={cx("text-xs", mark === "new" ? "text-running font-medium" : "text-muted-fg")}>{t(`news.mark.${mark}`)}</span>}
                  </span>
                  {r.published_at && <span className="text-muted-fg text-xs">{dateMedium(r.published_at)}</span>}
                </PlainButton>
              );
            })}
          </nav>
          <article key={release.version} aria-label={t("update.title", { version: release.version })} className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain p-5 max-sm:p-3">
            <div className="mb-3 flex items-center justify-between gap-2">
              <h2 className="text-lg font-semibold tabular-nums">{release.version}</h2>
              <OnGitHub url={release.url} />
            </div>
            {list.data?.error && <p role="status" className="text-waiting mb-3 text-sm">{t("news.stale")}</p>}
            <ReleaseText release={release} />
          </article>
        </div>
      ) : (
        <div className="text-muted-fg flex flex-1 flex-col items-center justify-center gap-2 p-8 text-center text-sm">
          {list.isPending ? <p role="status">{t("news.loading")}</p> : (
            <>
              <p role="status">{t(off ? "news.off" : "news.unavailable")}</p>
              {(list.data?.error ?? list.error?.message) && <p className="text-xs wrap-anywhere">{list.data?.error ?? list.error?.message}</p>}
              <OnGitHub url={RELEASES_PAGE} />
            </>
          )}
        </div>
      )}
    </>
  );
}
