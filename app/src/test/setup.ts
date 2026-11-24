import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { resetSidebarState } from "@/lib/sidebar-state";

vi.mock("@/components/CodeEditor", () => import("./code-editor-stub"));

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
