import { MenuItem } from "@ui-sdk/react/menu";
import { useTranslation } from "react-i18next";
import { SquareTerminalIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import type { TerminalTarget } from "@/api";
import { useOpenTerminal } from "@/lib/terminals";
import { defineControl } from "@/lib/control-actions";

const openAction = defineControl("openTerminalButton.open", "terminal.open");


// Fica fora do TerminalView para quem só mostra o botão não carregar o xterm.
export function OpenTerminalButton({ menu, target }: { menu?: boolean; target: TerminalTarget }) {
  const { t } = useTranslation();
  const open = useOpenTerminal();
  const run = () =>
    open
      .mutateAsync(target)
      .catch((e: Error) => toast.error(t("terminal.openError"), { description: e.message }));
  const openActionProps = openAction.bind(() => void run(), { disabled: open.isPending });
  if (menu) return <MenuItem {...openActionProps.item}>{t("terminal.open")}</MenuItem>;
  return (
    <Button
      {...openActionProps.button}
    >
      <SquareTerminalIcon /> {t("terminal.open")}
    </Button>
  );
}
