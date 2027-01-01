import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowDownIcon, ArrowUpIcon, CheckIcon, GripVerticalIcon } from "lucide-react";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Button } from "@ui-sdk/react/button";

/** O que aparece e em que ordem: marque para mostrar, arraste pela alça ou use as setas. */
export function ReorderList<T extends string>({ order, hidden, nameOf, onChange }: {
  order: T[];
  hidden: T[];
  nameOf: (id: T) => string;
  onChange: (next: { order: T[]; hidden: T[] }) => void;
}) {
  const { t } = useTranslation();
  const list = useRef<HTMLUListElement>(null);
  const [target, setTarget] = useState<T>();
  function rowAt(y: number) {
    const rows = Array.from(list.current?.children ?? []);
    return rows.findIndex(row => {
      const rect = row.getBoundingClientRect();
      return y >= rect.top && y < rect.bottom;
    });
  }
  function move(id: T, index: number) {
    const next = order.filter(item => item !== id);
    next.splice(index, 0, id);
    onChange({ order: next, hidden });
  }
  return (
    <ul ref={list} className="divide-line divide-y">
      {order.map((id, i) => {
        const name = nameOf(id);
        return (
          <li key={id} className={target === id ? "bg-primary/10 flex items-center" : "flex items-center"}>
            <span aria-hidden className="text-muted-fg touch-none cursor-grab py-2 pe-2 select-none active:cursor-grabbing"
              onPointerDown={e => {
                if (e.button === 0) e.currentTarget.setPointerCapture(e.pointerId);
              }}
              onPointerMove={e => {
                if (e.currentTarget.hasPointerCapture(e.pointerId)) setTarget(order[rowAt(e.clientY)]);
              }}
              onPointerUp={e => {
                const index = rowAt(e.clientY);
                if (e.currentTarget.hasPointerCapture(e.pointerId) && index >= 0 && index !== i) move(id, index);
              }}
              onLostPointerCapture={() => setTarget(undefined)}>
              <GripVerticalIcon aria-hidden className="size-4" />
            </span>
            <label className="flex flex-1 items-center gap-2">
              <Checkbox checked={!hidden.includes(id)} onCheckedChange={show => onChange({ order, hidden: show ? hidden.filter(item => item !== id) : [...hidden, id] })}><CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator></Checkbox>
              {name}
            </label>
            {([-1, 1] as const).map(delta => {
              const Icon = delta < 0 ? ArrowUpIcon : ArrowDownIcon;
              return <Button key={delta} disabled={!order[i + delta]} aria-label={t(delta < 0 ? "details.up" : "details.down", { name })}
                className="text-muted-fg size-7 border-transparent bg-transparent p-0 shadow-none" onClick={() => move(id, i + delta)}>
                <Icon aria-hidden />
              </Button>;
            })}
          </li>
        );
      })}
    </ul>
  );
}
