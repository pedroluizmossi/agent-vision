//! Os tipos que só mudam a aparência: tema, visual do Mundo, mascote e ícone.
//!
//! O app escreve estes valores no estilo da página, então cada texto tem formato fechado: cor em números, filtro de uma lista de
//! funções e nome de arquivo sem barra. O resto é número ou uma palavra conhecida. Contraste, medida das imagens e lugares fora do
//! desenho são conferidos na loja, antes de publicar (`docs/formato.md`, no `agent-vision-store`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Localized;

/// As cores de um tema, na ordem das variáveis do app.
pub const COLORS: [&str; 10] =
    ["background", "foreground", "muted", "muted-foreground", "border", "input", "surface", "primary", "primary-foreground", "ring"];
/// As cores do código (`CODE_COLORS`, em `app/src/lib/package-themes.ts`).
pub const CODE: [&str; 7] = ["comment", "keyword", "string", "constant", "function", "variable", "tag"];
/// As cores do terminal (`TERMINAL_COLORS`).
pub const TERMINAL: [&str; 16] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    "bright-black", "bright-red", "bright-green", "bright-yellow", "bright-blue", "bright-magenta", "bright-cyan", "bright-white",
];
const FONTS: [&str; 15] = [
    "geist", "inter", "roboto", "plex-sans", "atkinson", "barlow", "overpass", "jersey", "source-serif", "newsreader", "literata", "geist-mono",
    "jetbrains-mono", "plex-mono", "dseg",
];
/// O que um tema pode sugerir, e os valores de cada opção (`lib/theme-style.ts` lê esta tabela no teste dele). A fonte do texto aceita
/// também `ui`, a mesma da interface.
pub const STYLE: [(&str, &[&str]); 9] = [
    ("shape", &["flat", "relief", "pixel"]),
    ("radius", &["none", "sm", "md"]),
    ("density", &["comfortable", "compact"]),
    ("panes", &["separated", "joined"]),
    ("title-font", &FONTS),
    ("figure-font", &FONTS),
    ("ui-font", &FONTS),
    ("text-font", &FONTS),
    ("code-font", &FONTS),
];
/// As peças de um visual do Mundo (`PIECES`, em `app/src/lib/skins.ts`).
const PIECES: [&str; 9] = ["house", "tower", "mill", "cloud", "flag", "crates", "tent", "boat", "mail"];
/// Os gestos (`CompanionMood`, em `app/src/lib/companion.ts`).
const MOODS: [&str; 12] =
    ["thinking", "writing", "reading", "command", "working", "asking", "background", "retry", "done", "failed", "resting", "stalled"];
const FILTERS: [&str; 5] = ["brightness", "saturate", "contrast", "sepia", "hue-rotate"];
const MAX_POINTS: f64 = 8192.0;

/// O nome de cada cor, com a do modo claro e a do escuro.
pub type Colors = BTreeMap<String, [String; 2]>;
type Check = Result<(), String>;
type Spot = [f64; 2];

pub fn check_theme(colors: &Colors, code: Option<&Colors>, terminal: Option<&Colors>, style: Option<&BTreeMap<String, String>>) -> Check {
    check_colors("o tema", colors, &COLORS)?;
    code.map_or(Ok(()), |code| check_colors("o código", code, &CODE))?;
    terminal.map_or(Ok(()), |terminal| check_colors("o terminal", terminal, &TERMINAL))?;
    for (key, value) in style.into_iter().flatten() {
        let Some((_, values)) = STYLE.iter().find(|(name, _)| name == key) else { return Err(format!("estilo desconhecido: {key}")) };
        if !values.contains(&value.as_str()) && !(key == "text-font" && value == "ui") {
            return Err(format!("`{key}` não aceita `{value}`"));
        }
    }
    Ok(())
}

fn check_colors(what: &str, colors: &Colors, names: &[&str]) -> Check {
    if colors.len() != names.len() || !names.iter().all(|name| colors.contains_key(*name)) {
        return Err(format!("{what} tem as cores {}", names.join(", ")));
    }
    match colors.iter().find(|(_, pair)| !pair.iter().all(|color| is_oklch(color))) {
        Some((name, _)) => Err(format!("`{name}` não está em `oklch(L C H)`")),
        None => Ok(()),
    }
}

