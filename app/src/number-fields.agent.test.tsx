// Campos numéricos não podem comer o que a pessoa está digitando: "1.0" é o meio do caminho até "1.05".
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { PluginConfigForm } from "@/components/settings/PluginConfigForm";
import { ToolFields } from "@/components/workflows/ToolFields";
import i18n from "@/lib/i18n";

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
});

afterEach(() => {
  vi.restoreAllMocks();
});

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

test("o campo numérico de um plugin não perde o zero depois da vírgula", async () => {
  vi.spyOn(api, "pluginConfig").mockResolvedValue({ schema: { fields: [{ key: "limite", label: "Limite", type: "number" }] }, values: {} });
  const save = vi.spyOn(api, "savePluginConfig").mockResolvedValue({ schema: null, values: {} });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(<QueryClientProvider client={client}><PluginConfigForm id="meu-plugin" name="Meu plugin" active={false} /></QueryClientProvider>);
  const limit = (await screen.findByRole("spinbutton", { name: "Limite" })) as HTMLInputElement;
  for (const text of ["1", "1.", "1.0"]) type(limit, text);
  expect(limit.value).toBe("1.0");
  type(limit, "1.05");
  expect(limit.value).toBe("1.05");
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await vi.waitFor(() => expect(save).toHaveBeenCalledWith("meu-plugin", { limite: 1.05 }));
});

function ToolStep({ onInputs }: { onInputs: (inputs: Record<string, unknown>) => void }) {
  const [inputs, setInputs] = useState<Record<string, unknown>>({});
  return (
    <ToolFields
      step={{ index: 0, id: "a", label: "a", type: "tool", line: 1, fields: { tool: "x__limitar", inputs } }}
      refs={[]}
      set={() => {}}
      setInput={(key, value) => {
        const next = { ...inputs, [key]: value };
        setInputs(next);
        onInputs(next);
      }}
    />
  );
}

test("o argumento numérico de um passo de plugin não perde o zero depois da vírgula", async () => {
  vi.spyOn(api, "workflowTools").mockResolvedValue({
    tools: [{ name: "x__limitar", description: "Limita.", inputSchema: { type: "object", required: ["taxa"], properties: { taxa: { type: "number" } } } }],
    skipped: [],
  });
  const onInputs = vi.fn();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(<QueryClientProvider client={client}><ToolStep onInputs={onInputs} /></QueryClientProvider>);
  const rate = (await screen.findByRole("textbox", { name: "taxa" })) as HTMLTextAreaElement;
  for (const text of ["1", "1.", "1.0"]) type(rate, text);
  expect(rate.value).toBe("1.0");
  type(rate, "1.05");
  expect(rate.value).toBe("1.05");
  expect(onInputs).toHaveBeenLastCalledWith({ taxa: 1.05 });
});
