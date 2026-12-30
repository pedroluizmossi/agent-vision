/**
 * O kit das telas de plugin (ADR 0098): os componentes do ui-sdk como tags (`<ui-button>`), o estilo deles e a ponte `av`.
 *
 * Vira um script só, sem rede (`build/plugin-kit.ts`), que o `McpAppHost` entrega à tela que o pede com
 * `<meta name="agent-vision-ui" content="1">`. **É um contrato com plugins de fora:** tirar uma tag ou mudar a ponte de um jeito
 * incompatível pede a versão 2, sem mexer nesta. Tag nova entra aqui e na lista de `docs/referencia/extensoes.md`.
 */
import { createConfirm, type UiAlertDialogElement } from "@ui-sdk/web/alert-dialog";
import "@ui-sdk/web/button";
import "@ui-sdk/web/checkbox";
import "@ui-sdk/web/collapsible";
import "@ui-sdk/web/combobox";
import "@ui-sdk/web/command";
import "@ui-sdk/web/dialog";
import "@ui-sdk/web/field";
import "@ui-sdk/web/input";
import "@ui-sdk/web/label";
import "@ui-sdk/web/listbox";
import "@ui-sdk/web/menu";
import "@ui-sdk/web/number-input";
import "@ui-sdk/web/popover";
import "@ui-sdk/web/progress";
import "@ui-sdk/web/radio";
import "@ui-sdk/web/resizable";
import "@ui-sdk/web/scroll-area";
import "@ui-sdk/web/segmented-control";
import "@ui-sdk/web/select";
import "@ui-sdk/web/separator";
import "@ui-sdk/web/slider";
import "@ui-sdk/web/switch";
import "@ui-sdk/web/tabs";
import "@ui-sdk/web/textarea";
import { toast } from "@ui-sdk/web/toast";
import "@ui-sdk/web/toggle";
import "@ui-sdk/web/toolbar";
import "@ui-sdk/web/tooltip";
import "@ui-sdk/web/tree";
// Como está no pacote: a compilação do Vite trocaria `light-dark()`, e quem decide o modo aqui é o `color-scheme` da casca.
import styles from "@ui-sdk/core/web.css?raw";
import { createBridge } from "./bridge";

// Na camada do ui-sdk: qualquer regra do plugin, fora de camadas, vence.
const BASE = `@layer ui-sdk {
  *, ::before, ::after { box-sizing: border-box; }
  body { font-size: var(--ui-font-size); line-height: var(--ui-line-height); }
  :where(button, input, select, textarea) { font: inherit; }
  .av-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: calc(var(--ui-spacing) * 2); }
}`;

const sheet = document.createElement("style");
sheet.textContent = styles + BASE;
document.head.prepend(sheet);
document.body.append(document.createElement("ui-toast-region"));

const bridge = createBridge();

interface Question {
  title: string;
  text?: string;
  /** O rótulo de quem confirma. */
  action?: string;
  cancel?: string;
  /** O que não dá para desfazer: o botão fica na cor de perigo. */
  danger?: boolean;
}
const ask = createConfirm<Question>();
const holder = document.createElement("div");
holder.innerHTML = `<ui-alert-dialog>
  <ui-alert-dialog-backdrop hidden></ui-alert-dialog-backdrop>
  <ui-alert-dialog-content hidden>
    <ui-alert-dialog-title></ui-alert-dialog-title>
    <ui-alert-dialog-description></ui-alert-dialog-description>
    <div class="av-actions">
      <ui-alert-dialog-close><button type="button"></button></ui-alert-dialog-close>
      <ui-alert-dialog-close value="confirm"><button type="button"></button></ui-alert-dialog-close>
    </div>
  </ui-alert-dialog-content>
</ui-alert-dialog>`;
document.body.append(holder);
const dialog = holder.querySelector<UiAlertDialogElement<Question>>("ui-alert-dialog")!;
dialog.controller = ask.controller;
dialog.addEventListener("payloadchange", (event) => {
  const question = event.detail.value;
  // Vazio ao fechar: o texto fica até o diálogo sair da tela.
  if (!question) return;
  const portuguese = (bridge.context.locale ?? "pt").startsWith("pt");
  const [cancel, action] = holder.querySelectorAll("button");
  holder.querySelector("ui-alert-dialog-title")!.textContent = question.title;
  const text = holder.querySelector<HTMLElement>("ui-alert-dialog-description")!;
  text.textContent = question.text ?? "";
  text.hidden = !question.text;
  cancel!.textContent = question.cancel ?? (portuguese ? "Cancelar" : "Cancel");
  action!.textContent = question.action ?? (portuguese ? "Confirmar" : "Confirm");
  action!.dataset.variant = question.danger ? "destructive" : "solid";
});


const av = Object.assign(Object.create(null, Object.getOwnPropertyDescriptors(bridge)) as typeof bridge, {
  /** Um aviso que some sozinho. Com `error`, é anunciado na hora. */
  toast(text: string, { error = false, description }: { error?: boolean; description?: string } = {}) {
    (error ? toast.error : toast)(text, { description });
  },
  /** Pergunta antes de agir: `true` só se o usuário confirmar. */
  confirm: (question: Question): Promise<boolean> => ask(question),
});

export type Av = typeof av;
Object.defineProperty(window, "av", { value: av });
