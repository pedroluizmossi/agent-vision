import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { Toast, ToastClose, ToastDescription, ToastRegion, ToastTitle } from "@ui-sdk/react/toast";
import { XIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api } from "@/api";
import { queryClient } from "@/lib/daemon";
import { preloadScreens } from "@/lib/lazy-screen";
import { router } from "@/router";
import "@/index.css";

function Notifications() {
  const { t } = useTranslation();
  return (
    <ToastRegion side="top" align="end" aria-label={t("toast.region")}>
      {() => (
        <Toast>
          <ToastTitle />
          <ToastDescription />
          <ToastClose aria-label={t("toast.close")}>
            <XIcon className="size-4" aria-hidden="true" />
          </ToastClose>
        </Toast>
      )}
    </ToastRegion>
  );
}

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
