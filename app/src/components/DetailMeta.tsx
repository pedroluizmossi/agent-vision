// Um par rótulo e valor dos painéis de detalhes.
import type { ReactNode } from "react";
import type { Brand } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { CopyButton } from "./CopyButton";
import { BrandDot } from "./StatusBadge";

export function Meta({
  label,
  value,
  mono,
  wide,
  wrap,
  brand,
  copy,
}: {
  label: string;
  value: ReactNode;
  mono?: boolean;
  wide?: boolean;
  wrap?: boolean;
  brand?: Brand;
  copy?: { text: string; label: string };
}) {
  return (
    <div className={cx("min-w-0", wide && "col-span-2 sm:max-w-md")}>
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className={cx("mt-0.5 tabular-nums", copy && "group flex items-center gap-1", mono && "font-mono text-xs leading-5")}>
        <span className={cx("block min-w-0", wrap ? "wrap-break-word" : "truncate")} title={typeof value === "string" ? value : undefined}>
          {brand && <BrandDot brand={brand} className="mr-1.5 align-middle" />}
          {value}
        </span>
        {copy && <CopyButton {...copy} className="shrink-0 pointer-fine:opacity-0 pointer-fine:group-hover:opacity-100 pointer-fine:group-focus-within:opacity-100" />}
      </dd>
    </div>
  );
}
