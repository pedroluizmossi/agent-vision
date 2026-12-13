import { Button } from "@ui-sdk/react/button";
import { useTranslation } from "react-i18next";
import type { ActionTarget } from "@/lib/action-target";
import { useResolvedAction } from "@/lib/actions";

/** O contexto pertence à linha, mesmo quando o foco ou a seleção estão em outra. */
export function ActionButton({ id, target, className, label, iconOnly }: {
  id: string;
  target: ActionTarget;
  className?: string;
  label?: string;
  iconOnly?: boolean;
}) {
  const { t } = useTranslation();
  const action = useResolvedAction(id, target, "button");
  if (!action) return null;
  const { def, disabled, confirm, run } = action;
  const Icon = def.icon;
  const title = def.label ?? t(def.menu?.title ?? def.title);
  return (
    <Button className={className} disabled={disabled} onClick={() => { run(); }}
      data-agent-confirm={confirm ? t(confirm) : undefined}
      aria-label={iconOnly ? label ?? title : undefined} title={iconOnly ? title : undefined}>
      {Icon && <Icon aria-hidden className="size-4" />}
      {!iconOnly && <span>{label ?? title}</span>}
    </Button>
  );
}
