// Se alguém está olhando esta janela, para o daemon ler menos do GitHub e das outras fontes quando não há ninguém (ADR 0107).

/** Visível mas sem uso por este tempo, a janela deixa de contar: uma tela esquecida aberta não gasta consultas. */
export const AWAY_MS = 10 * 60_000;
const CHECK_MS = 60_000;
const USES = ["pointermove", "pointerdown", "keydown", "wheel", "focus"] as const;

export type Presence = {
  looking: () => boolean;
  stop: () => void;
};

/** Chama `changed` quando a pessoa passa a olhar a janela ou deixa de olhar. Quem abre a janela já está olhando. */
export function watchPresence(changed: (looking: boolean) => void): Presence {
  let used = Date.now();
  const now = () => document.visibilityState === "visible" && Date.now() - used < AWAY_MS;
  let looking = now();
  const check = () => {
    if (now() === looking) return;
    looking = !looking;
    changed(looking);
  };
  const use = () => {
    used = Date.now();
    if (!looking) check();
  };
  const visibility = () => {
    if (document.visibilityState === "visible") used = Date.now();
    check();
  };
  const timer = setInterval(check, CHECK_MS);
  for (const event of USES) window.addEventListener(event, use, { passive: true, capture: true });
  document.addEventListener("visibilitychange", visibility);
  return {
    looking: () => looking,
    stop: () => {
      clearInterval(timer);
      for (const event of USES) window.removeEventListener(event, use, { capture: true });
      document.removeEventListener("visibilitychange", visibility);
    },
  };
}
