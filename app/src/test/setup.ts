import { cleanup, configure } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import { api, type Provider } from "@/api";
import official from "@/bindings/providers.json";
import { resetSidebarState } from "@/lib/sidebar-state";
import { workbenchTabs } from "@/lib/workbench-tabs";
import { resetDrafts } from "@/lib/drafts";
import { panel } from "@/lib/bottom-panel";
import { mockRunDefaults } from "./run-choice";
import { resetFileDrafts } from "@/lib/file-drafts";
import { forgetSeen } from "@/lib/last-seen";
import type * as AppSettings from "@/lib/app-settings";

// Com a suíte inteira em paralelo, montar o app às vezes passa de 1 s; `findBy*`/`waitFor` esperam até 5 s.
configure({ asyncUtilTimeout: 5000 });

vi.mock("@/components/CodeEditor", () => import("./code-editor-stub"));

// As preferências ficam só na cópia local, como com o daemon parado. Quem testa o acesso de verdade desfaz este mock com
// `vi.unmock("@/lib/app-settings")`.
vi.mock("@/lib/app-settings", async (original) => {
  const actual = await original<typeof AppSettings>();
  const offline = async () => { throw new actual.SettingsError("offline", "sem daemon nos testes"); };
  return {
    ...actual,
    settingsAccess: () => ({ read: offline, merge: offline, fill: offline, wallpaperRead: offline, wallpaperReplace: offline, wallpaperRemove: offline }),
  };
});

// Cada teste pode sobrescrever as listas vazias do daemon.
beforeEach(() => {
  // Workspace e janelas são gravados ao desmontar o app; cada teste começa do zero.
  localStorage.removeItem("av.workspace");
  localStorage.removeItem("av.drafts");
  resetFileDrafts();
  // O assistente de configuração abre sozinho na primeira abertura e ficaria por cima de toda tela testada
  // sem projetos. Por padrão ele já foi dispensado; quem testa o assistente apaga a chave.
  localStorage.setItem("av.setup", JSON.stringify({ status: "dismissed" }));
  localStorage.removeItem("av.layout.windows");
  localStorage.removeItem("av.layout.panel");
  panel.reload();
  resetDrafts();
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "repoStatus").mockResolvedValue([]);
  vi.spyOn(api, "providers").mockResolvedValue(official as Provider[]);
  vi.spyOn(api, "workflowRuns").mockResolvedValue([]);
  vi.spyOn(api, "problems").mockResolvedValue({ problems: [], checked_at: null });
  vi.spyOn(api, "approvals").mockResolvedValue([]);
  mockRunDefaults();
});

// Lacunas do jsdom que os componentes do ui-sdk usam (ver skill ui-sdk, testing.md).
HTMLElement.prototype.showPopover = function () {};
HTMLElement.prototype.hidePopover = function () {};
Element.prototype.getAnimations = () => [];
Element.prototype.scrollIntoView = function () {};
Element.prototype.scrollTo ??= () => {};
Element.prototype.checkVisibility = () => true;
Element.prototype.getClientRects = () => [] as unknown as DOMRectList;
document.elementFromPoint = () => null;
document.elementsFromPoint = () => [];
window.scrollTo = () => {};
// O jsdom não tem layout. O Streamdown mantém o desenho fora da área visível nos testes.
globalThis.IntersectionObserver ??= class {
  root = null;
  rootMargin = "0px";
  scrollMargin = "0px";
  thresholds = [0];
  observe() {}
  unobserve() {}
  disconnect() {}
  takeRecords() { return []; }
};
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};
document.head.append(
  Object.assign(document.createElement("style"), {
    textContent: "[popover] { display: block !important }",
  }),
);

// O jsdom não cria URLs de `Blob` (miniaturas das imagens anexadas).
URL.createObjectURL ??= () => "blob:jsdom";
URL.revokeObjectURL ??= () => {};

// O temporizador de verdade, guardado antes de qualquer teste trocar os relógios por falsos.
const realSetTimeout = globalThis.setTimeout;

afterEach(async () => {
  cleanup();
  // O que já foi visto fica em memória, e os testes de um arquivo repetem o id da tarefa. Só depois do `cleanup`: ao sair, a
  // conversa grava até onde a pessoa viu, e a marca partiria em dois os blocos do teste seguinte.
  forgetSeen();
  // Componentes que, ao desmontar, agendam um `setTimeout(0)` que ainda faz um `setState`: se o jsdom for desmontado antes dele (o último teste do arquivo, com a máquina carregada), o React
  // falha com "window is not defined" fora de qualquer teste e a suíte inteira sai com erro. Uma volta
  // do laço de eventos aqui deixa esses temporizadores rodarem com o ambiente ainda de pé.
  await new Promise((resolve) => realSetTimeout(resolve, 0));
  localStorage.removeItem("av.sidebar");
  resetSidebarState();
  localStorage.removeItem("av.workbenchTabs");
  workbenchTabs.reset();
});

// O jsdom não mede trechos de texto (a busca na conversa e o botão Citar).
Range.prototype.getBoundingClientRect ??= () => new DOMRect();
