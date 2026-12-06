// Um par rótulo e valor dos painéis de detalhes (tarefa e chat).
import type { ReactNode } from "react";
import type { Brand } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { BrandDot } from "./StatusBadge";

export function Meta({
  label,
  value,
  mono,
  wide,
  brand,
}: {
  label: string;
  value: ReactNode;
  mono?: boolean;
  wide?: boolean;
  brand?: Brand;
}) {
  return (
    <div className={cx("min-w-0", wide && "col-span-2 sm:max-w-md")}>
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className={cx("mt-0.5 truncate tabular-nums", mono && "font-mono text-xs leading-5")} title={typeof value === "string" ? value : undefined}>
        {brand && <BrandDot brand={brand} className="mr-1.5 align-middle" />}
        {value}
      </dd>
    </div>
  );
}
