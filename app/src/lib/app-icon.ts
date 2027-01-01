// O ícone do app: uma das corujas, que são arquivos prontos, ou um mascote, no mesmo visual em que ele aparece no Mundo e no campo da
// conversa. O mascote de uma folha de gestos é recortado aqui, e o shell recebe os pixels dele (`app_icon.rs`).
import { useContext, useEffect, useState } from "react";
import { moodOn, PackageArtContext, useMascotLooks, useNeedArt, useSkin } from "@/lib/package-art";
import { packageOf } from "@/lib/package-id";
import { useUserSettings } from "@/lib/settings-context";
import { tauri } from "@/lib/tauri";
import { APP_ICONS, DEFAULT_SETTINGS, isOneOf, type AppIcon } from "@/lib/user-settings";

/** O lado do desenho de um mascote; o mesmo `SIZE` do `app_icon.rs`. */
const SIZE = 128;

/** As corujas e os mascotes do app em SVG, em `public/app-icons/`. Os PNG do shell (`src-tauri/icons/`) saem das corujas daqui. */
export const appIconUrl = (icon: string) => `/app-icons/${icon}.svg`;

/** De onde o desenho sai: um arquivo inteiro ou um quadro de uma folha de gestos. */
interface Source {
  src: string;
  frame?: { index: number; count: number };
}

function useSource(icon: AppIcon): Source | null {
  const { loading } = useContext(PackageArtContext);
  const look = useMascotLooks(useSkin(useUserSettings().liveSkin));
  useNeedArt(icon);
  if (isOneOf(APP_ICONS, icon)) return { src: appIconUrl(icon) };
  const found = look(icon);
  const { sheet } = found;
  const src = sheet?.urls[icon];
  if (sheet && src) {
    const mood = sheet.moods.indexOf(moodOn(found, "working"));
    return { src, frame: { index: Math.max(0, mood) * sheet.frames, count: sheet.moods.length * sheet.frames } };
  }
  if (!packageOf(icon)) return { src: appIconUrl(icon) };
  return loading ? null : { src: appIconUrl(DEFAULT_SETTINGS.appIcon) };
}

function canvas(width: number, height: number) {
  const element = Object.assign(document.createElement("canvas"), { width, height });
  const context = element.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("sem canvas para desenhar o ícone");
  return { element, context };
}

/** Tira a sombra do chão, que é preta e translúcida, e devolve onde o mascote está. */
export function trimMascot({ data, width, height }: Pick<ImageData, "data" | "width" | "height">) {
  let [left, top, right, bottom] = [width, height, 0, 0];
  for (let i = 0; i < data.length; i += 4) {
    if (data[i + 3]! < 200 && Math.max(data[i]!, data[i + 1]!, data[i + 2]!) < 60) data[i + 3] = 0;
    if (data[i + 3] === 0) continue;
    const [x, y] = [(i / 4) % width, Math.floor(i / 4 / width)];
    [left, top, right, bottom] = [Math.min(left, x), Math.min(top, y), Math.max(right, x + 1), Math.max(bottom, y + 1)];
  }
  return { left, top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
}

async function draw({ src, frame }: Source) {
  const image = new Image();
  image.src = src;
  await image.decode();
  const out = canvas(SIZE, SIZE);
  if (!frame) {
    out.context.drawImage(image, 0, 0, SIZE, SIZE);
    return out;
  }
  const [width, height] = [Math.floor(image.naturalWidth / frame.count), image.naturalHeight];
  const cut = canvas(width, height);
  cut.context.drawImage(image, -frame.index * width, 0);
  const pixels = cut.context.getImageData(0, 0, width, height);
  const box = trimMascot(pixels);
  cut.context.putImageData(pixels, 0, 0);
  const side = Math.max(box.width, box.height, 1);
  // Ampliado, só em vezes inteiras: os pixels da arte continuam do mesmo tamanho.
  const zoom = side <= SIZE ? Math.floor(SIZE / side) : SIZE / side;
  const [w, h] = [box.width * zoom, box.height * zoom];
  out.context.imageSmoothingEnabled = zoom < 1;
  out.context.imageSmoothingQuality = "high";
  out.context.drawImage(cut.element, box.left, box.top, box.width, box.height, Math.round((SIZE - w) / 2), Math.round((SIZE - h) / 2), w, h);
  return out;
}

const cuts = new Map<string, Promise<string>>();
/** O endereço de um quadro recortado, que vale enquanto a janela estiver aberta. */
function cutUrl(source: Source): Promise<string> {
  const key = `${source.src} ${source.frame?.index}`;
  const known = cuts.get(key);
  if (known) return known;
  const made = draw(source).then(({ element }) => new Promise<string>((resolve, reject) =>
    element.toBlob((blob) => (blob ? resolve(URL.createObjectURL(blob)) : reject(new Error("o ícone não virou imagem"))))));
  cuts.set(key, made);
  return made;
}

/** O endereço do desenho de um ícone; `undefined` enquanto a imagem dele não chega. */
export function useAppIconUrl(icon: AppIcon): string | undefined {
  const source = useSource(icon);
  const [src, index, count] = [source?.src, source?.frame?.index, source?.frame?.count];
  const key = `${src} ${index}`;
  const [cut, setCut] = useState<{ key: string; url: string }>();
  useEffect(() => {
    if (!src || index == null || count == null) return;
    let here = true;
    cutUrl({ src, frame: { index, count } }).catch(() => appIconUrl(DEFAULT_SETTINGS.appIcon)).then((url) => { if (here) setCut({ key, url }); });
    return () => { here = false; };
  }, [src, index, count, key]);
  return index == null ? src : cut?.key === key ? cut.url : undefined;
}

function base64(bytes: Uint8ClampedArray): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

async function tellShell(icon: AppIcon, url: string, current: () => boolean) {
  const shell = tauri();
  if (!shell) return;
  try {
    const own = APP_ICONS.find((name) => url === appIconUrl(name));
    const args = own ? { name: own } : { name: "mascot", pixels: base64((await draw({ src: url })).context.getImageData(0, 0, SIZE, SIZE).data) };
    if (current()) await shell.core.invoke("set_app_icon", args);
  } catch (error) {
    // Um shell antigo não tem o comando, ou não conhece os mascotes.
    console.warn(`o ícone ${icon} não chegou à janela`, error);
  }
}

/** Leva o ícone escolhido à aba do navegador e, no app desktop, à janela e à bandeja. */
export function AppIconSync() {
  const { appIcon } = useUserSettings();
  const url = useAppIconUrl(appIcon);
  useEffect(() => {
    if (!url) return;
    let here = true;
    const link = document.querySelector('link[rel="icon"]');
    link?.setAttribute("type", url.endsWith(".svg") ? "image/svg+xml" : "image/png");
    link?.setAttribute("href", url);
    void tellShell(appIcon, url, () => here);
    return () => { here = false; };
  }, [appIcon, url]);
  return null;
}
