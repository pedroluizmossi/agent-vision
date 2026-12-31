// Onde uma regra vale: em tudo ou só no projeto da conversa. O mesmo seletor no "Valer sempre" e no "Lembrar disto".
import { useTranslation } from "react-i18next";
import { ChevronDownIcon } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Project, RuleOwner } from "@/api";
import { EVERYWHERE } from "@/lib/rules";

export function OwnerSelect({ project, value, onChange, disabled }: {
  /** O projeto da conversa; sem ele, só "em tudo". */
  project: Project | undefined;
  value: RuleOwner;
  onChange: (owner: RuleOwner) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const items = [
    { value: "everywhere", label: t("rules.where.everywhere") },
    ...(project ? [{ value: "project", label: t("rules.where.project", { name: project.name }) }] : []),
  ];
  return (
    <div className="text-muted-fg flex min-w-0 items-center gap-1.5 text-xs">
      <span aria-hidden>{t("rules.where")}</span>
      <Select
        value={value.kind === "project" && project ? "project" : "everywhere"}
        onValueChange={(next) => onChange(next === "project" && project ? { kind: "project", id: project.id } : EVERYWHERE)}
        items={items}
      >
        <SelectTrigger aria-label={t("rules.where")} disabled={disabled} className="text-fg h-7 max-w-64 min-w-0 justify-between gap-1 px-2 text-xs">
          <span className="min-w-0 truncate"><SelectValue /></span>
          <ChevronDownIcon aria-hidden className="size-3 shrink-0" />
        </SelectTrigger>
        <SelectContent>
          {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
        </SelectContent>
      </Select>
    </div>
  );
}
