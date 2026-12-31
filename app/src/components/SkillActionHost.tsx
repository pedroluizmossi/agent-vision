import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import type { Skill } from "@/api";
import { SkillDialog } from "@/components/settings/SkillsPanel";
import { useTargetHandler } from "@/lib/action-host";
import { skillOf } from "@/lib/actions/skills";
import { useDeleteSkill } from "@/lib/connections";

/** Quem executa as ações de skill (`lib/actions/skills.ts`), montado uma vez no shell. */
export function SkillActionHost() {
  const [editing, setEditing] = useState<string>();
  const [deleting, setDeleting] = useState<Skill>();
  useTargetHandler("skill.edit", skillOf, ({ skill }) => setEditing(skill.name));
  useTargetHandler("skill.delete", skillOf, ({ skill }) => setDeleting(skill));
  return <>
    {editing && <SkillDialog key={editing} open name={editing} onClose={() => setEditing(undefined)} />}
    {deleting && <DeleteSkill key={deleting.name} skill={deleting} close={() => setDeleting(undefined)} />}
  </>;
}

/** Apagar tira a skill dos presets, projetos e espaços que a citam: a confirmação diz quais. */
function DeleteSkill({ skill, close }: { skill: Skill; close: () => void }) {
  const { t } = useTranslation();
  const remove = useDeleteSkill();
  const usedBy = [...(skill.presets ?? []), ...(skill.projects ?? []), ...(skill.workspaces ?? [])];
  const title = t("skills.deleteTitle", { name: skill.name });
  return (
    <AlertDialog open onOpenChange={(open) => { if (!open) close(); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{title}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          {usedBy.length > 0 ? t("skills.deleteRefs", { names: usedBy.join(", ") }) : t("skills.deleteNoRefs")}
        </AlertDialogDescription>
        {remove.error && <p role="alert" className="text-failed text-sm break-words">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("skills.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={title}
            onClick={() => void remove.mutateAsync(skill.name).then(close, () => undefined)}>
            {t("skills.confirmDelete")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
