import * as React from "react"
import {
  createHighlighterCore,
  type GrammarState,
  type HighlighterCore,
} from "shiki/core"
import { createJavaScriptRegexEngine } from "shiki/engine/javascript"
import { ansiVar, codeVar, TERMINAL_COLORS, type CodeColor } from "@/lib/package-themes"

// Add the languages you need. Each one loads the first time it is used.
const languages = {
  bash: () => import("shiki/langs/shellscript.mjs"),
  css: () => import("shiki/langs/css.mjs"),
  diff: () => import("shiki/langs/diff.mjs"),
  html: () => import("shiki/langs/html.mjs"),
  javascript: () => import("shiki/langs/javascript.mjs"),
  json: () => import("shiki/langs/json.mjs"),
  jsx: () => import("shiki/langs/jsx.mjs"),
  markdown: () => import("shiki/langs/markdown.mjs"),
  python: () => import("shiki/langs/python.mjs"),
  sql: () => import("shiki/langs/sql.mjs"),
  tsx: () => import("shiki/langs/tsx.mjs"),
  typescript: () => import("shiki/langs/typescript.mjs"),
  yaml: () => import("shiki/langs/yaml.mjs"),
}

const aliases: Record<string, keyof typeof languages> = {
  js: "javascript",
  md: "markdown",
  py: "python",
  sh: "bash",
  shell: "bash",
  shellscript: "bash",
  ts: "typescript",
  yml: "yaml",
  zsh: "bash",
}

// Os temas do GitHub usam poucas cores, e cada uma tem um papel. A cor vira `var(--av-code-<papel>, <a do GitHub>)`: trocar as cores do
// código é só CSS, sem marcar tudo de novo.
const roles: Record<string, CodeColor> = {
  "#6a737d": "comment",
  "#d73a49": "keyword", "#f97583": "keyword",
  "#032f62": "string", "#9ecbff": "string", "#dbedff": "string",
  "#005cc5": "constant", "#79b8ff": "constant",
  "#6f42c1": "function", "#b392f0": "function",
  "#e36209": "variable", "#ffab70": "variable",
  "#22863a": "tag", "#85e89d": "tag",
}

const ansiNames = TERMINAL_COLORS.map((name) => [`terminal.ansi${name.replace(/(^|-)(\w)/g, (_, _dash, letter: string) => letter.toUpperCase())}`, name] as const)

/** A variável de cada cor de um tema: no texto com ANSI, a do terminal. */
function variables(theme: { colors?: Record<string, string> }, ansi: boolean) {
  const found = new Map<string, string>()
  if (!ansi) for (const [hex, role] of Object.entries(roles)) found.set(hex, codeVar(role))
  else for (const [key, name] of ansiNames) {
    const hex = theme.colors?.[key]?.toLowerCase()
    if (hex && !found.has(hex)) found.set(hex, ansiVar(name))
  }
  return found
}

const SIDES = [["--shiki-light", "github-light"], ["--shiki-dark", "github-dark"]] as const

let highlighter: Promise<HighlighterCore> | undefined

function getHighlighter() {
  highlighter ??= createHighlighterCore({
    themes: [
      import("shiki/themes/github-light.mjs"),
      import("shiki/themes/github-dark.mjs"),
    ],
    langs: [],
    engine: createJavaScriptRegexEngine({ forgiving: true }),
  }).catch((error: unknown) => {
    // Um arquivo que não chegou não pode deixar todo código sem cor até reabrir o app.
    highlighter = undefined
    throw error
  })

  return highlighter
}

function getLanguage(language: string) {
  const name = language.toLowerCase()

  if (name === "ansi") {
    return name
  }

  if (name in languages) {
    return name as keyof typeof languages
  }

  return aliases[name] ?? null
}

// Loads a language and returns a highlighter for it, or null for a language
// that is not listed.
export async function loadHighlighter(language: string) {
  const lang = getLanguage(language)

  if (!lang) {
    return null
  }

  const shiki = await getHighlighter()

  if (lang !== "ansi" && !shiki.getLoadedLanguages().includes(lang)) {
    await shiki.loadLanguage(languages[lang])
  }

  let sides: (readonly [string, Map<string, string>])[] | undefined
  const styles = new Map<string, React.CSSProperties>()
  const styleOf = (style: Record<string, string>) => {
    sides ??= SIDES.map(([side, theme]) => [side, variables(shiki.getTheme(theme), lang === "ansi")] as const)
    const key = Object.values(style).join("|")
    let themed = styles.get(key)
    if (!themed) {
      const next = { ...style }
      for (const [side, names] of sides) {
        const name = names.get(style[side]?.toLowerCase() ?? "")
        if (name) next[side] = `var(${name}, ${style[side]})`
      }
      styles.set(key, (themed = next as React.CSSProperties))
    }
    return themed
  }

  return {
    // Returns one React node per line, and the grammar state after the last
    // line. Pass that state back to continue where the code left off.
    highlight(code: string, state?: GrammarState) {
      const tokenize = (text: string) =>
        shiki.codeToTokens(text, {
          lang,
          themes: { light: "github-light", dark: "github-dark" },
          defaultColor: false,
          grammarState: state,
        }).tokens

      // ANSI has no grammar state, so each line is tokenized on its own and
      // gets the same colors whether it arrives in one piece or streams.
      const tokens =
        lang === "ansi"
          ? code.split("\n").flatMap((line) => tokenize(line))
          : tokenize(code)

      return {
        lines: tokens.map((line) =>
          line.map((token, index) => (
            <span
              key={index}
              style={styleOf(token.htmlStyle as Record<string, string>)}
              className="text-(--shiki-light) dark:text-(--shiki-dark)"
            >
              {token.content}
            </span>
          ))
        ),
        state: shiki.getLastGrammarState(tokens),
      }
    },
  }
}

// Returns one React node per line, or null for a language that is not listed.
export async function highlightCode(code: string, language: string) {
  const highlighter = await loadHighlighter(language)

  return highlighter ? highlighter.highlight(code).lines : null
}
