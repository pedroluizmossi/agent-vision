import type { Terminal } from "@xterm/xterm";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuContextTrigger, MenuItem } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { defineControl } from "@/lib/control-actions";
import { terminalAt } from "@/lib/terminal-target";
import { copyText } from "./ActionMenu";

const reopenAction = defineControl("terminal.reopen", "terminal.reopen");
const closeAction = defineControl("terminal.close", "terminal.close");

export function terminalActions(restart: () => void, reopening?: boolean, end?: () => void, closing?: boolean, confirm?: string) {
  return {
    reopen: reopenAction.bind(restart, { disabled: reopening }),
    close: closeAction.bind(() => end?.(), { disabled: !end || closing, confirm }),
  };
}

export function TerminalMenu({ term, cwd, exited, restart, reopening, end, closing, children }: {
  term?: Terminal; cwd: string; exited: boolean; restart: () => void; reopening?: boolean;
  end: () => void; closing?: boolean; children: React.ReactNode;
}) {
  const { t } = useTranslation();
  const [menu, setMenu] = useState(false);
  const paste = async () => {
    try {
      const text = await navigator.clipboard.readText();
      term?.paste(text);
      term?.focus();
    } catch (e) {
      toast.error(t("terminal.pasteError"), { description: String(e) });
    }
  };
  const controls = terminalActions(restart, reopening, end, closing, exited ? undefined : t("terminal.closeConfirm"));
  const selection = menu ? term?.getSelection() : undefined;
  return <Menu open={menu} onOpenChange={setMenu}>
    <MenuContextTrigger aria-label={t("contextMenu.actions")} className="contents">{children}</MenuContextTrigger>
    <MenuContent>
      {exited && <MenuItem {...controls.reopen.item}>{t("terminal.reopen")}</MenuItem>}
      <MenuItem onSelect={() => selection && copyText(selection)} disabled={!selection}>{t("contextMenu.selection")}</MenuItem>
      <MenuItem onSelect={() => copyText(cwd)}>{t("sidebar.copyPath")}</MenuItem>
      <MenuItem onSelect={paste} disabled={!term || exited} data-agent-confirm={t("terminal.paste")}>{t("terminal.paste")}</MenuItem>
      {/* O menu devolve o foco ao fechar: a busca abre depois disso, para o campo ficar com ele. */}
      <MenuItem onSelect={() => setTimeout(() => terminalAt(term?.element)?.find())} disabled={!term}>{t("terminal.find")}</MenuItem>
      <MenuItem onSelect={() => term?.clear()} disabled={!term}>{t("terminal.clear")}</MenuItem>
      <MenuItem {...controls.close.item} className="text-failed">{t("terminal.close")}</MenuItem>
    </MenuContent>
  </Menu>;
}
