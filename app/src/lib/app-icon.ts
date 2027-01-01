// O ícone do app: a coruja, ou um da loja. A interface desenha, e o shell recebe os pixels para a janela e a bandeja (`app_icon.rs`).
import { useContext, useEffect } from "react";
import { PackageArtContext } from "@/lib/package-art";
import { useUserSettings } from "@/lib/settings-context";
import { tauri } from "@/lib/tauri";

/** O lado do desenho que o shell recebe; o mesmo `SIZE` do `app_icon.rs`. */
const SIZE = 128;
export const APP_ICON = "/app-icon.svg";

/** O endereço do ícone em uso. Enquanto a imagem de um da loja não chega, e se ela falhar, vale o do app. */
export function useAppIcon(): { url: string; loading: boolean } {
  const { appIcon } = useUserSettings();
  const { icons, loading } = useContext(PackageArtContext);
  const own = icons.get(appIcon);
  return { url: own ?? APP_ICON, loading: appIcon !== "default" && !own && loading };
}

async function pixels(url: string): Promise<string> {
  const image = new Image();
  image.src = url;
  await image.decode();
  const context = Object.assign(document.createElement("canvas"), { width: SIZE, height: SIZE }).getContext("2d");
  if (!context) throw new Error("sem canvas para desenhar o ícone");
  context.imageSmoothingQuality = "high";
  context.drawImage(image, 0, 0, SIZE, SIZE);
  const { data } = context.getImageData(0, 0, SIZE, SIZE);
  let text = "";
  for (let i = 0; i < data.length; i += 0x8000) text += String.fromCharCode(...data.subarray(i, i + 0x8000));
  return btoa(text);
}

/** Leva o ícone em uso à aba do navegador e, no app desktop, à janela e à bandeja. */
export function AppIconSync() {
  const { url, loading } = useAppIcon();
  useEffect(() => {
    // A janela já abriu com o ícone certo: trocar pelo do app enquanto o da loja carrega só piscaria.
    if (loading) return;
    let current = true;
    const link = document.querySelector('link[rel="icon"]');
    // O tipo do arquivo escrito no HTML é o do ícone do app, e um da loja pode ser PNG.
    link?.removeAttribute("type");
    link?.setAttribute("href", url);
    void (async () => {
      const shell = tauri();
      if (!shell) return;
      try {
        const drawn = url === APP_ICON ? null : await pixels(url);
        if (current) await shell.core.invoke("set_app_icon", { pixels: drawn });
      } catch (error) {
        // Um shell antigo não tem o comando.
        console.warn("o ícone não chegou à janela", error);
      }
    })();
    return () => { current = false; };
  }, [url, loading]);
  return null;
}
