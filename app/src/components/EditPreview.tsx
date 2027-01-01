// O que uma ferramenta de edição faz, em forma de ler: o diff de um Edit, o arquivo novo de um Write, a lista de
// arquivos de um `file_change` do Codex. A conversa mostra isso numa linha recolhida ou dentro da ferramenta.
import { useContext } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRightIcon, FilePenIcon, FilePlusIcon, FilesIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { count } from "@/lib/format";
import { languageOf, type PermissionPreview } from "@/lib/permissions";
import { changePath, sumFileChangeLines } from "@/lib/work-summary";
import { ChangeRoots } from "./ChangedFiles";
import { CodeBlock } from "./Content";
import { FileLineCounts } from "./FileLineCounts";

/** Os arquivos que um `file_change` mudou, com o tipo da mudança. */
export function FileList({ files }: { files: Extract<PermissionPreview, { kind: "files" }>["files"] }) {
  const { t } = useTranslation();
  return (
    <ul aria-label={t("transcript.edit.files")} className="flex flex-col gap-0.5 text-xs">
      {files.map((file) => (
        <li key={file.path} className="flex min-w-0 items-center gap-2">
          <span className="text-muted-fg shrink-0">{t(`transcript.edit.change.${file.change}`, { defaultValue: file.change })}</span>
          <code className="min-w-0 flex-1 truncate font-mono" title={file.path}>{file.path}</code>
          <FileLineCounts {...file} />
        </li>
      ))}
    </ul>
  );
}

/** As prévias que a conversa mostra como edição; as outras ferramentas ficam com a entrada em JSON. */
export const isEditPreview = (preview: PermissionPreview): preview is Extract<PermissionPreview, { kind: "edit" | "write" | "files" }> =>
  preview.kind === "edit" || preview.kind === "write" || preview.kind === "files";

/**
 * Uma edição na conversa: o arquivo, as linhas a mais e a menos, e o diff (ou o conteúdo novo), com rolagem.
 * `collapsed`: só a linha com o arquivo e os totais, que abre o diff. `bare`: só o diff, sob uma linha que já diz o resto.
 */
export function ToolEdit({ preview, collapsed = false, bare = false }: {
  preview: Extract<PermissionPreview, { kind: "edit" | "write" | "files" }>;
  collapsed?: boolean;
  bare?: boolean;
}) {
  const { t } = useTranslation();
  const roots = useContext(ChangeRoots);
  if (preview.kind === "files") {
    return (
      <section aria-label={t("transcript.edit.files")} className="border-line flex flex-col gap-1.5 rounded-lg border px-3 py-2">
        <p className="text-muted-fg flex items-center gap-2 text-xs">
          <FilesIcon aria-hidden className="size-3.5 shrink-0" /> {t("transcript.edit.changed", { count: preview.files.length })}
          <FileLineCounts {...sumFileChangeLines(preview.files)} />
        </p>
        <FileList files={preview.files} />
      </section>
    );
  }
  const write = preview.kind === "write";
  const title = t(write ? "transcript.edit.wrote" : "transcript.edit.edited", { path: preview.path });
  const head = (
    <>
      {write ? <FilePlusIcon aria-hidden className="size-3.5 shrink-0" /> : <FilePenIcon aria-hidden className="size-3.5 shrink-0" />}
      <code className="text-fg/80 min-w-0 truncate font-mono" title={preview.path}>
        {collapsed ? changePath(preview.path, roots) : preview.path}
      </code>
      <span className="shrink-0 font-mono tabular-nums">
        <span className="text-completed">+{count(write ? preview.lines : preview.added)}</span>
        {!write && <> <span className="text-failed">−{count(preview.removed)}</span></>}
      </span>
    </>
  );
  const body = (
    <>
      <div className="max-h-80 overflow-auto rounded-lg">
        <CodeBlock
          label={title}
          value={write ? preview.content : preview.diff}
          language={write ? languageOf(preview.path) : "diff"}
        />
      </div>
      {preview.cut && (
        <p className="text-muted-fg text-xs">
          {preview.stored == null ? t("transcript.edit.cut") : t("transcript.edit.stored", { count: preview.stored })}
        </p>
      )}
    </>
  );
  if (bare) return <div className="flex flex-col gap-1">{body}</div>;
  if (collapsed) {
    return (
      <section aria-label={title}>
        <Collapsible>
          <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto min-h-6 max-w-full min-w-0 items-center gap-2 rounded-md border-0 bg-transparent px-0 py-0 text-start text-xs">
            <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
            {head}
          </CollapsibleTrigger>
          <CollapsiblePanel>
            <div className="flex flex-col gap-1 pt-1">{body}</div>
          </CollapsiblePanel>
        </Collapsible>
      </section>
    );
  }
  return (
    <section aria-label={title} className="flex flex-col gap-1">
      <p className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">{head}</p>
      {body}
    </section>
  );
}
