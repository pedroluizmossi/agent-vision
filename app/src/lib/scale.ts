/**
 * Quanto um elemento aparece maior ou menor na tela do que no layout: o zoom do Canvas do Ao vivo. `getBoundingClientRect` mede com
 * essa escala, e `scrollTop` e as larguras do CSS, sem ela. Perto de 1 é arredondamento do `offsetWidth`.
 */
export function scaleOf(el: HTMLElement): number {
  const scale = el.offsetWidth ? el.getBoundingClientRect().width / el.offsetWidth : 1;
  return !scale || Math.abs(scale - 1) < 0.01 ? 1 : scale;
}
