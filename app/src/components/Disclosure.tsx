import type { ReactNode } from "react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronRightIcon } from "lucide-react";
import { cx } from "@/lib/cx";

/** Um trecho que abre e fecha, no lugar do `<details>`. Fechado, o conteúdo não é montado. */
export function Disclosure({ summary, className, triggerClassName = "p-0", open, onOpenChange, children }: {
  summary: ReactNode;
  /** Quem usa guarda o estado; sem ele, começa fechado e se guarda sozinho. */
  open?: boolean;
  className?: string;
  /** O texto e o espaçamento do título. */
  triggerClassName?: string;
  onOpenChange?: (open: boolean) => void;
  children: ReactNode;
}) {
  return (
    <Collapsible className={className} open={open} onOpenChange={onOpenChange}>
      <CollapsibleTrigger className={cx(
        "group/disclosure flex h-auto w-full min-w-0 cursor-pointer justify-start gap-2 border-0 bg-transparent text-start whitespace-normal shadow-none",
        triggerClassName,
      )}>
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 transition-transform group-data-open/disclosure:rotate-90 motion-reduce:transition-none" />
        {summary}
      </CollapsibleTrigger>
      <CollapsiblePanel>{children}</CollapsiblePanel>
    </Collapsible>
  );
}
