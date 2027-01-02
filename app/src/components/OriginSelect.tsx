import { useTranslation } from "react-i18next";
import { UserRoundIcon } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { cx } from "@/lib/cx";
import { ORIGINS, type Origin } from "@/lib/origin";

const ALL = "all";

/** O filtro "Quem pediu", igual na busca, nas listas, no índice da conversa e no uso. */
export function OriginSelect({ value, onChange, options = ORIGINS, className }: {
  value: Origin | undefined;
  onChange: (value: Origin | undefined) => void;
  /** Só as que existem ali, quando quem mostra sabe quais são. */
  options?: readonly Origin[];
  className?: string;
}) {
  const { t } = useTranslation();
  const items = [{ value: ALL, label: t("origin.all") }, ...options.map((origin) => ({ value: origin as string, label: t(`origin.${origin}`) }))];
  return (
    <Select value={value ?? ALL} onValueChange={(next) => onChange(ORIGINS.find((origin) => origin === next))} items={items}>
      <SelectTrigger aria-label={t("origin.label")} title={t("origin.label")} className={cx("min-w-36 justify-between", className)}>
        <UserRoundIcon aria-hidden className="text-muted-fg size-3.5" />
        <SelectValue />
      </SelectTrigger>
      <SelectContent>{items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
    </Select>
  );
}
