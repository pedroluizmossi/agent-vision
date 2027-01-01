declare module "virtual:av-docs" {
  export const pages: import("../build/doc-index").DocMeta[];
  export const categories: Record<string, { pt: string; en: string; icon: string }>;
  export const icons: Record<string, import("lucide-react").LucideIcon>;
}

declare module "virtual:av-doc-search" {
  const sections: Record<string, ReturnType<typeof import("../build/doc-index").searchSections>>;
  export default sections;
}
