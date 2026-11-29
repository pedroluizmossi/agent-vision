import type { ReactNode } from "react";

/**
 * Moldura de um painel nas Configurações, igual à dos blocos de linhas: título e descrição em cima e o
 * conteúdo numa caixa com borda.
 */
export function PanelBlock({ id, title, description, children }: {
  id: string;
  title: ReactNode;
  description?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section aria-labelledby={id} className="flex min-w-0 flex-col gap-2">
      <div className="flex flex-col gap-0.5">
        <h3 id={id} className="text-sm font-medium">{title}</h3>
        {description && <p className="text-muted-fg text-xs">{description}</p>}
      </div>
      <div className="border-line flex min-w-0 flex-col gap-3 rounded-lg border p-4">{children}</div>
    </section>
  );
}
