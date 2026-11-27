import { lazy, Suspense, useState } from "react";
import { useTranslation } from "react-i18next";
import { MessageCircleQuestionIcon, XIcon } from "lucide-react";
import { useCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { useUserSettings } from "@/lib/settings-context";

// O painel puxa o chat (transcript, markdown); só carrega quando abre.
const HelpPanel = lazy(() => import("./HelpPanel").then((m) => ({ default: m.HelpPanel })));

/**
 * Botão flutuante do assistente de ajuda: abre um chat com o preset "Assistente code-index", que
 * responde perguntas sobre o código e a documentação. Esconde em Configurações → Geral.
 */
export function HelpBot() {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const [open, setOpen] = useState(false);
  useCommand("help", () => setOpen((o) => !o));
  if (!settings.helpBot) return null;
  return (
    <>
      {open && (
        <Suspense fallback={null}>
          <HelpPanel onClose={() => setOpen(false)} />
        </Suspense>
      )}
      <button
        type="button"
        aria-label={open ? t("help.close") : t("help.open")}
        title={open ? t("help.close") : t("help.open")}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className={cx(
          "rounded-pill fixed right-4 bottom-4 z-40 flex size-11 items-center justify-center shadow-lg transition-transform",
          "focus-visible:outline-primary hover:scale-105 focus-visible:outline-2 focus-visible:outline-offset-2",
          open ? "bg-muted text-fg border-line border" : "bg-primary text-primary-fg",
        )}
      >
        {open ? <XIcon aria-hidden className="size-5" /> : <MessageCircleQuestionIcon aria-hidden className="size-5" />}
      </button>
    </>
  );
}
