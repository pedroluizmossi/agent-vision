// As notas de uma versão, como estão na release do GitHub.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ExternalLinkIcon } from "lucide-react";
import type { ReleaseNotes as Release } from "@/api";
import { openExternal } from "@/lib/links";
import { WorkItemMarkdown } from "./WorkItemMarkdown";

/** O texto é de fora: as imagens viram cartões com o link, como nos work items. */
export function ReleaseText({ release }: { release: Release }) {
  const { t } = useTranslation();
  return release.notes.trim() ? <WorkItemMarkdown text={release.notes} /> : <p className="text-muted-fg text-sm">{t("news.noNotes")}</p>;
}

export function OnGitHub({ url }: { url: string }) {
  const { t } = useTranslation();
  return (
    <Button className="text-muted-fg gap-1.5 border-transparent bg-transparent px-2 text-xs shadow-none" onClick={() => void openExternal(url)}>
      <ExternalLinkIcon aria-hidden className="size-3.5" /> {t("news.github")}
    </Button>
  );
}
