import { Button } from "@ui-sdk/react/button";
import { MenuItem } from "@ui-sdk/react/menu";
import { ToolbarButton } from "@ui-sdk/react/toolbar";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { ActionTarget } from "@/lib/action-target";
import { useResolvedAction } from "@/lib/actions";

interface Props {
  id: string;
  target: ActionTarget;
  className?: string;
  /** Texto no lugar do nome da ação (e, com `iconOnly`, o rótulo acessível). */
  label?: string;
  iconOnly?: boolean;
  /** Troca o ícone só aqui, quando o da ação já representa outra coisa na tela. */
  icon?: LucideIcon;
  /** Conteúdo próprio (ícone e texto) no lugar do padrão. */
  children?: ReactNode;
  /** Dica ao passar o mouse. */
  hint?: string;
  /** Botão de alternar (fixar, por exemplo). */
  pressed?: boolean;
  variant?: "solid" | "ghost";
  /** Só o texto, sem o ícone da ação (botões pequenos de linha). */
  noIcon?: boolean;
  /** Dentro de uma `Toolbar`: entra na navegação pelas setas. */
  toolbar?: boolean;
  "aria-label"?: string;
}

/**
 * Um botão de uma ação do catálogo: nome, ícone, se vale agora, a confirmação para agents e a execução vêm
 * da ação; o alvo pertence à linha, mesmo quando o foco ou a seleção estão em outra. A ação que não se aplica
 * ao alvo não aparece.
 */
export function ActionButton({ id, target, className, label, iconOnly, icon, children, hint, pressed, variant, noIcon, toolbar, "aria-label": ariaLabel }: Props) {
  const { t } = useTranslation();
  const action = useResolvedAction(id, target, "button");
  if (!action) return null;
  const { def, disabled, confirm, run } = action;
  const Icon = noIcon ? undefined : icon ?? def.icon;
  const Part = toolbar ? ToolbarButton : Button;
  const title = def.label ?? t(action.title);
  return (
    <Part className={className} disabled={disabled} onClick={() => { run(); }} data-action-id={id} aria-pressed={pressed} data-variant={variant}
      data-agent-confirm={confirm}
      aria-label={ariaLabel ?? (iconOnly ? label ?? title : undefined)} title={hint ?? (iconOnly ? title : undefined)}>
      {children ?? <>
        {Icon && <Icon aria-hidden className="size-4" />}
        {!iconOnly && <span>{label ?? title}</span>}
      </>}
    </Part>
  );
}

/** O mesmo, como item de um menu que não é o de contexto do alvo (o "Mais" de uma tela, um submenu). */
export function ActionMenuItem({ id, target, className, children, hint }: Pick<Props, "id" | "target" | "className" | "children" | "hint">) {
  const { t } = useTranslation();
  const action = useResolvedAction(id, target, "menu");
  if (!action) return null;
  const { def, disabled, confirm, run } = action;
  const Icon = def.icon;
  return (
    <MenuItem disabled={disabled} onSelect={() => { run(); }} data-action-id={id} title={hint}
      className={className ?? (def.destructive ? "text-failed" : undefined)}
      data-agent-confirm={confirm}>
      {children ?? <>
        {Icon && <Icon aria-hidden className="size-3.5" />}
        {def.label ?? t(action.title)}
      </>}
    </MenuItem>
  );
}
