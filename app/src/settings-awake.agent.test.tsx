import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AwakeStatus } from "@/api";
import { AwakePanel } from "@/components/settings/AwakePanel";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import { searchSettings } from "@/lib/settings-registry";
import i18n from "@/lib/i18n";

const status = (rest: Partial<AwakeStatus> = {}): AwakeStatus =>
  ({ settings: { enabled: true, on_battery: false }, state: "idle", reason: null, ...rest });
const show = () => render(<QueryClientProvider client={new QueryClient()}><AwakePanel /></QueryClientProvider>);
const MAIN = "Não deixar o computador dormir com agent trabalhando";
const checked = (name: string) => screen.getByRole("switch", { name }).getAttribute("aria-checked");

beforeEach(() => i18n.changeLanguage("pt-BR"));
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

test("mostra o estado de agora e salva cada chave na hora", async () => {
  vi.spyOn(api, "awake").mockResolvedValue(status({ state: "battery" }));
  const save = vi.spyOn(api, "saveAwake").mockImplementation(async (settings) =>
    status({ settings, state: !settings.enabled ? "off" : settings.on_battery ? "holding" : "battery" }));
  show();
  expect((await screen.findByRole("status")).textContent).toContain("está na bateria e pode dormir");
  expect([checked(MAIN), checked("Também na bateria")]).toEqual(["true", "false"]);

  fireEvent.click(screen.getByRole("switch", { name: "Também na bateria" }));
  expect(await screen.findByText(/o computador não vai dormir/)).toBeTruthy();
  expect(save).toHaveBeenLastCalledWith({ enabled: true, on_battery: true });

  fireEvent.click(screen.getByRole("switch", { name: MAIN }));
  expect(await screen.findByText(/pode dormir mesmo com agent trabalhando/)).toBeTruthy();
  expect(save).toHaveBeenLastCalledWith({ enabled: false, on_battery: true });
  expect(screen.queryByRole("switch", { name: "Também na bateria" })).toBeNull();
});

test("o estado muda sozinho com a tela aberta", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const read = vi.spyOn(api, "awake").mockResolvedValue(status());
  show();
  expect(await screen.findByText(/nenhum agent trabalhando/)).toBeTruthy();
  read.mockResolvedValue(status({ state: "holding" }));
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(await screen.findByText(/o computador não vai dormir/)).toBeTruthy();
});

test("sem como pedir ao sistema, diz que não está disponível e o motivo", async () => {
  vi.spyOn(api, "awake").mockResolvedValue(status({ state: "unavailable", reason: "o systemd-inhibit não está instalado" }));
  show();
  const line = await screen.findByRole("status");
  expect(line.textContent).toContain("Não disponível neste sistema");
  expect(line.textContent).toContain("systemd-inhibit não está instalado");
});

test("a gravação que falhou aparece e a chave volta ao que está salvo", async () => {
  vi.spyOn(api, "awake").mockResolvedValue(status());
  vi.spyOn(api, "saveAwake").mockRejectedValue(new Error("banco ocupado"));
  show();
  await screen.findByRole("status");
  fireEvent.click(screen.getByRole("switch", { name: MAIN }));
  expect((await screen.findByRole("alert")).textContent).toBe("banco ocupado");
  expect(checked(MAIN)).toBe("true");
});

test("a busca acha a opção por dormir e por bateria, e o painel existe", () => {
  for (const word of ["dormir", "bateria"]) {
    expect(searchSettings(word, i18n.getFixedT("pt-BR")).map((s) => s.id)).toContain("awake");
  }
  expect(SETTINGS_PANELS.awake).toBeDefined();
});
