import { Suspense, lazy, useState, type ComponentType, type JSX, type ReactNode } from "react";

type Load = () => Promise<unknown>;

const waiting: Load[] = [];

/**
 * Uma tela que carrega sob demanda. Já carregada, ela entra direto, sem `Suspense`: depois de mostrar o
 * `fallback`, o React segura a troca por 300 ms, mesmo com o código pronto. `preload: false` é para a tela que
 * traz uma biblioteca pesada (o terminal), que só carrega quando alguém a abre.
 */
export function lazyScreen<P extends object>(
  load: () => Promise<ComponentType<P>>,
  { fallback, preload = true }: { fallback: ReactNode; preload?: boolean },
) {
  let ready: ComponentType<P> | null = null;
  const fetchScreen = async () => (ready = await load());
  if (preload) waiting.push(fetchScreen);
  // O `lazy` guarda a falha para sempre: um novo entra no lugar, para "Tentar de novo" carregar outra vez.
  const makeLazy = () => lazy(async () => {
    try {
      return { default: await fetchScreen() };
    } catch (error) {
      current = makeLazy();
      throw error;
    }
  });
  let current = makeLazy();
  function Screen(props: P) {
    // Decidido na montagem: a tela que abriu carregando não é remontada quando o código chega.
    const [Ready] = useState(() => ready);
    const [Lazy] = useState(() => current);
    if (Ready) return <Ready {...props} />;
    return (
      <Suspense fallback={fallback}>
        <Lazy {...(props as P & JSX.IntrinsicAttributes)} />
      </Suspense>
    );
  }
  // Para quem sabe que vai abri-la: com o código pronto antes da montagem, o `fallback` não aparece.
  Screen.load = async () => {
    if (!ready) await fetchScreen();
  };
  return Screen;
}

/** Espera o app ficar ocioso; o prazo garante a vez mesmo com um agent escrevendo sem parar. */
const idle = () => new Promise<void>((resolve) => {
  if (typeof requestIdleCallback === "function") requestIdleCallback(() => resolve(), { timeout: 2_000 });
  else setTimeout(resolve, 200);
});

/** Carrega as telas em segundo plano, uma por vez, depois de o app abrir. */
export async function preloadScreens() {
  for (let load = waiting.shift(); load; load = waiting.shift()) {
    await idle();
    // Falhou (sem rede, versão trocada)? A tela tenta de novo e mostra o erro quando alguém a abre.
    await load().catch(() => {});
  }
}
