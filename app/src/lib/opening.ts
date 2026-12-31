import type { QueryClient } from "@tanstack/react-query";
import { api } from "@/api";
import { agentsQuery } from "@/lib/daemon/agents";
import { keys } from "@/lib/daemon/cache";
import { dashboardQuery, tasksQuery } from "@/lib/daemon/tasks";
import { hasEarly } from "@/lib/early";

// A abertura do app desktop: a página, transparente desde `public/boot.js`, aparece de uma vez e já com os dados.

const after = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** Põe no cache o que decide a forma da tela inicial, para o primeiro desenho já sair com ele. Só o que `boot.js` já pediu. */
export async function warmCache(qc: QueryClient, limitMs: number) {
  if (!hasEarly()) return;
  await Promise.race([
    Promise.all([
      qc.prefetchQuery({ queryKey: keys.projects, queryFn: api.projects }),
      qc.prefetchQuery(dashboardQuery),
      qc.prefetchQuery(agentsQuery),
      qc.prefetchInfiniteQuery(tasksQuery),
    ]),
    after(limitMs),
  ]);
}

/** O primeiro desenho do React. Ele vem numa tarefa própria, que pode rodar depois de um `setTimeout` pedido logo após o `render`. */
function drawn(): Promise<void> {
  const root = document.getElementById("root");
  if (!root || root.hasChildNodes()) return Promise.resolve();
  return new Promise((resolve) => {
    const observer = new MutationObserver(() => {
      observer.disconnect();
      resolve();
    });
    observer.observe(root, { childList: true });
  });
}

/**
 * Mostra a página quando as consultas do primeiro desenho responderam, ou no fim do prazo. As que o segundo desenho faz (o git de
 * cada projeto...) não contam: elas preenchem o que já tem lugar.
 */
export async function revealWhenReady(qc: QueryClient, limitMs: number) {
  const root = document.documentElement;
  if (!root.hasAttribute("data-av-opening")) return;
  await drawn();
  const limit = after(limitMs);
  // Os efeitos do primeiro desenho, que disparam as consultas.
  await after(0);
  const first = qc.getQueryCache().findAll({ fetchStatus: "fetching" });
  await Promise.race([limit, new Promise<void>((resolve) => {
    const check = () => {
      if (first.some((query) => query.state.fetchStatus === "fetching")) return;
      stop();
      resolve();
    };
    const stop = qc.getQueryCache().subscribe(check);
    check();
  })]);
  // O React desenha as respostas no próximo quadro. Sem quadros (janela escondida), vale o prazo.
  await after(0);
  await Promise.race([new Promise((resolve) => requestAnimationFrame(resolve)), after(100)]);
  root.removeAttribute("data-av-opening");
  // As linhas saem com o mesmo fade com que a tela entra (`index.css`).
  await after(200);
  document.querySelector(".av-opening")?.remove();
}
