import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowUpIcon, FolderIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { useDirectoryListing } from "@/lib/daemon";
import { defineControl } from "@/lib/control-actions";

const parentAction = defineControl("folderBrowser.parent", "contextMenu.actions");
const browseHomeAction = defineControl("folderBrowser.browseHome", "projects.browseHome");
const folderAction = defineControl("folderBrowser.folder", "contextMenu.actions");
const browseCloseAction = defineControl("folderBrowser.browseClose", "projects.browseClose");
const useFolderAction = defineControl("folderBrowser.useFolder", "projects.useFolder");


/**
 * Navegador de pastas do host, para o diálogo de adicionar projeto no navegador (sem o seletor nativo
 * do Tauri). Lista só subpastas, pelo daemon, que roda nesta máquina: sobe, desce e devolve a pasta escolhida.
 */
export function FolderBrowser({ start, onChoose, onCancel }: {
  start: string;
  onChoose: (path: string) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const [location, setLocation] = useState<{ path: string; from: string | null }>({ path: start, from: null });
  const pathLabel = useRef<HTMLElement>(null);
  const listing = useDirectoryListing(location.path, true);
  const data = listing.data;
  const failure = listing.error;
  const up = failure ? location.from : data?.parent;
  const upLabel = t(failure && up ? "projects.browseBack" : "projects.browseUp");

  const navigate = (path: string, from = data?.path ?? location.from) => {
    pathLabel.current?.focus();
    setLocation({ path, from });
  };

  return (
    <div className="border-line flex flex-col rounded-md border">
      <div className="border-line flex items-center gap-2 border-b p-2">
        <Button
          type="button"
          aria-label={upLabel}
          title={upLabel}
          {...parentAction.button(() => {
            if (up) navigate(up, failure ? null : data?.path);
          }, { disabled: !up })}
          className="h-7 px-2"
        >
          <ArrowUpIcon aria-hidden className="size-3.5" />
        </Button>
        <Button type="button" {...browseHomeAction.button(() => navigate(""))} className="h-7 px-2 text-xs">
          {t("projects.browseHome")}
        </Button>
        <code ref={pathLabel} tabIndex={-1} className="min-w-0 flex-1 truncate font-mono text-xs" title={data?.path}>
          {data?.path ?? location.path}
        </code>
      </div>
      {/* Reserva espaço para o formulário em janelas baixas sem zerar a área de navegação. */}
      <div className="h-80 max-h-[max(3rem,calc(100dvh-24rem))] overflow-y-auto">
        {failure ? (
          <p role="alert" className="text-failed p-3 text-sm wrap-anywhere">
            {t("projects.errorWithDetail", {
              message: t("projects.browseError"),
              detail: failure instanceof Error ? failure.message : "",
            })}
          </p>
        ) : !data ? (
          <p role="status" className="text-muted-fg p-3 text-sm">{t("projects.browseLoading")}</p>
        ) : (
          <ul className="p-1">
            {data.dirs.map((dir) => (
              <li key={dir.path}>
                <Button
                  type="button"
                  {...folderAction.button(() => navigate(dir.path))}
                  className="hover:bg-muted flex w-full justify-start gap-2 rounded-md border-0 bg-transparent px-2 py-1.5 text-left text-sm"
                >
                  <FolderIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
                  <span className="truncate">{dir.name}</span>
                </Button>
              </li>
            ))}
            {data.dirs.length === 0 && <li className="text-muted-fg p-2 text-xs">{t("projects.noSubfolders")}</li>}
          </ul>
        )}
      </div>
      <div className="border-line flex justify-end gap-2 border-t p-2">
        <Button type="button" {...browseCloseAction.button(onCancel)}>{t("projects.browseClose")}</Button>
        <Button
          type="button"
          {...useFolderAction.button(() => {
            if (data) onChoose(data.path);
          }, { disabled: !data || !!failure })}
          className="bg-primary text-primary-fg border-primary"
        >
          {t("projects.useFolder")}
        </Button>
      </div>
    </div>
  );
}
