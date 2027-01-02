import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type AppSettings } from "@/api";
import { appSettingsChanged, onAppSettingsChanged, settingsAccess } from "@/lib/app-settings";

vi.unmock("@/lib/app-settings");

const state: AppSettings = { saved: true, settings: { theme: "dark" }, version: "v1", wallpaper: null };

afterEach(() => vi.restoreAllMocks());

test("merge manda só os campos, e fill pede para não passar por cima", async () => {
  const save = vi.spyOn(api, "saveAppSettings").mockResolvedValue(state);
  await expect(settingsAccess().merge({ theme: "dark" })).resolves.toEqual(state);
  expect(save).toHaveBeenLastCalledWith({ theme: "dark" });
  await settingsAccess().fill({ accent: "pink" });
  expect(save).toHaveBeenLastCalledWith({ accent: "pink" }, true);
});

test.each([
  ["sem resposta", new Error("Failed to fetch"), "offline"],
  ["daemon de antes da rota", new ApiError("não existe", 404), "offline"],
  ["sem credencial", new ApiError("token", 401), "offline"],
  ["valor recusado", new ApiError("nome inválido", 400, "invalid"), "invalid"],
  ["corpo grande demais", new ApiError("grande", 413), "invalid"],
  ["JSON que o daemon não aceita", new ApiError("surrogate", 422), "invalid"],
  ["proxy do Vite sem o daemon", new ApiError("O daemon respondeu 500", 500), "offline"],
  ["banco com erro", new ApiError("disco", 500, "internal"), "io"],
])("%s vira %s", async (_name, failure, code) => {
  vi.spyOn(api, "appSettings").mockRejectedValue(failure);
  await expect(settingsAccess().read()).rejects.toMatchObject({ name: "SettingsError", code });
});

test("o aviso do daemon chega a quem escuta, até parar", () => {
  const heard = vi.fn();
  const stop = onAppSettingsChanged(heard);
  appSettingsChanged();
  stop();
  appSettingsChanged();
  expect(heard).toHaveBeenCalledTimes(1);
});
