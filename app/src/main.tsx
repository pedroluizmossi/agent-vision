import "@/ui-log-install";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { api } from "@/api";
import { Notifications } from "@/components/Notifications";
import { queryClient } from "@/lib/daemon";
import { dropEarly } from "@/lib/early";
import { preloadScreens } from "@/lib/lazy-screen";
import { reportUiError } from "@/lib/ui-log";
import { revealWhenReady, warmCache } from "@/lib/opening";
import { loadOpeningScreen, router } from "@/router";
import "@/index.css";

// O token do desktop antes de montar: os WebSockets abrem já com ele.
// A tela que vai abrir também: ela entra já desenhada, sem passar pelo aviso de carregando.
await Promise.all([api.ready(), loadOpeningScreen(), warmCache(queryClient, 150)]);

createRoot(document.getElementById("root")!, {
  // A tela de erro pega este e a janela não fica sabendo. O React já escreve no console os que ninguém pega.
  onCaughtError: (error, { componentStack, errorBoundary }) => {
    console.error(error);
    reportUiError(error, componentStack, errorBoundary);
  },
}).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
      <Notifications />
    </QueryClientProvider>
  </StrictMode>,
);

// A página aparece de uma vez, já com os dados. O prazo é curto: as contas de uso demoram mais e já têm lugar na tela, e com o
// daemon ainda subindo entram os esqueletos.
void revealWhenReady(queryClient, 150);
setTimeout(dropEarly, 2_000);

// Depois da abertura, para não disputar com a primeira tela.
setTimeout(() => void preloadScreens(), 1_000);
