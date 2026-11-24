import { useTranslation } from "react-i18next";
import { SquareTerminalIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import type { TerminalTarget } from "@/api";
import { useOpenTerminal } from "@/lib/terminals";

// Fica fora do TerminalView para quem só mostra o botão não carregar o xterm.
export function OpenTerminalButton({ target }: { target: TerminalTarget }) {
  const { t } = useTranslation();
  const open = useOpenTerminal();
  return (
    <Button
      disabled={open.isPending}
      onClick={() =>
        open
          .mutateAsync(target)
          .catch((e: Error) => toast.error(t("terminal.openError"), { description: e.message }))
      }
    >
      <SquareTerminalIcon /> {t("terminal.open")}
    </Button>
  );
}
