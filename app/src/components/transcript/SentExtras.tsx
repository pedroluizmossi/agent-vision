// O que o app juntou ao pedido além das referências: as regras do planejamento e a conversa de onde um bot foi chamado. Fechado até o clique.

import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { MessagesSquareIcon, NetworkIcon, type LucideIcon } from "lucide-react";
import { Markdown } from "@/components/Content";
import { Disclosure } from "@/components/Disclosure";
import type { AppText } from "@/lib/app-text";

function Extra({ icon: Icon, label, children }: { icon: LucideIcon; label: string; children: ReactNode }) {
  return (
    <div className="flex w-full max-w-[85%] flex-col items-end">
      <Disclosure className="border-line max-w-full rounded-lg border text-sm" triggerClassName="px-3 py-1.5 font-normal [&>svg]:text-muted-fg" summary={<>
          <Icon aria-hidden className="size-3.5 shrink-0" />
          <span className="min-w-0 truncate text-xs">{label}</span>
        </>}>
        <div className="border-line max-h-96 overflow-auto border-t px-3 py-2">{children}</div>
      </Disclosure>
    </div>
  );
}

export function SentExtras({ plan, conversation }: Pick<AppText, "plan" | "conversation">) {
  const { t } = useTranslation();
  return (
    <>
      {plan && (
        <Extra icon={NetworkIcon} label={plan.profile ? t("transcript.plan.profile", { name: plan.profile }) : t("orch.start")}>
          <p className="text-xs wrap-anywhere whitespace-pre-wrap">{plan.text}</p>
        </Extra>
      )}
      {conversation && <Extra icon={MessagesSquareIcon} label={t("transcript.conversation")}><Markdown text={conversation} className="text-sm" /></Extra>}
    </>
  );
}
