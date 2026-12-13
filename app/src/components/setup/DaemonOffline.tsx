import { Trans, useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { BookOpenIcon, RefreshCwIcon, UnplugIcon } from "lucide-react";
import { DAEMON_ADDR } from "@/api";
import { DAEMON_DOCS_URL, daemonSetup, type DaemonSetup } from "@/lib/setup-wizard";
import { openExternal } from "@/lib/links";
import { tauri } from "@/lib/tauri";
import { defineControl } from "@/lib/control-actions";

const docsAction = defineControl("daemonOffline.docs", "setup.offline.docs");


const STEPS: Record<DaemonSetup, number> = { desktop: 3, browser: 2 };
const CODE = { code: <code className="bg-muted rounded-sm px-1 font-mono" /> };

/**
 * O daemon não respondeu: o endereço, o que fazer no caso de quem está aqui (app desktop, no Linux ou no
 * Windows, ou navegador) e o aviso de que o assistente segue sozinho quando a conexão voltar (`useDaemonSync`).
 */
export function DaemonOffline() {
  const { t } = useTranslation();
  const setup = daemonSetup(tauri() !== undefined);
  return (
    <section aria-labelledby="setup-offline-title" className="border-line flex flex-col gap-3 rounded-lg border p-4 text-sm">
      <div className="flex items-start gap-2">
        <UnplugIcon aria-hidden className="text-failed mt-0.5 size-4 shrink-0" />
        <div className="flex min-w-0 flex-col gap-0.5">
          <h4 id="setup-offline-title" className="font-semibold">{t("setup.offline.title")}</h4>
          <p className="text-muted-fg text-xs">
            <Trans i18nKey="setup.offline.address" values={{ address: DAEMON_ADDR }} components={CODE} />
          </p>
        </div>
      </div>
      <p>{t(`setup.offline.${setup}.intro`)}</p>
      <ol className="flex list-decimal flex-col gap-1.5 ps-5 text-xs">
        {Array.from({ length: STEPS[setup] }, (_, i) => (
          <li key={i}>
            <Trans i18nKey={`setup.offline.${setup}.step${i + 1}`} components={CODE} />
          </li>
        ))}
      </ol>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p role="status" className="text-muted-fg flex items-center gap-1.5 text-xs">
          <RefreshCwIcon aria-hidden className="size-3.5 animate-spin motion-reduce:animate-none" />
          {t("setup.offline.retrying")}
        </p>
        <Button {...docsAction.button(() => void openExternal(DAEMON_DOCS_URL[setup]))} className="text-xs">
          <BookOpenIcon aria-hidden className="size-3.5" />
          <span>{t("setup.offline.docs")}</span>
        </Button>
      </div>
    </section>
  );
}
