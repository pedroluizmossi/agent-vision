import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { api, type PluginPanelData } from "@/api";
import { PluginPanel } from "@/components/PluginActions";
import i18n from "@/lib/i18n";

beforeAll(async () => { await i18n.changeLanguage("pt-BR"); });
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const data: PluginPanelData = {
  text: "", fields: {}, blocks: [
    { type: "form", id: "novo", label: "Adicionar", inline: true, inputs: [{ id: "texto", label: "Nova tarefa", required: true }] },
  ],
};

test("o formulário em linha de um plugin não perde o que foi escrito quando o envio falha", async () => {
  const action = vi.spyOn(api, "pluginAction").mockRejectedValueOnce(new Error("o plugin não respondeu"))
    .mockResolvedValue(data);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PluginPanel data={data} plugin="todo" action="lista" screen />
    </QueryClientProvider>,
  );
  const field = await screen.findByLabelText<HTMLInputElement>("Nova tarefa", {}, { timeout: 5000 });
  fireEvent.change(field, { target: { value: "Comprar pão" } });
  fireEvent.click(screen.getByRole("button", { name: "Adicionar" }));
  expect((await screen.findByRole("alert")).textContent).toBe("o plugin não respondeu");
  expect(screen.getByLabelText<HTMLInputElement>("Nova tarefa").value).toBe("Comprar pão");

  // Quando dá certo, o campo esvazia para o próximo.
  fireEvent.click(screen.getByRole("button", { name: "Adicionar" }));
  await waitFor(() => expect(screen.getByLabelText<HTMLInputElement>("Nova tarefa").value).toBe(""));
  expect(action).toHaveBeenLastCalledWith("todo", "lista", undefined, true, { id: "novo", values: { texto: "Comprar pão" } });
});
