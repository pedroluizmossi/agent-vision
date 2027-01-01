import { useId } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { GlobeIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { shortUrl } from "@/lib/browser-address";
import { callBrowser, HISTORY_KEY, useBrowserHistory } from "@/lib/browser-plugin";
import { cx } from "@/lib/cx";
import { useProjects } from "@/lib/daemon";
import { hasProcess, portUrl, SERVICE_DOT, useServices } from "@/lib/services";
import { toolWindows } from "@/lib/tool-windows";
import { PlainButton } from "@/components/PlainButton";

const ROW = "focus-visible:outline-primary hover:bg-muted flex w-full min-w-0 items-center gap-2 rounded-md px-2 py-1.5 text-start text-sm focus-visible:outline-2";

/** A aba sem página: os serviços no ar e as páginas recentes. */
export function StartPage({ pluginId, onGo }: { pluginId: string; onGo: (url: string) => void }) {
  const { t } = useTranslation();
  // O painel e a conversa podem mostrar esta tela ao mesmo tempo.
  const ids = useId();
  const services = (useServices().data ?? []).filter((s) => s.port != null && hasProcess(s.status));
  const projects = useProjects().data ?? [];
  const pages = useBrowserHistory(pluginId, "", 10).data ?? [];
  const client = useQueryClient();
  const clear = useMutation({
    mutationFn: () => callBrowser(pluginId, "app_history_clear"),
    onError: (error) => toast.error(t("nativeBrowser.clearError", { error: error.message })),
    onSettled: () => client.invalidateQueries({ queryKey: HISTORY_KEY }),
  });
  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-6">
      <div className="mx-auto flex max-w-xl flex-col gap-6">
        <section aria-labelledby={ids + "-services"} className="flex flex-col gap-1">
          <h2 id={ids + "-services"} className="text-muted-fg px-2 text-xs font-medium">{t("nativeBrowser.services")}</h2>
          {services.length ? (
            <ul>
              {services.map((service) => (
                <li key={service.id}>
                  <PlainButton className={ROW} onClick={() => onGo(portUrl(service.port!))}>
                    <span aria-hidden className={cx("rounded-pill size-2 shrink-0", SERVICE_DOT[service.status])} />
                    <span className="truncate font-medium">{service.name}</span>
                    <span className="text-muted-fg truncate text-xs">{projects.find((p) => p.id === service.project_id)?.name}</span>
                    <span className="text-muted-fg ms-auto shrink-0 text-xs tabular-nums">localhost:{service.port}</span>
                  </PlainButton>
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-muted-fg px-2 text-sm">
              {t("nativeBrowser.noServices")}{" "}
              <PlainButton className="text-fg underline underline-offset-2" onClick={() => toolWindows.show("services", { focus: true })}>
                {t("chat.openServices")}
              </PlainButton>
            </p>
          )}
        </section>
        {pages.length > 0 && (
          <section aria-labelledby={ids + "-recent"} className="flex flex-col gap-1">
            <div className="flex items-center justify-between">
              <h2 id={ids + "-recent"} className="text-muted-fg px-2 text-xs font-medium">{t("nativeBrowser.recent")}</h2>
              <Button className="text-muted-fg h-6 border-transparent bg-transparent px-2 text-xs shadow-none" disabled={clear.isPending} onClick={() => clear.mutate()}>
                {t("nativeBrowser.clearHistory")}
              </Button>
            </div>
            <ul>
              {pages.map((page) => (
                <li key={page.url}>
                  <PlainButton className={ROW} title={page.url} onClick={() => onGo(page.url)}>
                    <GlobeIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                    <span className="truncate">{page.title || shortUrl(page.url)}</span>
                    {page.title && <span className="text-muted-fg ms-auto max-w-[45%] shrink-0 truncate text-xs">{shortUrl(page.url)}</span>}
                  </PlainButton>
                </li>
              ))}
            </ul>
          </section>
        )}
        <p className="text-muted-fg px-2 text-xs">{t("nativeBrowser.empty")}</p>
      </div>
    </div>
  );
}
