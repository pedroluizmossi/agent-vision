import { MenuItem } from "@ui-sdk/react/menu";
import { useTranslation } from "react-i18next";
import { SquareTerminalIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import type { TerminalTarget } from "@/api";
import { useOpenTerminal } from "@/lib/terminals";

// Fica fora do TerminalView para quem só mostra o botão não carregar o xterm.
export function OpenTerminalButton({ menu, target }: { menu?: boolean; target: TerminalTarget }) {
  const { t } = useTranslation();
  const open = useOpenTerminal();
  const run = () =>
    open
      .mutateAsync(target)
      .catch((e: Error) => toast.error(t("terminal.openError"), { description: e.message }));
  if (menu) return <MenuItem onSelect={() => void run()} disabled={open.isPending}>{t("terminal.open")}</MenuItem>;
  return (
    <Button
      onClick={() => void run()} disabled={open.isPending}
    >
      <SquareTerminalIcon aria-hidden /> {t("terminal.open")}
    </Button>
  );
}
