// O que dá para fazer com um trecho selecionado da conversa: a barra acima dele e o menu do botão direito, no lugar do
// menu nativo. As ações são as do alvo `selection` (`lib/context-menus/registry.ts`).
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { CopyIcon, TextQuoteIcon } from "lucide-react";
import { createMenuController, Menu, MenuContent } from "@ui-sdk/react/menu";
import { Toolbar, ToolbarButton } from "@ui-sdk/react/toolbar";
import type { Task } from "@/api";
import type { ActionTarget } from "@/lib/action-target";
import { runAction, useResolvedAction } from "@/lib/actions";
import { useUserSettings } from "@/lib/settings-context";
import { ActionButton } from "./ActionButton";
import { copyText, MenuItems } from "./menus/ActionMenu";
import { useOpenFile } from "./FileLinks";
import { ChatFromMessage, useCaptureItems, useMessageDraft } from "./PluginSurfaces";
import { RUN_BLOCK } from "./CommandRun";

const HEIGHT = 32;
const ITEM = "h-full rounded-none border-0 bg-transparent px-2.5 py-0 text-xs shadow-none hover:bg-muted";

/** O texto selecionado, quando a seleção começa e termina nas mensagens de `messages`. */
function selectedIn(messages: Element | null | undefined) {
  const selection = window.getSelection();
  const text = selection?.toString().trim();
  if (!text || !selection?.rangeCount || !messages?.contains(selection.anchorNode) || !messages.contains(selection.focusNode)) return null;
  return { text, range: selection.getRangeAt(0) };
}

/**
 * Fica ao lado da lista de mensagens, dentro do que sabe agir na conversa: `MessageDraft` (a pasta e a citação no campo),
 * `MessageActions` (as ações dos plugins) e `TaskFileLinks` (abrir um arquivo).
 */
