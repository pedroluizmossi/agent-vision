import { cleanup, configure } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import { api } from "@/api";
import { resetSidebarState } from "@/lib/sidebar-state";
import { panel } from "@/lib/bottom-panel";

// Com a suíte inteira em paralelo, montar o app às vezes passa de 1 s; `findBy*`/`waitFor` esperam até 5 s.
configure({ asyncUtilTimeout: 5000 });

vi.mock("@/components/CodeEditor", () => import("./code-editor-stub"));

// Cada teste pode sobrescrever as listas vazias do daemon.
beforeEach(() => {
  // Workspace e janelas são gravados ao desmontar o app; cada teste começa do zero.
  localStorage.removeItem("av.workspace");
  localStorage.removeItem("av.layout.windows");
  localStorage.removeItem("av.layout.panel");
  panel.reload();
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "githubStatus").mockResolvedValue([]);
});

// Lacunas do jsdom que os componentes do ui-sdk usam (ver skill ui-sdk, testing.md).
HTMLElement.prototype.showPopover = function () {};
HTMLElement.prototype.hidePopover = function () {};
Element.prototype.getAnimations = () => [];
Element.prototype.scrollIntoView = function () {};
Element.prototype.checkVisibility = () => true;
Element.prototype.getClientRects = () => [] as unknown as DOMRectList;
document.elementFromPoint = () => null;
document.elementsFromPoint = () => [];
window.scrollTo = () => {};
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

afterEach(() => {
  cleanup();
  localStorage.removeItem("av.sidebar");
  resetSidebarState();
});
