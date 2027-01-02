import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createAppRouter } from "@/router";
import { runAction } from "@/lib/actions";
import { MACHINE, Refusal, fakeDaemon, machine, overview } from "@/test/remote";

beforeEach(() => localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false })));
afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openMachines() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  await screen.findByRole("button", { name: "Configurações" });
  act(() => { runAction("app.settings", { tab: "extensions/machines" }); });
  return within(await screen.findByRole("region", { name: "Outras máquinas" }));
}

test("a lista mostra o contato e o que cada máquina libera, e remover pede confirmação", async () => {
  const daemon = fakeDaemon({
    "GET /machines": overview({ machines: [machine({ connected: false })] }), [`DELETE /machines/${MACHINE}`]: null,
    [`GET /machines/${MACHINE}/catalog`]: { machine_id: MACHINE, online: false, fetched_at: "2026-12-30T10:00:00Z", catalog: { agents: [], presets: [], projects: [{ id: "p", name: "site", git: true, permissions: ["talk", "code"], full: false }] } },
  });
  const panel = await openMachines();
  expect(panel.getByText(/sem contato desde/)).toBeTruthy();
  const shared = within(await panel.findByRole("list", { name: "O que servidor libera" }));
  expect(shared.getByText(/conversar · trocar commits · só leitura/)).toBeTruthy();
  fireEvent.click(panel.getByRole("button", { name: /Remover servidor/ }));
  const confirm = within(await screen.findByRole("alertdialog", { name: "Remover servidor?" }));
  expect(daemon.sent("DELETE", `/machines/${MACHINE}`)).toHaveLength(0);
  fireEvent.click(confirm.getByRole("button", { name: "Remover" }));
  await waitFor(() => expect(daemon.sent("DELETE", `/machines/${MACHINE}`)).toHaveLength(1));
});

test("o convite diz o que falta, aparece uma vez com o prazo e some", async () => {
  const daemon = fakeDaemon({
    "POST /machines/invites": ({ body }: { body: unknown }) => (body as { addr?: string }).addr
      ? { invite: "avm1.segredo", addr: "192.0.2.10:7318", fingerprint: "ff", expires_at: new Date(Date.now() + 600_000).toISOString() }
      : new Refusal(400, "addr_needed", "o daemon ouve em todas as redes: use --host"),
  });
  const panel = await openMachines();
  fireEvent.click(panel.getByRole("button", { name: "Gerar convite" }));
  expect(await panel.findByText(/Preencha o endereço deste computador/)).toBeTruthy();
  fireEvent.input(panel.getByRole("textbox", { name: "Endereço deste computador" }), { target: { value: "192.0.2.10:7318" } });
  fireEvent.click(panel.getByRole("button", { name: "Gerar convite" }));
  expect((await panel.findByRole("textbox", { name: "Comando com o convite" }) as HTMLTextAreaElement).value).toBe("av machine join avm1.segredo");
  expect(panel.getByText(/não aparece de novo/)).toBeTruthy();
  expect(daemon.sent("POST", "/machines/invites").at(-1)?.body).toEqual({ addr: "192.0.2.10:7318" });
  fireEvent.click(panel.getByRole("button", { name: "Pronto" }));
  await waitFor(() => expect(document.body.innerHTML).not.toContain("avm1.segredo"));
});

test("com a porta desligada, explica como ligar", async () => {
  fakeDaemon({ "GET /machines": overview({ machines: [], listener: { configured: null, addr: null, fingerprint: null, error: null, warning: null } }) });
  const panel = await openMachines();
  expect(panel.getByText(/defina AV_MACHINES_ADDR/)).toBeTruthy();
  expect(panel.getByRole("button", { name: "Como ligar" })).toBeTruthy();
  expect(panel.queryByRole("button", { name: "Gerar convite" })).toBeNull();
});

test("na máquina, liberar um projeto e aceitar acesso total avisam antes; retirar vale na hora", async () => {
  let grants: unknown[] = [];
  const project = "cccccccc-0000-4000-8000-000000000003";
  const daemon = fakeDaemon({
    "GET /projects": [{ id: project, name: "site", path: "/srv/site", created_at: "2026-11-24T00:00:00Z" }],
    "GET /machines": overview({ machines: [], central: { addr: "192.0.2.1:7318", id: "c", name: "mesa", fingerprint: "ff", joined_at: "2026-12-30T10:00:00Z", state: "connected", since: "2026-12-30T10:00:00Z", reason: null, warning: null } }),
    "GET /machine-grants": () => ({ central: { id: "c", name: "mesa" }, grants }),
    [`PUT /machine-grants/${project}`]: ({ body }: { body: unknown }) => { grants = [{ project_id: project, name: "site", ...(body as object) }]; return grants[0]; },
    [`DELETE /machine-grants/${project}`]: () => { grants = []; return null; },
  });
  await openMachines();
  const panel = within(await screen.findByRole("region", { name: "Este computador atende mesa" }));
  const path = `/machine-grants/${project}`;
  fireEvent.click(await panel.findByRole("switch", { name: "Liberar site" }));
  const share = within(await screen.findByRole("alertdialog"));
  expect(share.getByText(/conversas .* e os caminhos das pastas do projeto e da worktree saem deste computador/)).toBeTruthy();
  expect(daemon.sent("PUT", path)).toHaveLength(0);
  fireEvent.click(share.getByRole("button", { name: "Liberar" }));
  fireEvent.click(await panel.findByRole("checkbox", { name: "conversar" }));
  await waitFor(() => expect(daemon.sent("PUT", path).map((c) => c.body)).toEqual([{ permissions: [], full: false }, { permissions: ["talk"], full: false }]));

  await waitFor(() => expect(panel.getByRole("checkbox", { name: "conversar" }).getAttribute("aria-checked")).toBe("true"));
  fireEvent.click(panel.getByRole("checkbox", { name: "aceitar acesso total" }));
  const full = within(await screen.findByRole("alertdialog"));
  expect(full.getByText(/sem sandbox/)).toBeTruthy();
  expect(daemon.sent("PUT", path)).toHaveLength(2);
  fireEvent.click(full.getByRole("button", { name: "Aceitar acesso total" }));
  await waitFor(() => expect(daemon.sent("PUT", path).at(-1)?.body).toEqual({ permissions: ["talk"], full: true }));

  // Trocar commits diz, antes do clique, o que o central passa a ler.
  await waitFor(() => expect(panel.getByRole("checkbox", { name: "aceitar acesso total" }).getAttribute("aria-checked")).toBe("true"));
  const code = panel.getByRole("checkbox", { name: "trocar commits" });
  expect(document.getElementById(code.getAttribute("aria-describedby")!)?.textContent).toMatch(/mesa passa a poder ler todo o histórico do git deste projeto/);
  await waitFor(() => expect(code.hasAttribute("disabled")).toBe(false));
  fireEvent.click(code);
  await waitFor(() => expect(daemon.sent("PUT", path).at(-1)?.body).toEqual({ permissions: ["talk", "code"], full: true }));

  await waitFor(() => expect(panel.getByRole("switch", { name: "Liberar site" })).toHaveProperty("disabled", false));
  fireEvent.click(panel.getByRole("switch", { name: "Liberar site" }));
  await waitFor(() => expect(daemon.sent("DELETE", path)).toHaveLength(1));
});
