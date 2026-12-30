// O nome de um item de pacote da loja dentro do app: `pkg:<pacote>/<item>`. É o que fica gravado nas preferências, no lugar do id de
// um tema, visual ou mascote que vem com o app.
import type { PackageItem } from "@/api";

export type PackageType = PackageItem["type"];
export const PACKAGE_TYPES = ["theme", "skin", "mascot"] as const satisfies readonly PackageType[];

export type PackageItemId = `pkg:${string}/${string}`;

const FORMAT = /^pkg:([a-z][a-z0-9-]{0,39})\/([a-z][a-z0-9-]{0,39})$/;

export const packageItemId = (pkg: string, item: string): PackageItemId => `pkg:${pkg}/${item}`;
export const isPackageItem = (value: unknown): value is PackageItemId => typeof value === "string" && FORMAT.test(value);
/** O pacote de onde um item vem; `null` no que é do próprio app. */
export const packageOf = (value: string): string | null => FORMAT.exec(value)?.[1] ?? null;