/// `oklch(L C H)`, só com números e sem transparência.
fn is_oklch(color: &str) -> bool {
    let Some(inner) = color.strip_prefix("oklch(").and_then(|rest| rest.strip_suffix(')')) else { return false };
    let parts: Vec<_> = inner.split(' ').map(number).collect();
    matches!(parts[..], [Some(light), Some(chroma), Some(hue)] if light <= 1.0 && chroma <= 0.4 && hue <= 360.0)
}

/// Um número decimal sem sinal nem expoente, curto.
fn number(text: &str) -> Option<f64> {
    let plain = !text.is_empty() && text.len() <= 8 && text.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    plain.then(|| text.parse().ok()).flatten()
}

fn is_hex(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|hex| matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Um filtro como `brightness(.62) saturate(.9)`.
fn is_filter(text: &str) -> bool {
    text.len() <= 120
        && text.split(' ').all(|part| {
            part.strip_suffix(')').and_then(|part| part.split_once('(')).is_some_and(|(name, value)| {
                FILTERS.contains(&name) && if name == "hue-rotate" { value.strip_suffix("deg").and_then(number) } else { number(value) }.is_some()
            })
        })
}

pub(super) fn art(name: &str) -> Check {
    if !name.contains('/') && super::safe_path(name) { Ok(()) } else { Err(format!("nome de imagem inválido: {name}")) }
}

fn points<'a>(spots: impl IntoIterator<Item = &'a Spot>) -> Check {
    let good = spots.into_iter().flatten().all(|n| n.is_finite() && (0.0..=MAX_POINTS).contains(n));
    if good { Ok(()) } else { Err("medida ou lugar fora da faixa".into()) }
}

fn ratio(value: Option<f64>, what: &str) -> Check {
    if value.is_none_or(|n| (0.1..=60.0).contains(&n)) { Ok(()) } else { Err(format!("`{what}` fora da faixa")) }
}

fn frames(value: Option<u32>) -> Check {
    if value.is_none_or(|n| (1..=60).contains(&n)) { Ok(()) } else { Err("`frames` vai de 1 a 60".into()) }
}

fn pair(colors: &Option<[String; 2]>) -> Check {
    if colors.as_ref().is_none_or(|pair| pair.iter().all(|color| is_hex(color))) { Ok(()) } else { Err("cor fora do formato `#rrggbb`".into()) }
}

/// Uma imagem do visual, com as medidas em pontos da arte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub art: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<String>,
    pub size: Spot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foot: Option<Spot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<Spot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seats: Option<Vec<Spot>>,
    /// Só nos terrenos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spots: Option<Vec<Spot>>,
    /// Só nos terrenos e na casa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<BTreeMap<String, Spot>>,
    /// Só nos terrenos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lands: Option<BTreeMap<String, Land>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Land {
    pub art: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<String>,
}

impl Piece {
    fn arts(&self) -> impl Iterator<Item = &str> {
        let lands = self.lands.iter().flat_map(|lands| lands.values()).flat_map(|land| [Some(land.art.as_str()), land.night.as_deref()]);
        [Some(self.art.as_str()), self.night.as_deref()].into_iter().chain(lands).flatten()
    }

    fn check(&self, places: &[&str]) -> Check {
        self.arts().try_for_each(art)?;
        points([&self.size].into_iter().chain(&self.foot).chain(&self.light).chain(self.seats.iter().flatten()).chain(self.spots.iter().flatten()))?;
        points(self.places.iter().flat_map(|places| places.values()))?;
        frames(self.frames)?;
        ratio(self.seconds, "seconds")?;
        let has: Vec<_> = self.places.iter().flat_map(|places| places.keys()).collect();
        if has.len() != places.len() || !places.iter().all(|name| has.iter().any(|have| have == name)) {
            return Err(format!("lugares esperados: {}", if places.is_empty() { "nenhum".into() } else { places.join(", ") }));
        }
        Ok(())
    }
}

