import { useState, type ReactNode } from "react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronRightIcon, type LucideIcon } from "lucide-react";
import type { DetailSection } from "@/lib/detail-layout";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";

export function useDetailOpen(id: DetailSection, initial = true) {
  const { detailLayout, detailRemember } = useUserSettings();
  const update = useUpdateUserSettings();
  const { expanded } = detailLayout;
  const [local, setLocal] = useState<{ open: boolean; layout: typeof expanded }>();
  const localOpen = local?.layout === expanded ? local.open : undefined;
  const open = (detailRemember ? expanded[id] : localOpen) ?? initial;
  return {
    open,
    onOpenChange(next: boolean) {
      if (!detailRemember) setLocal({ open: next, layout: expanded });
      else update({ detailLayout: { ...detailLayout, expanded: { ...expanded, [id]: next } } });
    },
  };
}

export function DetailGroup({ id, label, icon: Icon, children, summary, initial }: {
  id: DetailSection; label: string; icon: LucideIcon; children: ReactNode; summary?: ReactNode; initial?: boolean;
}) {
  const state = useDetailOpen(id, initial ?? true);
  return (
    <section aria-label={label}>
      <Collapsible {...state}>
        <h3>
          <CollapsibleTrigger className="text-muted-fg hover:text-fg hover:bg-[var(--av-hover-surface)] group flex h-auto min-h-7 w-full justify-start gap-2 rounded-sm border-0 bg-transparent px-1 text-[11px] font-semibold tracking-wider whitespace-normal uppercase shadow-none text-start">
            <Icon aria-hidden className="size-3.5 shrink-0 opacity-80" />
            {label}
            <span className="text-muted-fg ms-auto flex min-w-0 flex-wrap items-center justify-end gap-x-1 text-xs font-normal tracking-normal normal-case tabular-nums">{summary}</span>
            <ChevronRightIcon aria-hidden className="text-muted-fg size-3.5 shrink-0 group-aria-expanded:rotate-90" />
          </CollapsibleTrigger>
        </h3>
        <CollapsiblePanel>
          <div className="flex flex-col gap-2 pt-2">{children}</div>
        </CollapsiblePanel>
      </Collapsible>
    </section>
  );
}
