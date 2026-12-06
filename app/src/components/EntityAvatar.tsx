/**
 * Rosto de um preset ou de um bot.
 *
 *   <EntityAvatar avatar={preset.avatar} name={preset.name} size="sm" />
 *
 * - `avatar`: o `Avatar` guardado (arte, ícone + cor ou imagem enviada). Vazio, ou uma arte/ícone que esta versão
 *   do app não conhece: a arte padrão do `name` (`defaultAvatar`), sempre a mesma para o mesmo nome.
 * - `size`: `xs` 20px (linhas densas), `sm` 24px (listas), `md` 32px, `lg` 48px (cabeçalhos), `xl` 96px (cartão
 *   grande, prévia do seletor). Padrão `sm`.
 * - Decorativo (`aria-hidden`): o nome vem escrito ao lado. Os cantos seguem a preferência de arredondamento.
 * - Imagem enviada vem do daemon com o token (`api.avatarBlob`); se ela sumiu, mostra a arte padrão.
 */
import type { CSSProperties } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type Avatar } from "@/api";
import { useObjectUrl } from "@/lib/attachments";
import { AVATAR_ICONS, artSvg, avatarHue, defaultAvatar, shownAvatar } from "@/lib/avatars";
import { cx } from "@/lib/cx";

export type AvatarSize = "xs" | "sm" | "md" | "lg" | "xl";

const BOX: Record<AvatarSize, string> = {
  xs: "size-5 rounded-sm",
  sm: "size-6 rounded-sm",
  md: "size-8 rounded-md",
  lg: "size-12 rounded-lg",
  xl: "size-24 rounded-xl",
};
const GLYPH: Record<AvatarSize, string> = {
  xs: "size-3",
  sm: "size-3.5",
  md: "size-4.5",
  lg: "size-6",
  xl: "size-12",
};

export function EntityAvatar({
  avatar,
  name,
  size = "sm",
  className,
}: {
  avatar?: Avatar | null;
  name: string;
  size?: AvatarSize;
  className?: string;
}) {
  const shown = shownAvatar(avatar, name);
  const box = cx("inline-flex shrink-0 items-center justify-center overflow-hidden", BOX[size], className);
  if (shown.kind === "image") return <UploadedAvatar id={shown.id} name={name} size={size} className={className} />;
  return <Painted avatar={shown} size={size} className={box} />;
}

function Painted({ avatar, size, className }: { avatar: Avatar; size: AvatarSize; className: string }) {
  const style = { "--avatar-hue": avatarHue(avatar) } as CSSProperties;
  if (avatar.kind === "icon") {
    const Icon = AVATAR_ICONS[avatar.icon]!;
    return (
      <span aria-hidden data-av-avatar="icon" data-neutral={avatar.color === "slate" ? "" : undefined} style={style} className={className}>
        <Icon aria-hidden className={GLYPH[size]} />
      </span>
    );
  }
  const svg = avatar.kind === "art" ? artSvg(avatar.id) : undefined;
  // O SVG é um arquivo do próprio app (`assets/avatars/`), nunca conteúdo de fora.
  return <span aria-hidden data-av-avatar="art" style={style} className={className} dangerouslySetInnerHTML={{ __html: svg ?? "" }} />;
}

function UploadedAvatar({ id, name, size, className }: { id: string; name: string; size: AvatarSize; className?: string }) {
  const image = useQuery({
    queryKey: ["avatar-image", id],
    queryFn: () => api.avatarBlob(id),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  const src = useObjectUrl(image.data);
  const box = cx("inline-flex shrink-0 overflow-hidden", BOX[size], className);
  if (image.isError) return <Painted avatar={defaultAvatar(name)} size={size} className={box} />;
  return (
    <span aria-hidden data-av-avatar="image" className={cx(box, "bg-muted")}>
      {src && <img src={src} alt="" draggable={false} className="size-full object-cover" />}
    </span>
  );
}
