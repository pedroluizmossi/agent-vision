import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronRightIcon } from "lucide-react";
import type { CliLink } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { NoAv, TONE_CLASS, useCliName, useMcpState } from "@/components/settings/CliLinksBlock";
import { CLI_CHANGE_KEY, useCliLinks } from "@/lib/connections";
import { cx } from "@/lib/cx";
import { useLastMutation } from "@/lib/mutation-state";

const TRIGGER = "group flex items-center gap-1 self-start text-xs";
const CHEVRON = "size-4 group-aria-expanded:rotate-90";

/**
 * Ligar as CLIs, no assistente: uma linha e um botão por CLI encontrada. Ligar já instala a skill, e os eventos de sessão aparecem como
 * opção depois. As CLIs ausentes e a explicação ficam recolhidas; o painel completo é o `CliLinksBlock`, nas Configurações.
 */
export function CliLinksSetup() {
  const { t } = useTranslation();
  const links = useCliLinks();
  const cliName = useCliName();
  const last = useLastMutation(CLI_CHANGE_KEY);
  const error = last?.status === "error" ? last.error as Error : null;
  const clis = links.data?.clis ?? [];
  const present = clis.filter((cli) => cli.available || cli.linked);
  const missing = clis.filter((cli) => !cli.available && !cli.linked);
  const title = t("connections.clis");
  return (
    <section aria-labelledby="setup-cli-links" className="border-line flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex flex-col gap-0.5">
        <h4 id="setup-cli-links" className="text-sm font-medium">{title}</h4>
        <p className="text-muted-fg text-xs">{t("setup.links.clisHint")}</p>
      </div>
      {links.isError && <p role="alert" className="text-failed text-sm">{links.error.message}</p>}
      {links.data && !links.data.av && <NoAv checking={links.isFetching} onRecheck={() => void links.refetch()} />}
      {links.data && present.length === 0 && <p className="text-muted-fg text-sm">{t("setup.links.noClis")}</p>}
      {present.length > 0 && (
        <ul aria-label={title} className={cx("flex flex-col gap-3", last?.status === "pending" && "opacity-70")}>
          {present.map((cli) => <CliRow key={`${cli.agent}:${cli.account ?? ""}`} cli={cli} av={!!links.data?.av} name={cliName(cli)} />)}
        </ul>
      )}
      {error && <p role="alert" className="text-failed text-sm break-words">{error.message || t("connections.cliError")}</p>}
      {missing.length > 0 && (
        <Collapsible>
          <CollapsibleTrigger data-variant="ghost" className={TRIGGER}>
            {t("setup.links.missing", { count: missing.length })}
            <ChevronRightIcon aria-hidden className={CHEVRON} />
          </CollapsibleTrigger>
          <CollapsiblePanel>
            <p className="text-muted-fg text-xs">{t("setup.links.missingHint", { list: missing.map(cliName).join(", ") })}</p>
          </CollapsiblePanel>
        </Collapsible>
      )}
      <Collapsible>
        <CollapsibleTrigger data-variant="ghost" className={TRIGGER}>
          {t("setup.links.more")}
          <ChevronRightIcon aria-hidden className={CHEVRON} />
        </CollapsibleTrigger>
        <CollapsiblePanel>
          <div className="text-muted-fg flex flex-col gap-2 text-xs">
            <p>{t("connections.clisHint")}</p>
            <p>{t("connections.sessionHooksHint")}</p>
          </div>
        </CollapsiblePanel>
      </Collapsible>
    </section>
  );
}

function CliRow({ cli, av, name }: { cli: CliLink; av: boolean; name: string }) {
  const { t } = useTranslation();
  const [text, tone] = useMcpState()(cli);
  const target = { kind: "cli" as const, cli, av };
  return (
    <li aria-label={name} className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
      <div className="flex min-w-0 flex-1 basis-40 flex-col gap-0.5">
        <span className="font-medium">{name}</span>
        <span className={cx("text-xs first-letter:uppercase", TONE_CLASS[tone])}>{text}</span>
      </div>
      <div className="flex flex-wrap gap-2">
        <ActionButton id="cli.relink" target={target} variant="solid">{t("connections.relink", { cli: name })}</ActionButton>
        {cli.linked && (
          <>
            <ActionButton id="cli.skill" target={target}>
              {t(cli.skill === "outdated" ? "connections.skillUpdate" : "connections.skillInstall", { cli: name })}
            </ActionButton>
            <ActionButton id="cli.hooks" target={target}>
              {t(cli.session_hooks ? "connections.sessionHooksRemove" : "connections.sessionHooksEnable", { cli: name })}
            </ActionButton>
          </>
        )}
        <ActionButton id="cli.link" target={target} variant={cli.linked ? undefined : "solid"}>
          {t(cli.linked ? "connections.unlink" : "connections.link", { cli: name })}
        </ActionButton>
      </div>
    </li>
  );
}
