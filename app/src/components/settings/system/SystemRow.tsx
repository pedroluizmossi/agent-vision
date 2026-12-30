import { createContext, useContext, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { CircleHelpIcon } from "lucide-react";
import { CopyButton } from "@/components/CopyButton";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import { fieldDoc, fieldLabel, fieldOrigin, systemField, type FieldOrigin, type SystemField } from "@/lib/system-fields";

/** O que todas as linhas da aba precisam saber: as variáveis definidas no daemon (`env_set`). */
export const SystemRowContext = createContext<{ envSet?: readonly string[] }>({});

/** O cartão que agrupa as linhas de um assunto; abaixo de ~32rem, rótulo e valor ficam empilhados. */
export function SystemRows({ children, label, flush }: {
  children: ReactNode;
  label?: string;
  /** Dentro de uma caixa que já tem borda. */
  flush?: boolean;
}) {
  return (
    <dl aria-label={label} className={cx("@container border-line divide-line flex flex-col divide-y", !flush && "rounded-lg border")}>
      {children}
    </dl>
  );
}

/**
 * Uma linha padrão: rótulo, valor efetivo, a variável `AV_*` (com copiar), se é o padrão, a ajuda e o botão
 * de copiar o valor. `id` é a linha do registro (`lib/system-fields.ts`), achada pela busca e pela "Atenção".
 */
export function SystemRow({ id, children, mono, copy, tone, detail, action, origin }: {
  id: string;
  children: ReactNode;
  mono?: boolean;
  /** Texto copiado pelo botão ao lado do valor (caminhos e endereços). */
  copy?: string | null;
  tone?: "failed" | "muted";
  /** Linha a mais abaixo do valor (motivo, aviso). */
  detail?: ReactNode;
  action?: ReactNode;
  /** De onde vem o valor, quando a linha sabe mais que o `env_set`. */
  origin?: FieldOrigin;
}) {
  const { t } = useTranslation();
  const field = systemField(id);
  if (!field) return null;
  const label = fieldLabel(field, t);
  return (
    <div data-system-field={id}
      className="grid scroll-mt-4 grid-cols-1 gap-x-4 gap-y-0.5 px-3 py-2 text-sm transition-colors data-highlight:bg-primary/10 @lg:grid-cols-[minmax(9rem,16rem)_minmax(0,1fr)]">
      <dt className="text-muted-fg">{label}</dt>
      <dd className="flex min-w-0 flex-col gap-0.5">
        <span className="flex min-w-0 items-start gap-1">
          <span data-system-value
            className={cx("min-w-0", mono ? "font-mono text-xs leading-5 break-all" : "break-words",
              tone === "failed" && "text-failed", tone === "muted" && "text-muted-fg")}>
            {children}
          </span>
          {copy && <CopyButton text={copy} label={t("settings.system.copyValue", { label })} className="-my-0.5 shrink-0" />}
          {action}
        </span>
        {detail && <span className="text-muted-fg min-w-0 text-xs break-words">{detail}</span>}
        <FieldMeta field={field} label={label} origin={origin} />
      </dd>
    </div>
  );
}

/** A variável da linha, de onde vem o valor e o link de ajuda; também nas linhas próprias (CLIs, ferramentas). */
export function FieldMeta({ field, label, origin: known }: { field: SystemField; label: string; origin?: FieldOrigin }) {
  const { t } = useTranslation();
  const { envSet } = useContext(SystemRowContext);
  const origin = known ?? fieldOrigin(field, envSet);
  return (
    <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-xs">
      {(field.env ?? []).map((name) => (
        <span key={name} className="inline-flex items-center">
          <code className="font-mono">{name}</code>
          <CopyButton text={name} label={t("settings.system.copyVariable", { name })} className="-my-0.5" />
        </span>
      ))}
      {origin && (
        <span className={cx("border-line rounded-pill border px-1.5 leading-4", origin === "env" && "text-fg")}>
          {t(`settings.system.origin.${origin}`)}
        </span>
      )}
      <HelpLink href={fieldDoc(field)} label={t("settings.system.help", { label })} />
    </span>
  );
}

export function HelpLink({ href, label, children }: { href: string; label: string; children?: ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" aria-label={children ? undefined : label} title={label}
      onClick={(e) => {
        e.preventDefault();
        void openExternal(href);
      }}
      className="hover:text-fg focus-visible:outline-primary inline-flex items-center gap-1 rounded-sm underline-offset-2 hover:underline">
      <CircleHelpIcon aria-hidden className="size-3.5" />
      {children}
    </a>
  );
}
