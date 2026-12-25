import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { api } from "@/api";
import { Notifications } from "@/components/Notifications";
import { queryClient } from "@/lib/daemon";
import { preloadScreens } from "@/lib/lazy-screen";
import { router } from "@/router";
import "@/index.css";

// O token do desktop antes de montar: os WebSockets abrem já com ele.
await api.ready();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
      <Notifications />
    </QueryClientProvider>
  </StrictMode>,
);

// Depois da abertura, para não disputar com a primeira tela.
setTimeout(() => void preloadScreens(), 1_000);
