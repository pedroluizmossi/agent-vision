//! Os caminhos da máquina no texto que vai para fora: o que está na worktree ou no projeto fica relativo, e o resto vira
//! [`REMOVED`]. Um endereço da web e uma rota (`/api/tasks`) não são caminhos: só conta o que começa numa pasta do
//! usuário, temporária ou montada, numa letra de unidade ou em `~/`.

use crate::model::Task;

pub(super) const REMOVED: &str = "[caminho local removido]";

/// Onde moram as pastas de uma pessoa ou de uma máquina. `/etc`, `/usr` e `/var` são iguais em qualquer uma.
const LOCAL: &[&str] = &["/home", "/Users", "/root", "/tmp", "/mnt", "/media", "/run/user", "/run/media", "/private"];

/// `text` sem os caminhos da máquina.
pub(super) fn hide(text: &str, task: &Task) -> String {
    let wt = task.worktree.as_ref();
    let projects = [wt.map(|wt| wt.path.as_str()), wt.map(|wt| wt.repo.as_str()), wt.map(|wt| wt.dir.as_str()), Some(task.spec.cwd.as_str())];
    let home = crate::paths::home().map(|home| home.to_string_lossy().into_owned());
    hide_from(text, &projects.into_iter().flatten().collect::<Vec<_>>(), home.as_deref())
}

fn hide_from(text: &str, projects: &[&str], home: Option<&str>) -> String {
    let trim = |root: &str| root.trim_end_matches(['/', '\\']).to_owned();
    let projects: Vec<String> = projects.iter().map(|root| trim(root)).filter(|root| !root.is_empty()).collect();
    let locals: Vec<String> = projects.iter().cloned().chain(home.map(trim)).chain(LOCAL.iter().map(|root| (*root).to_owned()))
        .filter(|root| !root.is_empty()).collect();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(c) = rest.chars().next() {
        if starts_here(before) {
            let path = rest.strip_prefix("file://").unwrap_or(rest);
            // Dentro da worktree ou do projeto: o resto do caminho diz onde, sem dizer de quem é a máquina.
            if let Some(inside) = projects.iter().find_map(|root| after(path, root)?.strip_prefix(['/', '\\'])).filter(|inside| !ends(inside, None)) {
                rest = inside;
                before = Some('/');
                continue;
            }
            if path.len() < rest.len() || path.starts_with("~/") || path.starts_with("~\\") || drive(path) || locals.iter().any(|root| after(path, root).is_some()) {
                out.push_str(REMOVED);
                rest = &path[len(path, before)..];
                before = Some(']');
                continue;
            }
        }
        out.push(c);
        before = Some(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Um caminho pode começar depois de `before`? No meio de um endereço ou de outro caminho, não.
fn starts_here(before: Option<char>) -> bool {
    before.is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '/' | '\\' | '.' | '_' | '-' | '~' | '}'))
}

/// O que vem depois de `root` em `path`, se ele acaba ali: `/home/ana` não casa com `/home/anabela`.
fn after<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let head = path.get(..root.len())?;
    let same = head == root || (cfg!(windows) && head.replace('\\', "/").eq_ignore_ascii_case(&root.replace('\\', "/")));
    let rest = &path[root.len()..];
    (same && (rest.starts_with(['/', '\\']) || ends(rest, None))).then_some(rest)
}

/// `C:\\` ou `C:/`, mas não `s://`.
fn drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/') && bytes[3] != b'/'
}

/// O caminho acaba aqui: no fim, num espaço ou no sinal que fecha o que o abriu. A pontuação da frase não faz parte dele.
fn ends(rest: &str, close: Option<char>) -> bool {
    let Some(c) = rest.chars().next() else { return true };
    if let Some(close) = close {
        return c == close || c == '\n';
    }
    c.is_whitespace() || matches!(c, '`' | '"' | '\'' | ')' | ']' | '>' | '<' | '|' | ',' | ';' | '*')
        || (matches!(c, '.' | ':' | '!' | '?') && rest[1..].chars().next().is_none_or(|c| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | ')')))
}

/// Quantos bytes o caminho ocupa. Entre aspas ou crases, ele vai até o par, com os espaços que tiver.
fn len(path: &str, before: Option<char>) -> usize {
    let line = path.lines().next().unwrap_or_default();
    let close = before.filter(|c| matches!(c, '`' | '"' | '\'') && line.contains(*c));
    path.char_indices().map(|(at, _)| at).find(|at| ends(&path[*at..], close)).unwrap_or(path.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(text: &str) -> String {
        hide_from(text, &["/dados/worktrees/av-1", "/home/ana/app"], Some("/casa/ana"))
    }

    #[test]
    fn caminho_do_projeto_fica_relativo_e_o_resto_some() {
        for (text, expected) in [
            ("Mudei `/dados/worktrees/av-1/src/a.rs:12`.", "Mudei `src/a.rs:12`."),
            ("[a.rs](/home/ana/app/src/a.rs) e /home/ana/app/b.rs, ok", "[a.rs](src/a.rs) e b.rs, ok"),
            ("Na pasta /dados/worktrees/av-1.", "Na pasta [caminho local removido]."),
            ("Veja /home/ana/app-antigo/x.txt; fim", "Veja [caminho local removido]; fim"),
            ("`/home/ana/Meus Documentos/x.txt` e \"~/notas\"", "`[caminho local removido]` e \"[caminho local removido]\""),
            ("--out=/tmp/saida.log /casa/ana/x", "--out=[caminho local removido] [caminho local removido]"),
            ("file:///srv/x.html C:\\Users\\Ana\\x.txt D:/y", "[caminho local removido] [caminho local removido] [caminho local removido]"),
        ] {
            assert_eq!(hidden(text), expected, "{text}");
        }
    }

    #[test]
    fn endereco_rota_e_caminho_relativo_ficam() {
        for text in [
            "https://exemplo.com/home/ana/x", "POST /api/tasks/{id}/pull", "src/home/x.rs e ./tmp/y", "/homepage e /etc/hosts",
            "s3://balde/x, ação: ok", "~10 itens", "",
        ] {
            assert_eq!(hidden(text), text);
        }
    }
}
