// O que uma ferramenta de edição faz, em forma de ler: o diff de um Edit, o arquivo novo de um Write, a lista de
// arquivos de um `file_change` do Codex. A conversa mostra isso à vista, e o cartão de aprovação também usa.
import { useTranslation } from "react-i18next";
import { FilePenIcon, FilePlusIcon, FilesIcon } from "lucide-react";
import { count } from "@/lib/format";
import { languageOf, type PermissionPreview } from "@/lib/permissions";
import { sumFileChangeLines } from "@/lib/work-summary";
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

/** Uma edição na conversa: o arquivo, as linhas a mais e a menos, e o diff (ou o conteúdo novo), com rolagem. */
export function ToolEdit({ preview }: { preview: Extract<PermissionPreview, { kind: "edit" | "write" | "files" }> }) {
  const { t } = useTranslation();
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
  return (
    <section aria-label={title} className="flex flex-col gap-1">
      <p className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
        {write ? <FilePlusIcon aria-hidden className="size-3.5 shrink-0" /> : <FilePenIcon aria-hidden className="size-3.5 shrink-0" />}
        <code className="text-fg/80 min-w-0 truncate font-mono" title={preview.path}>{preview.path}</code>
        <span className="shrink-0 font-mono tabular-nums">
          <span className="text-completed">+{count(write ? preview.lines : preview.added)}</span>
          {!write && <> <span className="text-failed">−{count(preview.removed)}</span></>}
        </span>
      </p>
      <div className="max-h-80 overflow-auto rounded-lg">
        <CodeBlock
          label={title}
          value={write ? preview.content : preview.diff}
          language={write ? languageOf(preview.path) : "diff"}
        />
      </div>
      {preview.cut && <p className="text-muted-fg text-xs">{t("transcript.edit.cut")}</p>}
    </section>
  );
}
