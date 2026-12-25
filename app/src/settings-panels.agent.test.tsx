import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { api, type SystemInfo } from "@/api";
import { ConversationPanels } from "@/components/settings/ConversationPanels";
import i18n from "@/lib/i18n";

test("a opção de painéis vale para todo o sistema e mostra o que o daemon guardou", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "system").mockResolvedValue({ panels: false } as SystemInfo);
  const save = vi.spyOn(api, "savePanels").mockResolvedValue({ enabled: true });
  render(<QueryClientProvider client={new QueryClient()}><ConversationPanels /></QueryClientProvider>);
  const option = await screen.findByRole("switch", { name: "Deixar os agents montarem painéis" });
  await waitFor(() => expect(option.getAttribute("aria-checked")).toBe("false"));
  fireEvent.click(option);
  await waitFor(() => expect(save.mock.calls[0]?.[0]).toBe(true));
  await waitFor(() => expect(option.getAttribute("aria-checked")).toBe("true"));
});
