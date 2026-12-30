// Filtros e títulos das faixas do mural.

import { Select, SelectTrigger, SelectValue, SelectContent, SelectItem } from "@ui-sdk/react/select";
import type { ReactNode } from "react";
import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { PlainButton } from "@/components/PlainButton";

export function WallSelect({ name, label, value, options, change }: {
  /** O que o seletor filtra (o nome acessível); `label` é a opção "todos". */
  name: string; label: string; value: string; options: { value: string; label: string }[]; change: (v: string) => void;
}) {
  const items = [{ value: "", label }, ...options];
  return (
    <Select value={value} onValueChange={(v) => change(v ?? "")} items={items}>
      <SelectTrigger aria-label={name} title={name} className="max-w-52 text-xs"><SelectValue /></SelectTrigger>
      <SelectContent>
        {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

/** Título de uma faixa do mural; clicar recolhe ou mostra os cartões dela. */
export function SectionTitle({ id, open, onToggle, children }: { id: string; open: boolean; onToggle: () => void; children: ReactNode }) {
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <h2 id={id} className="text-muted-fg text-xs font-medium">
      <PlainButton aria-expanded={open} onClick={onToggle} className="hover:text-fg flex items-center gap-1.5">
        <Chevron aria-hidden className="size-3.5" /> {children}
      </PlainButton>
    </h2>
  );
}