/// O `skin.json` (`SkinSpec`, em `app/src/lib/skins.ts`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkinSpec {
    /// Sem uso no app: o nome do item vale no lugar.
    #[serde(default, skip_serializing)]
    pub name: Option<Localized>,
    /// O visual do app que empresta o que falta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixelated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sea: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<Piece>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<Piece>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrains: Option<Vec<Piece>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pieces: Option<BTreeMap<String, Piece>>,
}

impl SkinSpec {
    /// Os nomes das imagens, sem repetir.
    pub fn arts(&self) -> Vec<&str> {
        let pieces = self.water.iter().chain(&self.home).chain(self.terrains.iter().flatten()).chain(self.pieces.iter().flat_map(|pieces| pieces.values()));
        let mut arts: Vec<_> = pieces.flat_map(Piece::arts).collect();
        arts.sort_unstable();
        arts.dedup();
        arts
    }

    pub fn check(&self) -> Check {
        if self.base.as_deref().is_some_and(|base| !super::valid_id(base)) {
            return Err("`base` inválida".into());
        }
        ratio(self.scale, "scale")?;
        ratio(self.density, "density")?;
        pair(&self.sea)?;
        pair(&self.trail)?;
        if self.night.as_deref().is_some_and(|night| !is_filter(night)) {
            return Err("`night` só aceita brightness, saturate, contrast, sepia e hue-rotate".into());
        }
        self.water.iter().try_for_each(|water| water.check(&[]))?;
        self.home.iter().try_for_each(|home| home.check(&["house", "mill", "tower"]))?;
        for terrain in self.terrains.iter().flatten() {
            terrain.check(&["corner", "sky", "dock", "mail", "flag"])?;
            if terrain.spots.as_ref().is_none_or(|spots| spots.is_empty() || spots.len() > 60) {
                return Err("todo terreno precisa de lugares em `spots`".into());
            }
        }
        if self.terrains.as_ref().is_some_and(|terrains| terrains.is_empty() || terrains.len() > 12) {
            return Err("`terrains` vai de 1 a 12".into());
        }
        for (name, piece) in self.pieces.iter().flatten() {
            if !PIECES.contains(&name.as_str()) {
                return Err(format!("peça desconhecida: {name}"));
            }
            piece.check(&[])?;
        }
        Ok(())
    }
}

/// Um mascote: uma imagem com os gestos em fila, na ordem de `moods`, e os quadros de cada gesto juntos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MascotSpec {
    pub art: String,
    pub size: Spot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foot: Option<Spot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixelated: Option<bool>,
    pub moods: Vec<String>,
}

