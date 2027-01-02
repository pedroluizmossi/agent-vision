// Põe a aparência salva no <html> antes da primeira pintura. Sem isto, o tema só entra quando o React monta e
// a janela abre no padrão do Carbono. É um arquivo à parte porque a CSP do desktop recusa script embutido na
// página, e não é módulo porque um módulo só roda depois da pintura.
// Os campos são os de `APPEARANCE` (`src/lib/user-settings.ts`); `appearance-boot.test.ts` confere. Valor
// inválido não casa com nenhuma regra do CSS e o app o corrige ao montar.
(function () {
  try {
    var saved = JSON.parse(localStorage.getItem("av.settings") || "null") || {};
    var fields = {
      "data-av-glass-transparency": "glassTransparency",
      "data-av-glass-blur": "glassBlur",
      "data-av-glass-shine": "glassShine",
      "data-av-glass-depth": "glassDepth",
      "data-av-glass-backdrop": "glassBackdrop",
      "data-av-theme": "theme",
      "data-av-preset": "preset",
      "data-av-title-font": "titleFont",
      "data-av-figure-font": "figureFont",
      "data-av-ui-font": "uiFont",
      "data-av-text-font": "textFont",
      "data-av-code-font": "codeFont",
      "data-av-accent": "accent",
      "data-av-accent-places": "accentPlaces",
      "data-av-main-surface": "mainSurface",
      "data-av-shape": "shape",
      "data-av-font-size": "fontSize",
      "data-av-density": "density",
      "data-av-panes": "panes",
      "data-av-pane-gap": "paneGap",
      "data-av-radius": "radius",
      "data-av-motion": "reduceMotion",
      "data-av-code-size": "codeFontSize",
      "data-av-text-motion": "textAnimation",
    };
    for (var name in fields) {
      var value = saved[fields[name]];
      // Lista vira palavras separadas por espaço, como em `applyAppearance`.
      if (Array.isArray(value)) value = value.join(" ");
      if (typeof value === "string") document.documentElement.setAttribute(name, value);
    }
    ["title", "figure", "ui", "text", "code"].forEach(function (role) {
      var family = saved[role + "Font"];
      if (typeof family === "string" && /^[a-z-]+$/.test(family)) {
        document.documentElement.style.setProperty("--av-choice-" + role, "var(--av-family-" + family + ")");
      }
    });
    // As fontes instaladas, pela mesma regra de `fontName` (`INSTALLED_FONTS`): só o nome, entre aspas.
    var fonts = {
      "--av-installed-title": "titleFontName",
      "--av-installed-figure": "figureFontName",
      "--av-installed-ui": "uiFontName",
      "--av-installed-text": "textFontName",
      "--av-installed-code": "codeFontName",
    };
    for (var prop in fonts) {
      var font = saved[fonts[prop]];
      if (typeof font === "string") font = font.trim().replace(/\s+/g, " ");
      if (typeof font === "string" && font && font.length <= 60 && /^[\p{L}\p{N} ._-]+$/u.test(font)) {
        document.documentElement.style.setProperty(prop, '"' + font + '"');
      }
    }
    // Cor personalizada da área central (`mainSurface === "custom"`), pela mesma regra de `hexColor`/`surfaceTone`.
    if (saved.mainSurface === "custom" && typeof saved.mainSurfaceColor === "string") {
      var raw = saved.mainSurfaceColor.trim().replace(/^#/, "");
      var hex = /^[0-9a-f]{6}$/i.test(raw)
        ? "#" + raw.toLowerCase()
        : /^[0-9a-f]{3}$/i.test(raw)
          ? "#" + raw[0] + raw[0] + raw[1] + raw[1] + raw[2] + raw[2]
          : "";
      if (hex) {
        hex = hex.toLowerCase();
        var ch = function (o) {
          var s = parseInt(hex.slice(o, o + 2), 16) / 255;
          return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        };
        var lum = 0.2126 * ch(1) + 0.7152 * ch(3) + 0.0722 * ch(5);
        document.documentElement.setAttribute("data-av-main-tone", lum > 0.32 ? "light" : "dark");
        document.documentElement.style.setProperty("--av-main-bg", hex);
      }
    }
    // Um tema da loja ou um da pessoa: as cores ficam guardadas à parte (`BOOT_THEME`, em `src/lib/package-themes.ts`), porque o app só as pede ao
    // daemon depois de montar. Só números entram, pela mesma regra de `themeVars`.
    var theme = JSON.parse(localStorage.getItem("av.theme") || "null");
    if (theme && theme.id === saved.preset && /^(pkg:[a-z0-9-]+\/|my:)[a-z0-9-]+$/.test(theme.id)) {
      var colors = {
        background: "--ui-background",
        foreground: "--ui-foreground",
        muted: "--ui-muted",
        "muted-foreground": "--ui-muted-foreground",
        border: "--ui-border",
        input: "--ui-input",
        surface: "--av-surface",
        primary: "--av-preset-primary",
        "primary-foreground": "--av-preset-primary-foreground",
        ring: "--av-preset-ring",
      };
      var rules = [];
      for (var color in colors) {
        var pair = theme.colors[color];
        if (!pair.every(function (c) { return /^oklch\([\d.]{1,8} [\d.]{1,8} [\d.]{1,8}\)$/.test(c); })) throw new Error(color);
        rules.push(colors[color] + ":light-dark(" + pair[0] + ", " + pair[1] + ")");
      }
      var style = document.createElement("style");
      style.id = "av-package-themes";
      style.textContent = ':root[data-av-preset="' + theme.id + '"]{' + rules.join(";") + "}";
      document.head.appendChild(style);
    }
  } catch {
    // Preferência ilegível: fica o padrão do CSS até o app montar.
  }
})();
