import { useId, useState, Children, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { count } from "@/lib/format";
import { PlainButton } from "@/components/PlainButton";

const link = "text-muted-fg hover:text-fg shrink-0 cursor-pointer text-xs hover:underline";
const LIMIT = 10;

/** Uma parte da caixa: o nome, quantos são e, onde dá para dispensar tudo de uma vez, o botão. Lista longa abre aos poucos. */
export function AttentionSection({ title, total, actions, onDismissAll, children }: {
  title: string;
  total: number;
  actions?: ReactNode;
  onDismissAll?: () => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [all, setAll] = useState(false);
  const rows = Children.toArray(children);
  const rest = all ? 0 : rows.length - LIMIT;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-1">
      <div className="flex items-center gap-3 px-2">
        <h3 id={id} className="text-muted-fg me-auto flex items-center gap-1.5 text-xs font-medium">
          {title} <span className="tabular-nums">{count(total)}</span>
        </h3>
        {actions}
        {onDismissAll && total > 1 && (
          <PlainButton onClick={onDismissAll} aria-label={t("attention.dismissSection", { section: title })} className={link}>
            {t("home.dismissAll")}
          </PlainButton>
        )}
      </div>
      <ul className="flex flex-col">{rest > 0 ? rows.slice(0, LIMIT) : rows}</ul>
      {rest > 0 && <PlainButton onClick={() => setAll(true)} className={`${link} self-start px-2`}>{t("attention.more", { count: rest })}</PlainButton>}
    </section>
  );
}
