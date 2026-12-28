// O fim da lateral: as pastas ocultas e como trazê-las de volta.

import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { EyeOffIcon } from "lucide-react";
import { basename } from "@/lib/format";
import type { HiddenFolder } from "@/lib/hidden-folders";
import { showFolder } from "@/lib/sidebar-state";

export function HiddenFolders({ folders }: { folders: HiddenFolder[] }) {
  const { t } = useTranslation();
  if (folders.length === 0) return null;
  return (
    <Popover>
      <PopoverTrigger className="text-muted-fg w-full justify-start gap-1.5 border-transparent bg-transparent px-1.5 text-xs shadow-none hover:bg-muted">
        <EyeOffIcon aria-hidden className="size-3.5 shrink-0" />
        {t("sidebar.hiddenFolders", { count: folders.length })}
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-80 max-w-[90vw] flex-col gap-2">
        <PopoverTitle>{t("sidebar.hiddenFoldersTitle")}</PopoverTitle>
        <p className="text-muted-fg text-xs">{t("sidebar.hiddenFoldersHint")}</p>
        <ul className="flex max-h-72 flex-col gap-1 overflow-y-auto">
          {folders.map(({ path }) => (
            <li key={path} className="flex items-center gap-2">
              <span title={path} className="min-w-0 flex-1">
                <span className="block truncate text-sm">{basename(path)}</span>
                <span className="text-muted-fg block truncate text-xs">{path}</span>
              </span>
              <Button aria-label={t("sidebar.showNamedFolder", { path })} onClick={() => showFolder(path)} className="shrink-0 text-xs">
                {t("sidebar.showFolder")}
              </Button>
            </li>
          ))}
        </ul>
      </PopoverContent>
    </Popover>
  );
}
