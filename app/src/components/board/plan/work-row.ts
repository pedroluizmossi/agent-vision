/** O controle que abre o item na visão atual (a linha do Plano, ou um cartão com `data-work-item`). */
export function workRow(id: string): HTMLElement | undefined {
  return [...document.querySelectorAll<HTMLElement>("[data-work-item]")].find((row) => row.dataset.workItem === id);
}
