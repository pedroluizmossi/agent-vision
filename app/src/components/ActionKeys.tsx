import { useTranslation } from "react-i18next";
import { getAction, useActionCatalog, useShortcutConfig } from "@/lib/actions";
import { isApple } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { formatBinding, keysOf } from "@/lib/keymap";

export function Keys({ keys, className }: { keys: readonly string[]; className?: string }) {
  return (
    <span className={cx("flex items-center gap-1", className)}>
      {keys.map((key, i) => (
        <kbd key={`${i}-${key}`} className="border-line bg-muted text-muted-fg rounded-sm border px-1.5 py-px font-mono text-xs">
          {key}
        </kbd>
      ))}
    </span>
  );
}

/** Os atalhos de uma ação, alternativos separados por "ou". */
export function BindingList({ bindings, className, hidden }: { bindings: readonly string[]; className?: string; hidden?: boolean }) {
  const { t } = useTranslation();
  const apple = isApple();
  return (
    <span aria-hidden={hidden || undefined} className={cx("flex flex-wrap items-center gap-1", className)}>
      {bindings.map((binding, i) => (
        <span key={binding} className="flex items-center gap-1">
          {i > 0 && <span className="text-muted-fg text-xs">{t("shortcuts.or")}</span>}
          <Keys keys={formatBinding(binding, apple)} />
        </span>
      ))}
    </span>
  );
}

/**
 * O atalho em vigor de uma ação (com as mudanças do usuário); some quando não há ou estão desligados.
 * É decorativo (fica fora do nome acessível do botão em que aparece).
 */
export function ActionKeys({ id, className, first }: { id: string; className?: string; first?: boolean }) {
  useActionCatalog();
  const { keymap, enabled } = useShortcutConfig();
  const def = getAction(id);
  if (!def || (!enabled && !def.always)) return null;
  const bindings = keysOf(def, keymap);
  if (bindings.length === 0) return null;
  return <BindingList hidden bindings={first ? bindings.slice(0, 1) : bindings} className={className} />;
}

/** Texto do atalho para `title` e dicas: "Ctrl+J". */
export function useActionKeysLabel(id: string): string | null {
  useActionCatalog();
  const { keymap, enabled } = useShortcutConfig();
  const def = getAction(id);
  if (!def || (!enabled && !def.always)) return null;
  const binding = keysOf(def, keymap)[0];
  return binding ? formatBinding(binding, isApple()).join(" ") : null;
}
