import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Autonomy } from "@/api";
import { AUTONOMIES } from "@/lib/autonomy";
import { cx } from "@/lib/cx";

/**
 * A linha embaixo do campo, igual antes e depois do primeiro envio. Quebra entre itens, nunca no meio de um. Com `single`,
 * só quebra no campo estreito: no largo fica numa linha, e quem cede espaço é o item `flexible`.
 */
export function ComposerLine({ children, single = false }: { children: ReactNode; single?: boolean }) {
  return (
    <div className="@container">
      <div className={cx("text-muted-fg/90 flex flex-wrap items-center gap-x-3 gap-y-0.5 px-2 pt-0.5 text-[11px] tabular-nums", single && "@2xl:flex-nowrap")}>{children}</div>
    </div>
  );
}

/** Escolha da linha: um menu com cara de texto. Item desabilitado mostra o motivo no `detail`. */
export function LineSelect({ label, title, value, items, onChange, placeholder, tone, icon, disabled, flexible }: {
  label: string;
  title?: string;
  value: string | null;
  items: { value: string; label: string; detail?: string; disabled?: boolean }[];
  onChange: (value: string) => void;
  placeholder?: string;
  tone?: "warning" | "changed";
  icon?: ReactNode;
  disabled?: boolean;
  /** Numa linha `single`, encurta antes dos outros itens. */
  flexible?: boolean;
}) {
  return (
    <Select
      value={value}
      onValueChange={(next) => typeof next === "string" && onChange(next)}
      items={items.map((item) => ({ value: item.value, label: item.label, ...(item.disabled ? { disabled: true } : {}) }))}
      placeholder={placeholder}
    >
      <SelectTrigger
        aria-label={label}
        title={title}
        disabled={disabled}
        className={cx(
          "h-6 max-w-64 justify-start gap-1 border-transparent bg-transparent px-0 text-xs shadow-none",
          // Alto assim, os outros não perdem nem a fração de pixel que já poria reticências neles.
          flexible ? "min-w-24 shrink-[99999]" : "min-w-0",
          tone === "warning" ? "text-cancelled" : tone === "changed" ? "text-primary" : "text-muted-fg hover:text-fg focus-visible:text-fg",
        )}
      >
        {icon}
        <span className="min-w-0 truncate"><SelectValue /></span>
        <ChevronDownIcon aria-hidden className="size-3 shrink-0" />
      </SelectTrigger>
      <SelectContent>
        {items.map((item) => (
          <SelectItem
            key={item.value}
            value={item.value}
            disabled={item.disabled}
            aria-label={item.detail ? `${item.label}. ${item.detail}` : undefined}
          >
            <span className="flex flex-col">
              {item.label}
              {item.detail && <span className="text-muted-fg max-w-80 text-xs whitespace-normal">{item.detail}</span>}
            </span>
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/** Autonomia do envio; sem `onChange`, só informa. */
export function LineAutonomy({ value, changed, onChange }: {
  value: Autonomy;
  changed?: boolean;
  onChange?: (value: Autonomy) => void;
}) {
  const { t } = useTranslation();
  const name = (a: Autonomy) => t(`delegate.autonomy.${a}`);
  const hint = t(`delegate.autonomyHint.${value}`);
  if (!onChange) return <span title={hint} className="inline-flex h-6 items-center">{name(value)}</span>;
  return (
    <LineSelect
      label={t("composer.autonomy")}
      title={hint}
      value={value}
      items={AUTONOMIES.map((a) => ({ value: a, label: name(a), detail: t(`delegate.autonomyHint.${a}`) }))}
      onChange={(next) => onChange(next as Autonomy)}
      tone={changed ? "changed" : undefined}
    />
  );
}
