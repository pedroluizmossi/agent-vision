import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import { CefRendererPanel } from "@/components/settings/CefRendererPanel";
import type { CefRendererStatus } from "@/lib/tauri";
import "@/lib/i18n";

function mockTauri(invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>) {
  (window as Window & { __TAURI__?: unknown }).__TAURI__ = { core: { invoke } };
}

function renderPanel() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <CefRendererPanel />
    </QueryClientProvider>,
  );
}

afterEach(() => {
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__;
});

describe("CefRendererPanel", () => {
  test("fica oculto fora do app desktop ou quando não suportado (Windows)", async () => {
    const { container } = renderPanel();
    await waitFor(() => expect(container.textContent).toBe(""));

    mockTauri(async () => ({
      supported: false,
      saved: "auto",
      active: "default",
      envOverride: null,
      wayland: false,
      nvidia: false,
    } satisfies CefRendererStatus));
    const { container: winContainer } = renderPanel();
    await waitFor(() => expect(winContainer.textContent).toBe(""));
  });

  test("permite trocar o modo no Linux e avisa para reabrir quando muda o modo ativo", async () => {
    let saved: CefRendererStatus["saved"] = "auto";
    const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "set_cef_renderer") saved = args!.mode as CefRendererStatus["saved"];
      return {
        supported: true,
        saved,
        active: "vulkan",
        envOverride: null,
        wayland: true,
        nvidia: false,
      } satisfies CefRendererStatus;
    });
    mockTauri(invoke);

    renderPanel();
    const fallback = await screen.findByRole("radio", { name: /Padrão do CEF|CEF default/i });
    fireEvent.click(fallback);

    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_cef_renderer", { mode: "default" }));
    expect(await screen.findByRole("status")).toBeTruthy();
  });

  test("mostra aviso de alto consumo ao selecionar o modo Máximo", async () => {
    let saved: CefRendererStatus["saved"] = "auto";
    const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "set_cef_renderer") saved = args!.mode as CefRendererStatus["saved"];
      return {
        supported: true,
        saved,
        active: "vulkan",
        envOverride: null,
        wayland: true,
        nvidia: false,
      } satisfies CefRendererStatus;
    });
    mockTauri(invoke);

    renderPanel();
    fireEvent.click(await screen.findByRole("radio", { name: /Máximo|Max/i }));

    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_cef_renderer", { mode: "max" }));
    expect(await screen.findByText(/monitor mais rápido\. Mais fluido|fastest monitor\. Smoother/)).toBeTruthy();
  });

  test("mostra o valor da variável de ambiente quando AV_CEF_RENDERER está definida", async () => {
    mockTauri(async () => ({
      supported: true,
      saved: "auto",
      active: "default",
      envOverride: "default",
      wayland: true,
      nvidia: false,
    } satisfies CefRendererStatus));

    renderPanel();
    expect(await screen.findByText(/AV_CEF_RENDERER=default/)).toBeTruthy();
  });

  test("na NVIDIA, Máximo já roda em OpenGL e só o Vulkan escolhido à mão avisa do risco", async () => {
    let saved: CefRendererStatus["saved"] = "max";
    mockTauri(async (cmd, args) => {
      if (cmd === "set_cef_renderer") saved = args!.mode as CefRendererStatus["saved"];
      return {
        supported: true,
        saved,
        active: "maxgl",
        envOverride: null,
        wayland: true,
        nvidia: true,
      } satisfies CefRendererStatus;
    });

    renderPanel();
    expect(await screen.findByText(/OpenGL \((na taxa do monitor mais rápido|fastest monitor's refresh rate)\)/)).toBeTruthy();
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByText(/janela cinza|window gray/)).toBeNull();

    fireEvent.click(screen.getByRole("radio", { name: "Vulkan" }));
    expect(await screen.findByText(/janela cinza|window gray/)).toBeTruthy();
    expect(screen.getByRole("status")).toBeTruthy();
  });
});
