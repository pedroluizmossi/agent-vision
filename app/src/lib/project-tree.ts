import { isWithin, joinSegments, pathSegments, samePath, sameSegment } from "@/lib/paths";

/**
 * Uma pasta do disco com projetos dentro. Pastas que só levam a outra viram uma linha (`devops / k8s`), para a
 * hierarquia funda caber na lateral estreita.
 */
export type FolderNode<T> = {
  path: string;
  name: string;
  /** Projetos cadastrados na própria pasta, que também contém outros. */
  own: T[];
  folders: FolderNode<T>[];
  items: T[];
};

type Entry<T> = { item: T; path: string; name: string };

const startsWith = (path: string[], prefix: string[], windows: boolean) =>
  prefix.length <= path.length && prefix.every((part, i) => sameSegment(part, path[i], windows));

/**
 * A árvore das pastas que os projetos têm em comum para baixo: a raiz devolvida é a pasta comum a todos, que não
 * aparece. Com todos na mesma pasta, ela vem sem subpastas, ou seja, uma lista.
 */
export function folderTree<T>(entries: Entry<T>[], locale?: string): FolderNode<T> {
  const placed = entries.map((entry) => ({ ...entry, ...pathSegments(entry.path) }));
  const folders = placed.map((a) => {
    const contains = placed.some((b) => b !== a && a.windows === b.windows &&
      b.segments.length > a.segments.length && startsWith(b.segments, a.segments, a.windows));
    return { ...a, contains, folder: contains ? a.segments : a.segments.slice(0, -1) };
  });
  const leaves = folders.filter((f) => !f.contains);
  let common = leaves[0]?.folder ?? [];
  for (const { folder, windows } of leaves) {
    let n = 0;
    while (n < common.length && n < folder.length && sameSegment(common[n], folder[n], windows)) n++;
    common = common.slice(0, n);
  }

  const node = (segments: string[], windows: boolean): FolderNode<T> =>
    ({ path: joinSegments(segments, windows), name: segments.at(-1) ?? "", own: [], folders: [], items: [] });
  const root = node(common, leaves[0]?.windows ?? false);
  const names = new Map<T, string>();
  for (const { item, name, folder, windows, contains } of folders) {
    names.set(item, name);
    let at = root;
    for (let depth = common.length; depth < folder.length; depth++) {
      let next = at.folders.find((f) => sameSegment(pathSegments(f.path).segments.at(-1)!, folder[depth], windows));
      if (!next) at.folders.push((next = node(folder.slice(0, depth + 1), windows)));
      at = next;
    }
    (contains ? at.own : at.items).push(item);
  }

  const tidy = (folder: FolderNode<T>): FolderNode<T> => {
    const inner = folder.folders.map(tidy);
    if (folder !== root && inner.length === 1 && folder.own.length + folder.items.length === 0) {
      return { ...inner[0], name: `${folder.name} / ${inner[0].name}` };
    }
    const byName = (a: T, b: T) => names.get(a)!.localeCompare(names.get(b)!, locale);
    return {
      ...folder,
      own: folder.own.sort(byName),
      items: folder.items.sort(byName),
      folders: inner.sort((a, b) => a.name.localeCompare(b.name, locale)),
    };
  };
  return tidy(root);
}

/** Todos os projetos da pasta, em qualquer nível. */
export function folderItems<T>(node: FolderNode<T>): T[] {
  return [...node.own, ...node.folders.flatMap(folderItems), ...node.items];
}

/** Uma pasta com os projetos que estão direto nela; `name` vazio é a raiz, que não tem título. */
export type FolderSection<T> = { path: string; name: string; items: T[] };

/** A árvore em seções, para listas sem níveis (seletor, Serviços): o título leva o caminho (`empresa / azure`). */
export function folderSections<T>(root: FolderNode<T>): FolderSection<T>[] {
  const walk = (node: FolderNode<T>, name: string): FolderSection<T>[] => [
    { path: node.path, name, items: [...node.own, ...node.items] },
    ...node.folders.flatMap((folder) => walk(folder, name ? `${name} / ${folder.name}` : folder.name)),
  ];
  return walk(root, "").filter((section) => section.items.length > 0);
}

/** O projeto para começar: o primeiro sem outro dentro. A pasta que só guarda projetos raramente é a desejada. */
export function firstProject<T extends { path: string }>(projects: T[]): T | undefined {
  return projects.find((a) => !projects.some((b) => isWithin(b.path, a.path) && !samePath(a.path, b.path))) ?? projects[0];
}
