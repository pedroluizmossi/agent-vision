import { useEffect, useRef } from "react";
import { useUserSettings } from "@/lib/settings-context";
import { tauri } from "@/lib/tauri";

// Se dois painéis estiverem abertos, só o último com foco recebe o gesto.
const targets = new Set<HTMLElement>();
const registered = new Set<HTMLElement>();

export function useVoiceShortcut(global: boolean, start: () => void, finish: () => void, toggle: () => void, fail: () => void) {
  const { keyboardShortcuts } = useUserSettings();
  const root = useRef<HTMLDivElement>(null);
  const actions = useRef({ start, finish, toggle, fail });
  actions.current = { start, finish, toggle, fail };
  useEffect(() => {
    if (!keyboardShortcuts) return;
    const el = root.current!;
    function focus() {
      targets.delete(el);
      targets.add(el);
    }
    const form = el.closest("form") ?? el;
    form.addEventListener("focusin", focus);
    focus();
    let held = false;
    const desktop = global && tauri();
    function chosen() {
      return [...targets].reverse().find(item => item.getClientRects().length) === el &&
        !document.querySelector('[role="dialog"][aria-modal="true"]');
    }
    function down(e: KeyboardEvent) {
      if (desktop || !chosen() || e.code !== "Space" || !e.ctrlKey || !e.shiftKey || e.altKey || e.metaKey) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat || document.querySelector("[data-voice-active]")) return;
      held = true;
      actions.current.start();
    }
    function up(e?: KeyboardEvent) {
      if (!held || (e && e.code !== "Space")) return;
      held = false;
      actions.current.finish();
    }
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    const blur = () => up();
    window.addEventListener("blur", blur);
    const unlisten = desktop && desktop.event?.listen("av://voice-toggle", () => {
      if (chosen()) actions.current.toggle();
    });
    if (desktop) {
      registered.add(el);
      if (registered.size === 1) void desktop.core.invoke("voice_shortcut", { enabled: true }).catch(() => actions.current.fail());
    }
    return () => {
      targets.delete(el);
      form.removeEventListener("focusin", focus);
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", blur);
      if (unlisten) void unlisten.then(remove => remove());
      registered.delete(el);
      if (desktop && !registered.size) void desktop.core.invoke("voice_shortcut", { enabled: false }).catch(() => {});
    };
  }, [global, keyboardShortcuts]);
  return root;
}
