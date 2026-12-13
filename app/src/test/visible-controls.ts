// O snapshot também traz resumos de paginação (more) e seções fechadas (closed).
// Nenhum dos dois representa um controle da tela. Um controle sem nome continua no teste.
export function visibleControl(entry: { component: string; offPage?: boolean }) {
  return !entry.offPage && entry.component !== "more" && entry.component !== "closed";
}
