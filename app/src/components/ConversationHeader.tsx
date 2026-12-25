// O cabeçalho de uma conversa, igual na tarefa, no chat e na sessão local: na mesma ordem, o que identifica
// (`lead`: o agent), o título, o estado quando houver, as ações frequentes e, por último, os botões de exibição
// (arquivos, detalhes). Em largura estreita o título guarda uma largura mínima e as ações descem juntas para a
// linha de baixo, alinhadas ao fim; nada some.
import type { ReactNode } from "react";
import { cx } from "@/lib/cx";

/** Os botões de exibição do cabeçalho (arquivos, detalhes): só o ícone, com o rótulo acessível. */
export const HEADER_ICON_BUTTON = "text-muted-fg hover:text-fg size-8 border-transparent bg-transparent p-0 shadow-none aria-expanded:text-fg";

export function ConversationHeader({ top, lead, title, status, actions, view, dense = false, className, children }: {
  /** Acima da linha (a trilha do trabalho da tarefa). */
  top?: ReactNode;
  lead?: ReactNode;
  /** O título (um `h1` na tela cheia) e o que mexe nele, como renomear. */
  title: ReactNode;
  status?: ReactNode;
  actions?: ReactNode;
  view?: ReactNode;
  /** A barra fina do chat e do painel inferior; sem ela, o cabeçalho da tela cheia. */
  dense?: boolean;
  className?: string;
  /** O que vem abaixo da linha (avisos, trilha). */
  children?: ReactNode;
}) {
  return (
    <header data-ui="header" className={cx(
      "border-line flex min-h-0 flex-col border-b",
      dense ? "text-muted-fg gap-1 px-4 py-1.5 text-xs" : "gap-2 overflow-y-auto overscroll-y-contain px-4 py-2 md:px-6",
      className,
    )}>
      {top}
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <div className={cx("flex min-w-0 flex-wrap items-center gap-y-1", dense ? "flex-[1_1_12rem] gap-x-3" : "flex-[1_1_20rem] gap-x-2.5")}>
          {lead}
          {title}
          {status}
        </div>
        {(actions || view) && (
          <div className="ms-auto flex flex-wrap items-center justify-end gap-2">
            {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
            {view && <div className="flex items-center gap-0.5">{view}</div>}
          </div>
        )}
      </div>
      {children}
    </header>
  );
}
