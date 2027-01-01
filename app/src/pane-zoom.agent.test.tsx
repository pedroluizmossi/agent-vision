import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test } from "vitest";
import "@/lib/app-actions";
import { configureShortcuts, runAction, useActionHandler, useShortcutDispatcher, useWheelShortcuts } from "@/lib/actions";
import { reloadPaneZoom } from "@/lib/pane-zoom";
import { PaneZoomButton, ZoomPane } from "@/components/ZoomPane";
import "@/lib/i18n";
import { useRef, useState } from "react";

beforeEach(() => {
  localStorage.clear();
  reloadPaneZoom();
  configureShortcuts({ keymap: {}, enabled: true });
});
afterEach(() => configureShortcuts({ keymap: {}, enabled: true }));

function Screens({ tab = "/tasks/um" }: { tab?: string | null }) {
  useShortcutDispatcher();
  return <>
    <PaneZoomButton id={tab} />
    <ZoomPane id={tab} main><textarea aria-label="conversa" /><div className="react-flow" data-testid="diagrama" /></ZoomPane>
    <ZoomPane id="/tasks/dois"><input aria-label="ao lado" /><PaneZoomButton /></ZoomPane>
    <button type="button">fora</button>
  </>;
}
const at = (name: string) => screen.getByRole("textbox", { name });
const zoomOf = (el: HTMLElement) => el.closest<HTMLElement>("[data-zoom-pane]")!.style.getPropertyValue("--av-pane-zoom") || "1";
const up = { deltaY: -100, ctrlKey: true };

test("Ctrl + rodinha muda só a área sob o ponteiro, e cada aba guarda a sua", () => {
  const view = render(<Screens />);
  const field = at("conversa");
  expect(fireEvent.wheel(field, { deltaY: -100 })).toBe(true);
  expect(zoomOf(field)).toBe("1");
  for (let i = 0; i < 4; i++) expect(fireEvent.wheel(field, up)).toBe(false);
  fireEvent.wheel(at("ao lado"), { deltaY: 100, ctrlKey: true });
  expect([zoomOf(field), zoomOf(at("ao lado"))]).toEqual(["1.4", "0.9"]);

  // Outra aba no mesmo lugar começa no normal, sem remontar o conteúdo; a primeira volta como estava, também ao reabrir o app.
  view.rerender(<Screens tab="/tasks/tres" />);
  expect(at("conversa")).toBe(field);
  expect(zoomOf(field)).toBe("1");
  act(reloadPaneZoom);
  view.rerender(<Screens />);
  expect(zoomOf(field)).toBe("1.4");

  fireEvent.click(screen.getByRole("button", { name: /140%/ }));
  expect([zoomOf(field), zoomOf(at("ao lado"))]).toEqual(["1", "0.9"]);
  expect(screen.queryByRole("button", { name: /140%/ })).toBeNull();
});

test("pelo teclado vale a área com o foco; com o foco fora, a última usada", () => {
  render(<Screens />);
  const side = at("ao lado");
  act(() => side.focus());
  fireEvent.keyDown(side, { key: "=", code: "Equal", ctrlKey: true });
  const out = screen.getByRole("button", { name: "fora" });
  act(() => out.focus());
  fireEvent.keyDown(out, { key: "=", code: "Equal", ctrlKey: true });
  expect([zoomOf(at("conversa")), zoomOf(side)]).toEqual(["1", "1.2"]);
  act(() => void runAction("view.zoomReset", undefined, "palette"));
  expect(zoomOf(side)).toBe("1");
});

test("num diagrama a rodinha é dele, e uma área sem id (o Navegador) não tem zoom", () => {
  const view = render(<Screens />);
  expect(fireEvent.wheel(screen.getByTestId("diagrama"), up)).toBe(true);
  expect(zoomOf(at("conversa"))).toBe("1");
  view.rerender(<Screens tab={null} />);
  expect(fireEvent.wheel(at("conversa"), up)).toBe(true);
});

test("o que foi guardado é conferido", () => {
  localStorage.setItem("av.zoom", JSON.stringify([["/tasks/um", 9000], ["/tasks/dois", "x"], 3]));
  act(reloadPaneZoom);
  render(<Screens />);
  expect([zoomOf(at("conversa")), zoomOf(at("ao lado"))]).toEqual(["3", "1"]);
});

test("sobre um arquivo aberto dentro da tela, a rodinha não muda a tela", () => {
  function File() {
    const box = useRef<HTMLDivElement>(null);
    const [steps, setSteps] = useState(0);
    useActionHandler("files.zoomIn", () => setSteps((n) => n + 1), undefined, undefined, ({ wheel }) => !!wheel && !!box.current?.contains(wheel.target as Node));
    useWheelShortcuts(box);
    return <div data-scope="files" ref={box}><input aria-label="arquivo" data-steps={steps} /></div>;
  }
  render(<ZoomPane id="/tasks/um"><File /></ZoomPane>);
  fireEvent.wheel(at("arquivo"), up);
  expect(zoomOf(at("arquivo"))).toBe("1");
  // Um passo só, e do arquivo: as duas áreas ouvem a rodinha.
  expect(at("arquivo").dataset.steps).toBe("1");
});
