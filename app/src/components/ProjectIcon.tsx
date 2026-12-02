import type { CSSProperties } from "react";
import { FolderIcon } from "lucide-react";
import { projectColor } from "@/lib/project-color";
import { cx } from "@/lib/cx";

/**
 * Ícone de um projeto: a pasta. O invólucro leva a cor e a inicial do projeto (`--av-line`, `data-initial`)
 * para os temas que desenham outra coisa no lugar: o Metrô troca a pasta pelo selo redondo da linha. A cor é a
 * do projeto (`lib/project-color.ts`), a mesma da série dele no gráfico do Uso. Decorativo: o nome vem escrito ao
 * lado.
 */
export function ProjectIcon({ name, className, dim = false }: { name: string; className?: string; dim?: boolean }) {
  const style = { "--av-line": projectColor(name) } as CSSProperties;
  return (
    <span aria-hidden data-av-project-mark data-initial={name.trim().charAt(0).toUpperCase() || "?"} style={style} className="relative inline-flex shrink-0">
      <FolderIcon aria-hidden className={cx("text-muted-fg shrink-0", dim && "opacity-50", className)} />
    </span>
  );
}
