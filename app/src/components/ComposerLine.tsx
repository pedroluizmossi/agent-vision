import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon, TriangleAlertIcon } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Autonomy } from "@/api";
import { cx } from "@/lib/cx";

const AUTONOMIES: Autonomy[] = ["read_only", "edit", "full"];

/** A linha embaixo do campo, igual antes e depois do primeiro envio. Quebra entre itens, nunca no meio de um. */
export function ComposerLine({ children }: { children: ReactNode }) {
  return <div className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-0.5 px-1 text-xs tabular-nums">{children}</div>;
}

/** Escolha da linha: um menu com cara de texto. */
export function LineSelect({ label, title, value, items, onChange, placeholder, tone, icon }: {
  label: string;
  title?: string;
  value: string | null;
  items: { value: string; label: string; detail?: string }[];
  onChange: (value: string) => void;
  placeholder?: string;
  tone?: "warning" | "changed";
  icon?: ReactNode;
}) {
  return (
    <Select
      value={value}
      onValueChange={(next) => typeof next === "string" && onChange(next)}
      items={items.map((item) => ({ value: item.value, label: item.label }))}
      placeholder={placeholder}
    >
      <SelectTrigger
        aria-label={label}
        title={title}
        className={cx(
          "h-6 max-w-64 min-w-0 justify-start gap-1 border-transparent bg-transparent px-0 text-xs shadow-none",
          tone === "warning" ? "text-cancelled" : tone === "changed" ? "text-primary" : "text-muted-fg hover:text-fg focus-visible:text-fg",
        )}
      >
        {icon}
        <span className="min-w-0 truncate"><SelectValue /></span>
        <ChevronDownIcon aria-hidden className="size-3 shrink-0" />
      </SelectTrigger>
      <SelectContent>
        {items.map((item) => (
          <SelectItem key={item.value} value={item.value} aria-label={item.detail ? `${item.label}. ${item.detail}` : undefined}>
            <span className="flex flex-col">
              {item.label}
              {item.detail && <span className="text-muted-fg text-xs">{item.detail}</span>}
            </span>
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/** Autonomia do envio; sem `onChange`, só informa. A total carrega o próprio aviso. */
export function LineAutonomy({ value, changed, onChange }: {
  value: Autonomy;
  changed?: boolean;
  onChange?: (value: Autonomy) => void;
}) {
  const { t } = useTranslation();
  const full = value === "full";
  const name = (a: Autonomy) => (a === "full" ? t("composer.autonomyFull") : t(`delegate.autonomy.${a}`));
  const hint = t(`delegate.autonomyHint.${value}`);
  const icon = full ? <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" /> : null;
  if (!onChange) {
    return (
      <span title={hint} className={cx("inline-flex h-6 items-center gap-1", full && "text-cancelled")}>
        {icon}
        {name(value)}
        {full && <span className="sr-only">. {hint}</span>}
      </span>
    );
  }
  return (
    <LineSelect
      label={full ? t("composer.autonomyWarning", { hint }) : t("composer.autonomy")}
      title={hint}
      value={value}
      items={AUTONOMIES.map((a) => ({ value: a, label: name(a), detail: a === "full" ? t("delegate.autonomyHint.full") : undefined }))}
      onChange={(next) => onChange(next as Autonomy)}
      tone={full ? "warning" : changed ? "changed" : undefined}
      icon={icon}
    />
  );
}
