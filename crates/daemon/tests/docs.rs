//! Confere que a referência em `docs/` acompanha o código: toda rota do daemon aparece em
//! `docs/referencia/api-rest.md` e toda variável `AV_*` lida pelo código aparece em
//! `docs/referencia/ambiente.md`. Não gera nada; só aponta o que falta documentar.

use std::path::{Path, PathBuf};

/// Variáveis que o código cita mas que não são configuração do usuário. As que só aparecem nos
/// módulos de teste (`AV_REAL_PROJECT`, por exemplo) já ficam de fora pela busca.
const VARIAVEIS_FORA_DA_DOC: &[&str] = &[
    // Marcador de aprovação na última linha do parecer do revisor, sem vínculo com o ambiente.
    "AV_APPROVED",
    // O outro veredito da revisão automática (pediu mudanças), na mesma última linha.
    "AV_CHANGES",
    // O daemon define para a extensão do Oh My Pi (endpoint MCP da tarefa); ninguém configura.
    "AV_MCP_URL",
    // O daemon define para a CLI de cada tarefa (token dela no `/mcp/{id}`); ninguém configura.
    "AV_MCP_TOKEN",
    // O daemon define em toda CLI que abre para um agent (o `av mcp` a reconhece); ninguém configura.
    "AV_TASK",
    // O daemon define para o roteiro dos serviços no Windows (os passos em JSON); ninguém configura.
    "AV_SERVICE_RUN",
];

fn raiz() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// O texto do arquivo com `\n` no fim das linhas: as buscas abaixo procuram `"\n#[cfg(test)]\n"`, e um
/// checkout do Windows de antes do `eol=lf` do `.gitattributes` tem CRLF.
fn ler(caminho: &Path) -> String {
    std::fs::read_to_string(caminho)
        .unwrap_or_else(|e| panic!("não consegui ler {}: {e}", caminho.display()))
        .replace("\r\n", "\n")
}

fn ler_doc(pagina: &str) -> String {
    ler(&raiz().join("docs/referencia").join(pagina))
}

/// Arquivos `.rs` de `dir`, recursivamente, em ordem. Os módulos de teste em arquivo próprio (`tests.rs` ou a
/// pasta `tests/`) ficam de fora, como o `mod tests` do fim dos outros ([`sem_testes`]).
fn arquivos_rust(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else { return };
    let mut caminhos: Vec<PathBuf> = entradas.filter_map(|e| e.ok().map(|e| e.path())).collect();
    caminhos.sort();
    for caminho in caminhos {
        if caminho.file_stem().is_some_and(|n| n == "tests") {
            continue;
        }
        if caminho.is_dir() {
            arquivos_rust(&caminho, out);
        } else if caminho.extension().is_some_and(|e| e == "rs") {
            out.push(caminho);
        }
    }
}

/// O código do arquivo sem o módulo de testes do fim (`#[cfg(test)]` seguido de `mod`, sem recuo).
fn sem_testes(codigo: &str) -> &str {
    let mut pos = 0;
    while let Some(i) = codigo[pos..].find("\n#[cfg(test)]\n") {
        let inicio = pos + i;
        let depois = &codigo[inicio + "\n#[cfg(test)]\n".len()..];
        if depois.starts_with("mod ") {
            return &codigo[..inicio];
        }
        pos = inicio + 1;
    }
    codigo
}

/// Os textos entre aspas que vêm logo depois de `marca` (espaços e quebras de linha no meio valem).
fn literais_depois(codigo: &str, marca: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in codigo.match_indices(marca) {
        let resto = codigo[i + marca.len()..].trim_start();
        if let Some(texto) = resto.strip_prefix('"')
            && let Some(fim) = texto.find('"')
        {
            out.push(texto[..fim].to_owned());
        }
    }
    out
}

/// `trecho` aparece em `texto` sem continuar como caminho (`/api/tasks` não vale por `/api/tasks/{id}`).
fn aparece_inteiro(texto: &str, trecho: &str) -> bool {
    texto.match_indices(trecho).any(|(i, _)| {
        let seguinte = texto[i + trecho.len()..].chars().next();
        !seguinte.is_some_and(|c| c.is_alphanumeric() || "/_-{}.".contains(c))
    })
}

#[test]
fn toda_rota_do_daemon_esta_na_referencia_da_api() {
    let mut arquivos = Vec::new();
    arquivos_rust(&raiz().join("crates/daemon/src"), &mut arquivos);
    let mut rotas: Vec<(String, String)> = Vec::new();
    for arquivo in &arquivos {
        let codigo = ler(arquivo);
        let nome = arquivo.strip_prefix(raiz()).unwrap_or(arquivo).display().to_string();
        for rota in literais_depois(sem_testes(&codigo), ".route(") {
            rotas.push((rota, nome.clone()));
        }
    }
    assert!(rotas.len() > 50, "achei só {} rotas; a busca por `.route(` quebrou?", rotas.len());

    let doc = ler_doc("api-rest.md");
    // A página pode escrever o caminho inteiro ou a partir da base `/api`.
    let faltando: Vec<String> = rotas
        .iter()
        .filter(|(rota, _)| {
            let sem_base = rota.strip_prefix("/api").filter(|r| r.starts_with('/'));
            !aparece_inteiro(&doc, rota) && !sem_base.is_some_and(|r| aparece_inteiro(&doc, r))
        })
        .map(|(rota, arquivo)| format!("  {rota} ({arquivo})"))
        .collect();
    assert!(
        faltando.is_empty(),
        "rotas sem documentação; descreva cada uma em docs/referencia/api-rest.md, com o caminho exatamente como no código:\n{}",
        faltando.join("\n")
    );
}

#[test]
fn toda_variavel_av_esta_na_referencia_do_ambiente() {
    let mut arquivos = Vec::new();
    let mut crates: Vec<PathBuf> =
        std::fs::read_dir(raiz().join("crates")).unwrap().filter_map(|e| e.ok().map(|e| e.path())).collect();
    crates.sort();
    for crate_dir in crates {
        arquivos_rust(&crate_dir.join("src"), &mut arquivos);
    }
    arquivos_rust(&raiz().join("app/src-tauri/src"), &mut arquivos);

    let mut variaveis: Vec<(String, String)> = Vec::new();
    for arquivo in &arquivos {
        let codigo = ler(arquivo);
        let nome = arquivo.strip_prefix(raiz()).unwrap_or(arquivo).display().to_string();
        for (i, _) in sem_testes(&codigo).match_indices("\"AV_") {
            let resto = &codigo[i + 1..];
            let fim = resto.find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')).unwrap_or(resto.len());
            let variavel = &resto[..fim];
            if !variaveis.iter().any(|(v, _)| v == variavel) {
                variaveis.push((variavel.to_owned(), nome.clone()));
            }
        }
    }
    assert!(variaveis.iter().any(|(v, _)| v == "AV_DB"), "a busca por \"AV_ quebrou: AV_DB não apareceu");

    let doc = ler_doc("ambiente.md");
    let faltando: Vec<String> = variaveis
        .iter()
        .filter(|(v, _)| !VARIAVEIS_FORA_DA_DOC.contains(&v.as_str()) && !aparece_inteiro(&doc, v))
        .map(|(v, arquivo)| format!("  {v} ({arquivo})"))
        .collect();
    assert!(
        faltando.is_empty(),
        "variáveis de ambiente sem documentação; acrescente cada uma em docs/referencia/ambiente.md (ou, se for só \
         de teste ou interna, em VARIAVEIS_FORA_DA_DOC de crates/daemon/tests/docs.rs, com o motivo):\n{}",
        faltando.join("\n")
    );
}
