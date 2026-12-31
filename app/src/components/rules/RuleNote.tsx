// A regra na conversa: um bloco com a barra ao lado, o texto, de quem é e o que dá para fazer. Sem botões, o texto fica apagado.
import type { ReactNode } from "react";
import { Button } from "@ui-sdk/react/button";
import { BookmarkIcon, LightbulbIcon } from "lucide-react";
import { cx } from "@/lib/cx";

export function RuleNote({ tone, label, children, actions }: {
  tone: "saved" | "suggested" | "gone";
  /** Nome acessível do bloco. */
  label: string;
  children: ReactNode;
  actions?: ReactNode;
}) {
  const Icon = tone === "suggested" ? LightbulbIcon : BookmarkIcon;
  return (
    <section
      aria-label={label}
      className={cx(
        "border-line flex items-start gap-2 rounded-md border border-s-[3px] px-2.5 py-1.5 text-start text-sm",
        tone === "saved" && "border-s-completed",
        tone === "suggested" && "border-s-cancelled border-dashed [border-inline-start-style:solid]",
      )}
    >
      <Icon aria-hidden className={cx("mt-0.5 size-3.5 shrink-0", tone === "saved" ? "text-completed" : tone === "suggested" ? "text-cancelled" : "text-muted-fg")} />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className={cx("flex flex-col gap-0.5 wrap-anywhere", tone === "gone" && "text-muted-fg")}>{children}</div>
        {actions && <div className="flex flex-wrap gap-x-3 gap-y-1">{actions}</div>}
      </div>
    </section>
  );
}

/** Uma ação do bloco, como um link. */
export function NoteAction({ children, onClick, disabled }: { children: ReactNode; onClick: () => void; disabled?: boolean }) {
  return (
    <Button onClick={onClick} disabled={disabled} className="text-primary h-auto border-transparent bg-transparent p-0 text-xs font-normal shadow-none hover:underline">
      {children}
    </Button>
  );
}
