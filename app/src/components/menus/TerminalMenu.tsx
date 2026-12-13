import type { Terminal } from "@xterm/xterm";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuContextTrigger, MenuItem } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { copyText } from "./ActionMenu";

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
  const selection = menu ? term?.getSelection() : undefined;
  return <Menu open={menu} onOpenChange={setMenu}>
    <MenuContextTrigger aria-label={t("contextMenu.actions")} className="contents">{children}</MenuContextTrigger>
    <MenuContent>
      {exited && <MenuItem disabled={reopening} onSelect={restart}>{t("terminal.reopen")}</MenuItem>}
      <MenuItem disabled={!selection} onSelect={() => selection && void copyText(selection)}>{t("contextMenu.selection")}</MenuItem>
      <MenuItem onSelect={() => void copyText(cwd)}>{t("sidebar.copyPath")}</MenuItem>
      <MenuItem disabled={!term || exited} data-agent-confirm={t("terminal.paste")} onSelect={() => void paste()}>{t("terminal.paste")}</MenuItem>
      <MenuItem disabled={!term} onSelect={() => term?.clear()}>{t("terminal.clear")}</MenuItem>
      <MenuItem disabled={closing} data-agent-confirm={exited ? undefined : t("terminal.closeConfirm")}
        onSelect={end} className="text-failed">{t("terminal.close")}</MenuItem>
    </MenuContent>
  </Menu>;
}
