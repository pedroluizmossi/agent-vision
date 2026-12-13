import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { DownloadIcon } from "lucide-react";
import { CliLinksBlock } from "@/components/settings/CliLinksBlock";
import { ConnectionImportDialog } from "@/components/settings/ConnectionsPanel";
import { ToolsSection } from "@/components/settings/SystemPanel";
import { useConnections } from "@/lib/connections";
import { defineControl } from "@/lib/control-actions";

const importAction = defineControl("linksStep.import", "connections.import");


/**
 * Passo 4, opcional: as mesmas peças das Configurações. Ligar as CLIs, importar os servidores MCP delas e o
 * estado do `gh` e do `az`; nada muda sem um clique.
 */
export function LinksStep() {
  const { t } = useTranslation();
  const connections = useConnections();
  const [importing, setImporting] = useState(false);
  const count = connections.data?.length ?? 0;
  return (
    <div className="flex flex-col gap-4">
      <CliLinksBlock />
      <section aria-labelledby="setup-links-import" className="border-line flex flex-col gap-2 rounded-lg border p-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex min-w-0 flex-col gap-0.5">
            <h4 id="setup-links-import" className="text-sm font-medium">{t("setup.links.importTitle")}</h4>
            <p className="text-muted-fg text-xs">{t("setup.links.importHint")}</p>
            {count > 0 && <p className="text-muted-fg text-xs">{t("setup.links.connections", { count })}</p>}
          </div>
          <Button {...importAction.button(() => setImporting(true))}>
            <DownloadIcon aria-hidden className="size-4" /> <span>{t("connections.import")}</span>
          </Button>
        </div>
        <ConnectionImportDialog open={importing} onClose={() => setImporting(false)} existing={connections.data ?? []} />
      </section>
      <div className="flex flex-col gap-1">
        <ToolsSection active editor={false} title={t("setup.links.workItems")} />
        <p className="text-muted-fg text-xs">{t("setup.links.workItemsHint")}</p>
      </div>
    </div>
  );
}
