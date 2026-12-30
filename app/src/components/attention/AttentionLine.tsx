import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { PlainButton } from "@/components/PlainButton";

/** Uma linha da caixa: o ícone, o título e uma linha de detalhes abrem a conversa; as ações ficam ao lado. */
export function AttentionLine({ icon, title, label, meta, onOpen, children }: {
  icon: ReactNode;
  title: string;
  label: string;
  meta: ReactNode;
  onOpen: () => void;
  children?: ReactNode;
}) {
  return (
    <div className="flex items-center gap-1">
      <PlainButton
        aria-label={label}
        title={title}
        onClick={onOpen}
        className="hover:bg-muted flex min-w-0 flex-1 items-start gap-2 rounded-md px-2 py-1.5 text-start text-xs transition-colors"
      >
        {icon}
        <span className="min-w-0 flex-1">
          <span className="text-fg line-clamp-2 text-sm font-medium break-words">{title}</span>
          <span className="text-muted-fg mt-0.5 flex min-w-0 items-center gap-1.5">{meta}</span>
        </span>
      </PlainButton>
      {children}
    </div>
  );
}

export const Dot = () => <span aria-hidden>·</span>;

export function DismissButton({ label, onDismiss }: { label: string; onDismiss: () => void }) {
  const { t } = useTranslation();
  return (
    <Button aria-label={label} title={t("home.dismiss")} onClick={onDismiss}
      className="text-muted-fg hover:text-fg h-auto shrink-0 border-transparent bg-transparent p-1 shadow-none">
      <XIcon aria-hidden className="size-3.5" />
    </Button>
  );
}
