declare module "virtual:av-docs" {
  export const pages: import("../build/doc-index").DocMeta[];
  export const categories: Record<string, { pt: string; en: string }>;
  export const icons: Record<string, import("lucide-react").LucideIcon>;
}