export function SelectionActions({ task, onQuoted }: { task?: Task; onQuoted?: () => void }) {
  const { t } = useTranslation();
  const { cwd, quote } = useMessageDraft();
  const mark = useRef<HTMLSpanElement>(null);
  const [picked, setPicked] = useState<{ text: string; top: number; left: number } | null>(null);
  const [menu, setMenu] = useState<{ text: string; run?: () => void }>();
  const [chat, setChat] = useState<string>();
  const openFile = useOpenFile();
  const [open, setOpen] = useState(false);
  const [controller] = useState(() => createMenuController());
  const bar = useUserSettings().quoteSelection;
  const messages = () => mark.current?.parentElement?.querySelector("ol");

  useEffect(() => {
    if (!bar) return;
    let pressed = false;
    const read = () => {
      const found = pressed ? null : selectedIn(messages());
      const root = mark.current?.closest('[data-slot="scroll-area-viewport"]');
      if (!found || !root) return setPicked(null);
      const box = found.range.getBoundingClientRect();
      const area = root.getBoundingClientRect();
      setPicked({
        text: found.text,
        top: Math.min(Math.max(box.top - HEIGHT - 6, area.top + 4), area.bottom - HEIGHT - 4),
        left: Math.max(box.left, area.left + 4),
      });
    };
    const down = (event: PointerEvent) => {
      if (event.target instanceof Element && event.target.closest("[data-selection-actions]")) return;
      pressed = true;
      setPicked(null);
    };
    // A seleção só fica pronta depois do evento.
    const up = () => { pressed = false; requestAnimationFrame(read); };
    const hide = (event: Event) => {
      if (event.target instanceof Node && event.target.contains(mark.current)) setPicked(null);
    };
    document.addEventListener("selectionchange", read);
    document.addEventListener("pointerdown", down);
    document.addEventListener("pointerup", up);
    document.addEventListener("pointercancel", up);
    document.addEventListener("scroll", hide, { capture: true, passive: true });
    return () => {
      document.removeEventListener("selectionchange", read);
      document.removeEventListener("pointerdown", down);
      document.removeEventListener("pointerup", up);
      document.removeEventListener("pointercancel", up);
      document.removeEventListener("scroll", hide, { capture: true });
      setPicked(null);
    };
  }, [bar]);

  useEffect(() => {
    // Na captura do documento, antes dos menus de cada mensagem, que cedem ao nativo quando há seleção.
    const context = (event: MouseEvent) => {
      const target = event.target;
      if (!(target instanceof Element) || target.closest("input,textarea,[contenteditable=true]")) return;
      const found = selectedIn(messages());
      if (!found?.range.intersectsNode(target)) return;
      event.preventDefault();
      event.stopPropagation();
      // O comando roda inteiro, pelo botão do bloco, que tem todas as conferências: um pedaço dele seria outro comando.
      const block = target.closest(RUN_BLOCK);
      const run = block?.contains(found.range.commonAncestorContainer)
        ? block.querySelector<HTMLButtonElement>("[data-run-command]:not(:disabled)") : null;
      setMenu({ text: found.text, run: run ? () => run.click() : undefined });
      void controller.open({ anchor: { x: event.clientX, y: event.clientY } });
    };
    document.addEventListener("contextmenu", context, true);
    return () => document.removeEventListener("contextmenu", context, true);
  }, [controller]);

  const done = () => { window.getSelection()?.removeAllRanges(); setPicked(null); };
  const target = (text: string): Extract<ActionTarget, { kind: "selection" }> => ({
    kind: "selection", text, cwd, copy: copyText, chat: () => setChat(text), file: openFile(text),
    quote: quote && ((value) => { quote(value); done(); onQuoted?.(); }),
  });
  return <>
    <span ref={mark} hidden />
    {chat !== undefined && <ChatFromMessage text={chat} cwd={cwd} close={() => setChat(undefined)} />}
    <Menu controller={controller} open={open} onOpenChange={setOpen}>
      <MenuContent className="min-w-44" align="start" side="bottom" sideOffset={0}>
        {open && menu && <SelectionMenu task={task} target={{ ...target(menu.text), run: menu.run }} />}
      </MenuContent>
    </Menu>
    {picked && !open && createPortal(
      <Toolbar aria-label={t("selection.actions")} data-selection-actions
        // O clique não pode desfazer a seleção antes de ela ser lida.
        onMouseDown={(event) => event.preventDefault()}
        // Não passa da borda direita, seja qual for a largura dos textos.
        ref={(element) => {
          if (element) element.style.left = `${Math.max(4, Math.min(picked.left, window.innerWidth - element.offsetWidth - 8))}px`;
        }}
        style={{ top: picked.top, height: HEIGHT }}
        className="bg-bg border-line divide-line fixed z-20 flex flex-nowrap items-stretch gap-0 divide-x p-0 overflow-hidden rounded-md border shadow-lg">
        <ToolbarButton className={ITEM} onClick={() => runAction("context.selection.copy", target(picked.text), "button")}>
          <CopyIcon aria-hidden className="size-3.5" /> {t("content.copy")}
        </ToolbarButton>
        {quote && <ToolbarButton className={ITEM} onClick={() => runAction("context.selection.quote", target(picked.text), "button")}>
          <TextQuoteIcon aria-hidden className="size-3.5" /> {t("conversationNav.quote")}
        </ToolbarButton>}
        {task && <ActionButton id="task.aside" target={{ kind: "task", task, quote: picked.text }} className={ITEM} toolbar />}
      </Toolbar>,
      document.body,
    )}
  </>;
}

function SelectionMenu({ task, target }: { task?: Task; target: Extract<ActionTarget, { kind: "selection" }> }) {
  // A pergunta paralela é da tarefa: some na CLI que não a atende e na conversa que não a aceita.
  const aside = useResolvedAction("task.aside", task ? { kind: "task", task, quote: target.text } : target, "menu");
  const captures = useCaptureItems(target.text);
  return <MenuItems extra={captures} target={{ ...target, aside: aside && !aside.disabled ? () => { aside.run(); } : undefined }} />;
}
