// "Valer sempre" no cartão de uma pergunta com `rule`: a frase inteira à vista e onde ela vale. Quem guarda é quem responde.
import { useTranslation } from "react-i18next";
import { CheckIcon } from "lucide-react";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import type { RuleOwner, Task } from "@/api";
import { cx } from "@/lib/cx";
import { EVERYWHERE, useConversationProject } from "@/lib/rules";
import { OwnerSelect } from "./OwnerSelect";

/** A caixa de uma pergunta: marcada ou não, e onde a regra vale. */
export interface Keep {
  on: boolean;
  owner: RuleOwner;
}

export const NOT_KEPT: Keep = { on: false, owner: EVERYWHERE };

export function KeepBox({ rule, value, onChange, task, disabled }: {
  rule: string;
  value: Keep;
  onChange: (next: Keep) => void;
  task: Pick<Task, "cwd" | "origin_dir" | "worktree">;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const project = useConversationProject(task);
  return (
    <div className="border-line flex flex-col gap-1 border-t pt-2">
      <label className="flex items-start gap-2 text-xs">
        <Checkbox className="mt-0.5 shrink-0" checked={value.on} disabled={disabled} onCheckedChange={(on) => onChange({ ...value, on: on === true })}>
          <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
        </Checkbox>
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="font-semibold">{t("rules.keep.title")}</span>
          <span className={cx("wrap-anywhere", value.on ? "text-fg" : "text-muted-fg")}>“{rule}”</span>
        </span>
      </label>
      <div className="ps-6">
        <OwnerSelect project={project} value={value.owner} onChange={(owner) => onChange({ ...value, owner })} disabled={disabled} />
      </div>
    </div>
  );
}
