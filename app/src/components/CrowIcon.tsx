import { forwardRef } from "react";
import type { LucideProps } from "lucide-react";
import { artSvg } from "@/lib/avatars";

// O desenho é o de `assets/avatars/crow.svg` (do próprio app), sem a moldura e sem o fundo.
const CROW = artSvg("crow")!.replace(/^[\s\S]*?<rect[^>]*>/, "").replace("</svg>", "");

/** O Coveiro: um corvo preto, de frente. Tem as próprias cores: o preto é mais fundo que o do tema escuro. Aceita as propriedades de um ícone do lucide,
 *  para servir às ações e aos botões. */
export const CrowIcon = forwardRef<SVGSVGElement, LucideProps>(function CrowIcon({ size = 24, color: _color, strokeWidth: _width, absoluteStrokeWidth: _absolute, children: _children, ...props }, ref) {
  return <svg ref={ref} xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width={size} height={size} fill="none" aria-hidden {...props} dangerouslySetInnerHTML={{ __html: CROW }} />;
});
