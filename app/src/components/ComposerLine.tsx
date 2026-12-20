import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon, TriangleAlertIcon } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Autonomy } from "@/api";
import { AUTONOMIES, type AskBlock } from "@/lib/autonomy";
import { cx } from "@/lib/cx";

/** A linha embaixo do campo, igual antes e depois do primeiro envio. Quebra entre itens, nunca no meio de um. */
export function ComposerLine({ children }: { children: ReactNode }) {
  return <div className="text-muted-fg/90 flex flex-wrap items-center gap-x-3 gap-y-0.5 px-2 pt-0.5 text-[11px] tabular-nums">{children}</div>;
}

/** Escolha da linha: um menu com cara de texto. Item desabilitado mostra o motivo no `detail`. */
export function LineSelect({ label, title, value, items, onChange, placeholder, tone, icon }: {
  label: string;
  title?: string;
  value: string | null;
  items: { value: string; label: string; detail?: string; disabled?: boolean }[];
  onChange: (value: string) => void;
  placeholder?: string;
  tone?: "warning" | "changed";
  icon?: ReactNode;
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
          <SelectItem
            key={item.value}
            value={item.value}
            disabled={item.disabled}
            aria-label={item.detail ? `${item.label}. ${item.detail}` : undefined}
          >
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

/**
 * Autonomia do envio; sem `onChange`, só informa. A total carrega o próprio aviso. `askBlocked`: por que "Perguntar"
 * não vale aqui; a opção continua na lista, desabilitada e com o motivo.
 */
export function LineAutonomy({ value, changed, onChange, askBlocked }: {
  value: Autonomy;
  changed?: boolean;
  onChange?: (value: Autonomy) => void;
  askBlocked?: AskBlock | null;
}) {
  const { t } = useTranslation();
  const full = value === "full";
  // "Perguntar" escolhido onde não vale: o envio será recusado pelo daemon; o aviso diz por quê antes.
  const blockedAsk = value === "ask" && askBlocked != null;
  const warn = full || blockedAsk;
  const name = (a: Autonomy) => (a === "full" ? t("composer.autonomyFull") : t(`delegate.autonomy.${a}`));
  const hint = blockedAsk ? t(`autonomy.askBlocked.${askBlocked}`) : t(`delegate.autonomyHint.${value}`);
  const icon = warn ? <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" /> : null;
  if (!onChange) {
    return (
      <span title={hint} className={cx("inline-flex h-6 items-center gap-1", full && "text-cancelled")}>
        {icon}
        {name(value)}
        {full && <span className="sr-only">. {hint}</span>}
      </span>
    );
  }
  const detail = (a: Autonomy) =>
    a === "full" ? t("delegate.autonomyHint.full")
    : a === "ask" ? (askBlocked ? t(`autonomy.askBlocked.${askBlocked}`) : t("delegate.autonomyHint.ask"))
    : undefined;
  return (
    <LineSelect
      label={warn ? t("composer.autonomyWarning", { hint }) : t("composer.autonomy")}
      title={hint}
      value={value}
      items={AUTONOMIES.map((a) => ({ value: a, label: name(a), detail: detail(a), disabled: a === "ask" && askBlocked != null }))}
      onChange={(next) => onChange(next as Autonomy)}
      tone={warn ? "warning" : changed ? "changed" : undefined}
      icon={icon}
    />
  );
}
