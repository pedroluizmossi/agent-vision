import { useId, type ReactNode } from "react";
import { PreferenceHelp } from "@/components/settings/PreferenceControls";
import { cx } from "@/lib/cx";

/** Um assunto da página: título em cima e as linhas (`SettingLine`) numa caixa só, separadas por um fio. */
export function SettingsGroup({ id, title, description, boxClassName = "border-line divide-line", children }: {
  /** Entrada do registro que o grupo inteiro representa, para a busca destacar. */
  id?: string;
  title: ReactNode;
  description?: ReactNode;
  /** Cor e traço da caixa. */
  boxClassName?: string;
  children: ReactNode;
}) {
  const heading = useId();
  return (
    <section aria-labelledby={heading} data-setting={id} className="flex min-w-0 flex-col gap-2 rounded-lg data-highlight:bg-primary/10">
      <div className="flex flex-col gap-0.5">
        <h3 id={heading} className="text-sm font-medium">{title}</h3>
        {description && <p className="text-muted-fg text-[13px]">{description}</p>}
      </div>
      <div className={cx("flex min-w-0 flex-col divide-y rounded-lg border", boxClassName)}>{children}</div>
    </section>
  );
}

/**
 * Uma linha: rótulo e explicação à esquerda, controle à direita, e `detail` embaixo. A explicação é uma
 * frase curta, com o que a opção faz; o resto vai em `help`, no "?". Na largura pequena, o controle desce, menos o pequeno
 * (`inline`: chave, rosto). O rótulo é só visual: o controle leva o próprio nome acessível.
 */
export function SettingLine({ id, label, hint, help, detail, inline, className, children }: {
  id?: string;
  label: ReactNode;
  hint?: ReactNode;
  help?: string;
  detail?: ReactNode;
  inline?: boolean;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <div data-setting={id} className={cx("@container min-w-0 px-3 data-highlight:bg-primary/10", className ?? "py-3")}>
      <div className={cx("flex justify-between", inline ? "items-center gap-4" : "flex-col gap-2 @md:flex-row @md:items-center @md:gap-6")}>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="flex min-w-0 items-center gap-1 text-sm font-medium">
            <span className="min-w-0 break-words">{label}</span>
            {help && <PreferenceHelp label={typeof label === "string" ? label : ""} description={help} />}
          </span>
          {hint && <div className="text-muted-fg min-w-0 text-[13px] break-words">{hint}</div>}
        </div>
        {children && <div className="flex min-w-0 shrink-0 flex-wrap items-center gap-2 @md:justify-end">{children}</div>}
      </div>
      {detail && <div className="mt-1.5 flex flex-col gap-1">{detail}</div>}
    </div>
  );
}
