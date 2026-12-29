/**
 * A área de rolagem em volta de `inside`, com a leitura longe do fim. O jsdom não tem layout: aqui são 1000 px de
 * conversa numa área de 200 px, e o fim fica em 800.
 */
export function scrolledUp(inside: HTMLElement): HTMLElement {
  let area = inside.parentElement;
  while (area && getComputedStyle(area).overflowY !== "auto" && getComputedStyle(area).overflowY !== "scroll") area = area.parentElement;
  if (!area) throw new Error("sem área de rolagem em volta do elemento");
  Object.defineProperties(area, { scrollHeight: { value: 1000 }, clientHeight: { value: 200 } });
  const el = area;
  el.scrollTo = ((to: ScrollToOptions) => { el.scrollTop = to.top!; }) as typeof el.scrollTo;
  el.scrollTop = 100;
  return el;
}
