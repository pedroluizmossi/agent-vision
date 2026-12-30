import type { ComponentProps } from "react";
import { Button } from "@ui-sdk/react/button";

// O `data-slot` próprio tira o botão do desenho do `web.css` e dos temas; o comportamento segue o do ui-sdk.
const plain = (props: ComponentProps<"button">) => <button {...props} data-slot="plain-button" />;

/** Botão sem desenho: texto clicável, linha de lista, miniatura. Para um botão com cara de botão, use `Button`. */
export function PlainButton(props: Omit<ComponentProps<typeof Button>, "render">) {
  return <Button {...props} render={plain} />;
}
