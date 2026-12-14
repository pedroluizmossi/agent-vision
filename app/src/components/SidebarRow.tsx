// A linha da barra de projetos, igual para tarefas, conversas e sessões: o indicador de estado ou a marca (quando
// a fonte tem esse dado), o título em até duas linhas, o que vem entre eles (etiquetas, avisos) e uma linha compacta
// de metadados. Quem chama decide o elemento de fora (opção da lista, botão) e o estado verdadeiro de cada fonte.
import type { ReactNode } from "react";
import { cx } from "@/lib/cx";

export function SidebarRow({ mark, title, extra, meta, metaClassName, after }: {
  mark?: ReactNode;
  title: ReactNode;
  /** Entre o título e os metadados. */
  extra?: ReactNode;
  meta: ReactNode;
  /** Classes da linha de metadados, quando ela quebra ou corta de outro jeito. */
  metaClassName?: string;
  /** Depois dos metadados (a ação em andamento da sessão). */
  after?: ReactNode;
}) {
  return (
    <span className="av-sidebar-content flex w-full min-w-0 flex-col gap-0.5">
      <span className="flex min-w-0 items-start gap-2">
        {mark}
        <span className="av-sidebar-title min-w-0 flex-1 text-sm leading-snug font-medium">{title}</span>
      </span>{" "}
      {extra}
      <span className={cx("av-sidebar-meta text-muted-fg flex min-w-0 items-center gap-1.5 text-xs", metaClassName)}>{meta}</span>{" "}
      {after}
    </span>
  );
}