impl MascotSpec {
    pub fn check(&self) -> Check {
        art(&self.art)?;
        points([&self.size].into_iter().chain(&self.foot))?;
        frames(self.frames)?;
        ratio(self.seconds, "seconds")?;
        ratio(self.scale, "scale")?;
        ratio(self.density, "density")?;
        let known = self.moods.iter().enumerate().all(|(at, mood)| MOODS.contains(&mood.as_str()) && !self.moods[..at].contains(mood));
        // O descanso é o gesto de quem não faz nada: sem ele, o mascote some da tela.
        if known && self.moods.iter().any(|mood| mood == "resting") { Ok(()) } else { Err("`moods` tem gestos conhecidos, sem repetir, com `resting`".into()) }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn cor_e_filtro_tem_formato_fechado() {
        for good in ["oklch(0.5 0.1 20)", "oklch(1 0 360)"] {
            assert!(is_oklch(good), "{good}");
        }
        for bad in ["#fff", "oklch(0.5 0.1 20 / 0.5)", "oklch(1.1 0 0)", "oklch(0.5 0.5 0)", "oklch(-1 0 0)", "oklch(NaN 0 0)", "oklch(1e0 0 0)", "oklch(1 0 0);}", "oklch(1  0 0)"] {
            assert!(!is_oklch(bad), "{bad}");
        }
        assert!(is_filter("brightness(.62) saturate(.9)") && is_filter("hue-rotate(20deg)"));
        for bad in ["", "url(#x)", "brightness(var(--x))", "blur(3px)", "brightness(1);color:red", "hue-rotate(20)"] {
            assert!(!is_filter(bad), "{bad}");
        }
    }

    #[test]
    fn o_tema_pode_trazer_codigo_terminal_e_estilo() {
        let colors = |names: &[&str]| names.iter().map(|name| ((*name).to_owned(), ["oklch(0.9 0 0)".to_owned(), "oklch(0.2 0 0)".to_owned()])).collect::<Colors>();
        let style = |key: &str, value: &str| BTreeMap::from([(key.to_owned(), value.to_owned())]);
        let (base, code, terminal) = (colors(&COLORS), colors(&CODE), colors(&TERMINAL));
        assert_eq!(check_theme(&base, None, None, None), Ok(()));
        for (key, value) in [("shape", "flat"), ("code-font", "jetbrains-mono"), ("text-font", "ui")] {
            assert_eq!(check_theme(&base, Some(&code), Some(&terminal), Some(&style(key, value))), Ok(()), "{key}");
        }
        // Cor a menos, cor de outra parte, formato errado e o que não é um valor da opção.
        assert!(check_theme(&base, Some(&colors(&CODE[1..])), None, None).is_err());
        assert!(check_theme(&base, None, Some(&code), None).is_err());
        let mut bad = code.clone();
        bad.insert("tag".into(), ["red".into(), "oklch(0.2 0 0)".into()]);
        assert!(check_theme(&base, Some(&bad), None, None).is_err());
        for (key, value) in [("shape", "theme"), ("ui-font", "custom"), ("ui-font", "ui"), ("cursor", "flat")] {
            assert!(check_theme(&base, None, None, Some(&style(key, value))).is_err(), "{key}: {value}");
        }
    }

    fn skin(change: impl FnOnce(&mut Value)) -> Result<SkinSpec, String> {
        let mut value: Value = serde_json::from_str(include_str!("../../../../app/src/skins/island/skin.json")).unwrap();
        change(&mut value);
        let spec: SkinSpec = serde_json::from_value(value).map_err(|e| e.to_string())?;
        spec.check().map(|()| spec)
    }

    /// Os visuais do próprio app seguem o formato, fora os mascotes, que na loja são outro tipo.
    #[test]
    fn os_visuais_do_app_passam() {
        let spec = skin(|_| ()).unwrap();
        assert!(spec.arts().contains(&"terrain-small-snow.svg"));
        let mut pixel: Value = serde_json::from_str(include_str!("../../../../app/src/skins/pixel/skin.json")).unwrap();
        pixel.as_object_mut().unwrap().remove("mascots");
        serde_json::from_value::<SkinSpec>(pixel).unwrap().check().unwrap();
    }

    #[test]
    fn o_visual_recusa_o_que_nao_conhece() {
        type Change = fn(&mut Value);
        let wrong: [(&str, Change); 9] = [
            ("campo", |v| v["script"] = json!("x")),
            ("cor", |v| v["sea"][0] = json!("url(x)")),
            ("filtro", |v| v["night"] = json!("url(#f)")),
            ("imagem fora da pasta", |v| v["home"]["art"] = json!("../x.svg")),
            ("peça", |v| v["pieces"]["dragon"] = json!({ "art": "a.svg", "size": [1, 1] })),
            ("lugar que falta", |v| v["terrains"][0]["places"] = json!({ "corner": [1, 1] })),
            ("terreno sem lugar", |v| v["terrains"][0]["spots"] = json!([])),
            ("medida", |v| v["home"]["size"] = json!([1e9, 1])),
            ("quadros", |v| v["pieces"]["mill"]["frames"] = json!(500)),
        ];
        for (what, change) in wrong {
            assert!(skin(change).is_err(), "{what}");
        }
    }

    #[test]
    fn o_mascote_precisa_do_descanso() {
        let read = |moods: Value| serde_json::from_value::<MascotSpec>(json!({ "art": "a.png", "size": [100, 80], "frames": 4, "moods": moods })).unwrap().check();
        assert!(read(json!(["working", "resting"])).is_ok());
        for wrong in [json!(["working"]), json!(["resting", "resting"]), json!(["resting", "dancing"]), json!([])] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }
}
