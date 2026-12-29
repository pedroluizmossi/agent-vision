import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import { SystemOverview } from "@/components/settings/system/SystemOverview";
import type { SystemInfo } from "@/api";
import type { AppMemoryBreakdown } from "@/lib/tauri";
import "@/lib/i18n";

const info = { version: "0.33.0" } as unknown as SystemInfo;

function renderOverview() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <SystemOverview
        connection={{ state: "healthy", updatedAt: Date.now(), stale: false }}
        info={info}
        usage={["548 MB", "CPU 19%"]}
        checking={false}
        onRecheck={() => {}}
      />
    </QueryClientProvider>,
  );
}

afterEach(() => {
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__;
});

describe("SystemOverview — detalhamento de memória do app desktop", () => {
  test("não mostra o botão de detalhes fora do app desktop", () => {
    renderOverview();
    expect(screen.queryByRole("button", { name: /Detalhes do app|App details/i })).toBeNull();
  });

  test("com o daemon separado, o título do card diz que a medida é dele", async () => {
    renderOverview();
    expect(screen.getByText(/^(Memória e CPU do daemon|Daemon memory and CPU)$/)).toBeTruthy();
    cleanup();
    const invoke = vi.fn(async (cmd: string) => cmd === "daemon_embedded");
    (window as Window & { __TAURI__?: unknown }).__TAURI__ = { core: { invoke } };
    renderOverview();
    expect(await screen.findByText(/^(Memória e CPU|Memory and CPU)$/)).toBeTruthy();
  });

  test("expande o detalhamento por papel de processo ao clicar em Detalhes do app", async () => {
    const mb = 1_000_000;
    const breakdown: AppMemoryBreakdown = {
      hasPss: true,
      embeddedDaemon: true,
      totalPssBytes: 928 * mb,
      totalRssBytes: 1599 * mb,
      processes: 8,
      buckets: [
        { kind: "main", processes: 1, pssBytes: 335 * mb, rssBytes: 519 * mb, anonBytes: 170 * mb, fileBytes: 163 * mb },
        { kind: "renderer", processes: 1, pssBytes: 396 * mb, rssBytes: 500 * mb, anonBytes: 282 * mb, fileBytes: 71 * mb },
        { kind: "gpu", processes: 1, pssBytes: 97 * mb, rssBytes: 217 * mb, anonBytes: 36 * mb, fileBytes: 35 * mb },
        { kind: "helper", processes: 5, pssBytes: 100 * mb, rssBytes: 363 * mb, anonBytes: 52 * mb, fileBytes: 45 * mb },
      ],
    };
    const invoke = vi.fn(async (cmd: string) => {
      if (cmd === "app_memory_breakdown") return breakdown;
      return null;
    });
    (window as Window & { __TAURI__?: unknown }).__TAURI__ = { core: { invoke } };

    renderOverview();
    const toggle = screen.getByRole("button", { name: /Detalhes do app|App details/i });
    expect(invoke).not.toHaveBeenCalledWith("app_memory_breakdown");

    fireEvent.click(toggle);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("app_memory_breakdown"));
    expect(await screen.findByText(/928 MB/)).toBeTruthy();
    expect(screen.getByText(/Processo principal \(CEF \+ daemon embutido\)|Main process \(CEF \+ embedded daemon\)/)).toBeTruthy();
    expect(screen.getByText(/Interface \(Renderer\)/)).toBeTruthy();
    expect(screen.getByText(/Processo de GPU|GPU process/)).toBeTruthy();
    expect(screen.getByText(/Auxiliares do CEF|CEF helpers/)).toBeTruthy();
    expect(screen.getByText(/libcef\.so/)).toBeTruthy();
  });
});
