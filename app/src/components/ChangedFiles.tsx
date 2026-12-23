// A lista dos arquivos mudados, igual no resumo de fim de turno da conversa e no painel de detalhes (o acumulado):
// o caminho relativo à pasta conhecida e as linhas a mais e a menos de cada arquivo, contadas pela entrada das
// ferramentas (`fileChanges`), por isso com o aviso de estimativa.
import { createContext, useContext, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { cx } from "@/lib/cx";
import { changePath, sumFileChangeLines, type FileChange } from "@/lib/work-summary";
import { FileLineCounts } from "./FileLineCounts";

/** As pastas conhecidas da conversa (worktree, repositório, pasta da tarefa ou da sessão), para os caminhos relativos. */
export const ChangeRoots = createContext<ReadonlyArray<string | null | undefined>>([]);

/** As pastas de uma tarefa: a worktree e o repositório dela, quando houver, e a pasta em que ela roda. */
export function taskRoots(task: { cwd: string; worktree: { path: string; repo: string } | null }) {
  return [task.worktree?.path, task.worktree?.repo, task.cwd];
}

/**
 * "Mudou 3 arquivos +12 −4": a quantidade e os totais, para o cabeçalho de quem abre a lista. `omitted` são os
 * arquivos que o daemon deixou fora do diff: entram na quantidade, sem linhas.
 */
export function ChangedFilesTotals({ changes, omitted = 0, className }: { changes: FileChange[]; omitted?: number; className?: string }) {
  const { t } = useTranslation();
  return (
    <>
      <span className={cx("text-fg/80 font-medium", className)}>{t("transcript.changedFiles", { count: changes.length + omitted })}</span>
      <FileLineCounts {...sumFileChangeLines(changes)} />
    </>
  );
}

export function ChangedFilesList({ changes, label, className, renderPath }: { renderPath?: (path: string) => ReactNode; changes: FileChange[]; label?: string; className?: string }) {
  const { t } = useTranslation();
  const roots = useContext(ChangeRoots);
  const counted = changes.some((change) => change.added != null);
  return (
    <div className={cx("flex flex-col", className)}>
      <ul aria-label={label ?? t("transcript.changedFilesList")} className="divide-line flex flex-col divide-y">
        {changes.map((change) => (
          <li key={change.path} title={change.path} className="flex min-w-0 items-center gap-2 py-1.5 text-xs">
            {renderPath ? renderPath(change.path) : <span className="min-w-0 flex-1 truncate font-mono" dir="ltr">{changePath(change.path, roots)}</span>}
            <FileLineCounts {...change} />
          </li>
        ))}
      </ul>
      {counted && <p className="text-muted-fg border-line border-t py-1.5 text-xs">{t("transcript.changedFilesHint")}</p>}
    </div>
  );
}
