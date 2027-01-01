// O nome de um item de pacote da loja dentro do app: `pkg:<pacote>/<item>`. É o que fica gravado nas preferências, no lugar do id de
// um tema, visual ou mascote que vem com o app.
import type { PackageItem } from "@/api";

export type PackageType = PackageItem["type"];
export const PACKAGE_TYPES = ["theme", "skin", "mascot", "icon", "plugin", "connection", "skill", "preset", "workflow"] as const satisfies readonly PackageType[];

/**
 * O que um tipo pode fazer, e por isso o que a loja pergunta antes de instalar: mudar a aparência, rodar código ou virar algo da pessoa
 * (uma conexão, uma skill, um preset, um workflow), que ela lê antes. Um pacote tem uma classe só.
 */
export type PackageClass = "look" | "plugin" | "owned";
export const classOf = (type: PackageType): PackageClass =>
  type === "plugin" ? "plugin" : type === "theme" || type === "skin" || type === "mascot" || type === "icon" ? "look" : "owned";

/** Como a loja junta os tipos no filtro. */
export const STORE_GROUPS = {
  plugin: ["plugin"], connection: ["connection"], guide: ["skill", "preset"], workflow: ["workflow"], look: ["theme", "skin", "mascot", "icon"],
} as const satisfies Record<string, readonly PackageType[]>;
export type StoreGroup = keyof typeof STORE_GROUPS;
export const STORE_GROUP_IDS = Object.keys(STORE_GROUPS) as StoreGroup[];

/** O grupo de um valor da URL, que pode ser o próprio grupo ou um tipo de dentro dele. */
export const storeGroup = (value: unknown): StoreGroup | undefined =>
  STORE_GROUP_IDS.find((group) => group === value || (STORE_GROUPS[group] as readonly unknown[]).includes(value));

export type PackageItemId = `pkg:${string}/${string}`;

const FORMAT = /^pkg:([a-z][a-z0-9-]{0,39})\/([a-z][a-z0-9-]{0,39})$/;

export const packageItemId = (pkg: string, item: string): PackageItemId => `pkg:${pkg}/${item}`;
export const isPackageItem = (value: unknown): value is PackageItemId => typeof value === "string" && FORMAT.test(value);
/** O pacote de onde um item vem; `null` no que é do próprio app. */
export const packageOf = (value: string): string | null => FORMAT.exec(value)?.[1] ?? null;
