// A versão em uso, onde ela aparece fora das Novidades: o cabeçalho, o menu de Configurações e o aviso de versões diferentes.
import { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import { runAction } from "@/lib/actions";
import { useAppIconUrl } from "@/lib/app-icon";
import { cx } from "@/lib/cx";
import { useOwnDaemon } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { useUpdate, useVersions } from "@/lib/update";
import { DaemonBehind } from "@/components/DaemonBanner";
import { PlainButton } from "@/components/PlainButton";

/** O nome do app no cabeçalho, com a versão. O ponto continua ali com a versão pulada. */
export function Brand() {
  const { t } = useTranslation();
  const { app } = useVersions();
  const { appIcon, updateCheck } = useUserSettings();
  const update = useUpdate(updateCheck);
  const news = update.app || update.daemon;
  const label = news ? t("news.openAvailable", { version: app, latest: update.latest }) : t("news.open", { version: app });
  return (
    <Button aria-label={label} title={label} onClick={() => runAction("help.news")}
      className="shrink-0 gap-2 border-0 bg-transparent px-0 font-semibold tracking-tight whitespace-nowrap shadow-none">
      <span className="relative size-7">
        <img src={useAppIconUrl(appIcon)} alt="" draggable={false} className="size-full" />
        {news && <span data-update-dot className="bg-running rounded-pill absolute -end-0.5 -top-0.5 size-2" />}
      </span>
      <span className="max-[1650px]:sr-only">agent-vision</span>
      <span className="text-muted-fg text-xs font-normal tabular-nums max-xl:sr-only">v{app}</span>
    </Button>
  );
}

/** O rodapé do menu de Configurações: visível em qualquer seção. */
export function VersionLine({ onOpen }: { onOpen: () => void }) {
  const { t } = useTranslation();
  const { app } = useVersions();
  const update = useUpdate(useUserSettings().updateCheck);
  const news = update.app || update.daemon;
  return (
    <PlainButton onClick={onOpen}
      className="border-line hover:bg-muted/60 -mx-3 -mb-3 flex shrink-0 items-baseline justify-between gap-2 border-t px-5 py-2.5 text-start text-xs">
      <span className="tabular-nums">agent-vision {app}</span>{" "}
      <span className={cx("truncate", news ? "text-running font-medium" : "text-muted-fg")}>
        {news ? t("news.available", { version: update.latest }) : update.latest ? t("news.current") : t("news.title")}
      </span>
    </PlainButton>
  );
}

/** O app e o daemon em versões diferentes: parte das telas pode falhar sem dizer por quê. */
export function VersionMismatch() {
  const { t } = useTranslation();
  const { app, daemon, behind } = useVersions();
  const own = useOwnDaemon();
  const [dismissed, setDismissed] = useState<string | null>(null);
  const pair = `${app} ${daemon}`;
  if (own && daemon && behind === "daemon") return <DaemonBehind app={app} daemon={daemon} />;
  if (!behind || dismissed === pair) return null;
  return (
    <div role="status" className="bg-waiting/10 border-line flex items-center justify-between gap-3 border-b px-4 py-1.5 text-sm">
      <p className="min-w-0">
        <Trans i18nKey={behind === "daemon" ? "news.daemonBehind" : "news.appBehind"} values={{ app, daemon, command: "av update --restart" }}
          components={{ commandCode: <code className="font-mono" /> }} />
      </p>
      <Button aria-label={t("news.dismiss")} title={t("news.dismiss")} onClick={() => setDismissed(pair)}
        className="text-muted-fg shrink-0 border-transparent bg-transparent px-1.5 shadow-none">
        <XIcon aria-hidden />
      </Button>
    </div>
  );
}
