import type { ComponentType } from "react";
import { createPortal } from "react-dom";

/** O espaço que o que está sendo arrastado vai ocupar na tela. */
export const DROP_PREVIEW = "border-primary bg-primary/15 pointer-events-none z-40 rounded-md border-2 border-dashed";

/** O que está sendo arrastado, junto do ponteiro, e para onde vai (`target`). */
export function DragGhost({ icon: Icon, label, target, x, y }: {
  icon: ComponentType<{ className?: string; "aria-hidden"?: boolean }>;
  label: string;
  target?: string | null;
  x: number;
  y: number;
}) {
  return createPortal(
    <div aria-hidden data-drag-preview className="border-line bg-bg text-fg pointer-events-none fixed top-0 left-0 z-50 flex max-w-80 items-center gap-2 rounded-md border px-2 py-1.5 text-xs shadow-md"
      // À direita do ponteiro, ou à esquerda dele quando não cabe.
      style={{ transform: `translate(${x}px, ${y}px) translate(${x > window.innerWidth / 2 ? "calc(-100% - 12px)" : "14px"}, -50%)` }}>
      <Icon aria-hidden className="size-4 shrink-0" />
      <span className="truncate font-medium">{label}</span>
      {target && <span className="text-primary shrink-0">{target}</span>}
    </div>,
    document.body,
  );
}
