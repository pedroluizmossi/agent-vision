import { useTranslation } from "react-i18next";
import { FolderIcon, FolderGit2Icon } from "lucide-react";
import type { GitInfo } from "@/api";
import { BranchPicker } from "./BranchPicker";
import { LineSelect } from "./ComposerLine";

/** Onde a conversa nova trabalha: direto na pasta, na branch que ela tem aberta, ou numa worktree que parte da branch escolhida. */
export function WorkplaceLine({ projectId, git, isolated, onIsolatedChange, base, onBaseChange, fixed = false }: {
  projectId: string;
  git: GitInfo;
  isolated: boolean;
  onIsolatedChange: (isolated: boolean) => void;
  base: string | null;
  onBaseChange: (branch: string | null) => void;
  /** Sempre numa worktree (a orquestração): só a branch de partida se escolhe. */
  fixed?: boolean;
}) {
  const { t } = useTranslation();
  const branch = git.branch ?? t("workplace.detached");
  return (
    <>
      {!fixed && <LineSelect
        flexible
        label={t("workplace.label")}
        title={isolated ? undefined : t("workplace.folder", { branch })}
        icon={isolated ? <FolderGit2Icon aria-hidden className="size-3.5 shrink-0" /> : <FolderIcon aria-hidden className="size-3.5 shrink-0" />}
        value={isolated ? "worktree" : "folder"}
        items={[
          { value: "folder", label: t("workplace.folder", { branch }), detail: t("workplace.folderHint") },
          // Sem commit não há de onde a worktree partir.
          { value: "worktree", label: t("workplace.worktree"), detail: t(git.head ? "workplace.worktreeHint" : "delegate.isolateUnavailable"), disabled: !git.head },
        ]}
        onChange={(next) => onIsolatedChange(next === "worktree")}
      />}
      {isolated && git.head && <BranchPicker line projectId={projectId} current={git.branch} value={base} onChange={onBaseChange} />}
    </>
  );
}
