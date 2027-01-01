//! Gera `docs/referencia/cli.md` a partir da definição do clap (`Cli::command()`).
//!
//! O teste só confere o arquivo. Os textos vêm dos `about` e `help` do código; para regerar a
//! página, rode `UPDATE_REFERENCE_DOCS=1 cargo test -p av referencia_da_cli_em_dia`.

use std::fmt::Write;

use clap::{Arg, ArgAction, Command, CommandFactory};

use crate::Cli;

const AVISO: &str = "<!-- Arquivo gerado: não edite à mão. -->\n\n> **Página gerada** a partir da definição da CLI \
(clap, `crates/cli/src/main.rs`) pelo teste `docs::referencia_da_cli_em_dia` do crate `av`. Para mudar um texto, \
mude o `about` ou o `help` no código e regenere com `UPDATE_REFERENCE_DOCS=1 cargo test -p av referencia_da_cli_em_dia`; o CI falha se o \
arquivo commitado ficar diferente.\n";

/// A página inteira, em Markdown.
pub fn render() -> String {
    let cli = Cli::command();
    let mut out = String::new();
    out.push_str(
        "---\nid: cli\ntitle: Comandos da CLI\ntitle_en: CLI commands\ncategory: reference\norder: 10\n\
         icon: Terminal\nkeywords: [av, comandos, argumentos, options]\n---\n\n",
    );
    out.push_str("# Referência da CLI `av`\n\n");
    out.push_str(AVISO);
    out.push('\n');
    let _ = writeln!(
        out,
        "Todos os comandos, argumentos e opções da `av`. Para os fluxos de uso, veja o \
         [guia da CLI](../guias/cli.md). Todo comando aceita `-h`/`--help`, e `av --version` mostra a versão. \
         Onde o comando pede o id de uma tarefa, vale também o começo dele (prefixo).\n"
    );
    if let Some(about) = cli.get_about() {
        let _ = writeln!(out, "`av`: {}\n", sentence(&about.to_string()));
    }

    out.push_str("## Opções globais\n\nValem em qualquer posição da linha de comando.\n\n");
    let globals: Vec<&Arg> = cli.get_arguments().filter(|a| !a.is_hide_set()).collect();
    options_table(&mut out, &globals);

    out.push_str("## Comandos\n\n");
    let commands: Vec<&Command> = visible_subcommands(&cli).collect();
    for command in &commands {
        let path = format!("av {}", command.get_name());
        let about = command.get_about().map(|a| sentence(&a.to_string())).unwrap_or_default();
        let _ = writeln!(out, "- [`{path}`](#{}): {about}", anchor(&path));
    }
    out.push('\n');
    for command in commands {
        render_command(&mut out, command, &format!("av {}", command.get_name()));
    }
    out
}

fn visible_subcommands(command: &Command) -> impl Iterator<Item = &Command> {
    command.get_subcommands().filter(|c| !c.is_hide_set())
}

fn render_command(out: &mut String, command: &Command, path: &str) {
    let _ = writeln!(out, "### `{path}`\n");
    let about = command.get_long_about().or(command.get_about()).map(|a| a.to_string());
    match about {
        Some(text) => {
            let _ = writeln!(out, "{}\n", paragraphs(&text));
        }
        None => out.push_str("(sem descrição)\n\n"),
    }
    let aliases: Vec<&str> = command.get_visible_aliases().collect();
    if !aliases.is_empty() {
        let list: Vec<String> = aliases.iter().map(|a| format!("`{a}`")).collect();
        let _ = writeln!(out, "Também: {}.\n", list.join(", "));
    }

    let args: Vec<&Arg> = command.get_arguments().filter(|a| !a.is_hide_set() && !a.is_global_set()).collect();
    let positionals: Vec<&Arg> = args.iter().copied().filter(|a| a.is_positional()).collect();
    let options: Vec<&Arg> = args.iter().copied().filter(|a| !a.is_positional()).collect();
    let subcommands: Vec<&Command> = visible_subcommands(command).collect();

    let mut usage = path.to_string();
    if !options.is_empty() {
        usage.push_str(" [opções]");
    }
    for arg in &positionals {
        usage.push(' ');
        usage.push_str(&positional_usage(arg));
    }
    if !subcommands.is_empty() {
        usage.push_str(if command.is_subcommand_required_set() { " <subcomando>" } else { " [subcomando]" });
    }
    let _ = writeln!(out, "```sh\n{usage}\n```\n");

    if !positionals.is_empty() {
        out.push_str("| Argumento | Obrigatório | Descrição |\n|---|---|---|\n");
        for arg in &positionals {
            let _ = writeln!(
                out,
                "| `{}` | {} | {} |",
                positional_usage(arg),
                if arg.is_required_set() { "sim" } else { "não" },
                cell(or_dash(&help_of(arg)))
            );
        }
        out.push('\n');
    }
    if !options.is_empty() {
        options_table(out, &options);
    }
    if !subcommands.is_empty() {
        let list: Vec<String> = subcommands.iter().map(|c| format!("`{} {}`", path, c.get_name())).collect();
        let _ = writeln!(out, "Subcomandos: {}.\n", list.join(", "));
    }
    for sub in subcommands {
        render_command(out, sub, &format!("{path} {}", sub.get_name()));
    }
}

fn options_table(out: &mut String, args: &[&Arg]) {
    out.push_str("| Opção | Padrão | Descrição |\n|---|---|---|\n");
    for arg in args {
        let mut names = Vec::new();
        if let Some(short) = arg.get_short() {
            names.push(format!("-{short}"));
        }
        if let Some(long) = arg.get_long() {
            names.push(format!("--{long}"));
        }
        let mut flag = names.join(", ");
        if takes_value(arg) {
            let _ = write!(flag, " <{}>", value_name(arg));
        }
        let default: Vec<String> =
            arg.get_default_values().iter().map(|v| format!("`{}`", v.to_string_lossy())).collect();
        let mut help = help_of(arg);
        let possible: Vec<String> =
            arg.get_possible_values().iter().filter(|v| !v.is_hide_set()).map(|v| format!("`{}`", v.get_name())).collect();
        if takes_value(arg) && !possible.is_empty() {
            let _ = write!(help, " Valores: {}.", possible.join(", "));
        }
        if let Some(env) = arg.get_env() {
            let _ = write!(help, " Variável de ambiente: `{}`.", env.to_string_lossy());
        }
        let _ = writeln!(
            out,
            "| `{}` | {} | {} |",
            flag,
            if default.is_empty() { "-".to_string() } else { default.join(", ") },
            cell(or_dash(help.trim()))
        );
    }
    out.push('\n');
}

fn takes_value(arg: &Arg) -> bool {
    matches!(arg.get_action(), ArgAction::Set | ArgAction::Append)
}

fn value_name(arg: &Arg) -> String {
    match arg.get_value_names() {
        Some(names) if !names.is_empty() => names.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" "),
        _ => arg.get_id().as_str().to_uppercase(),
    }
}

fn positional_usage(arg: &Arg) -> String {
    let name = value_name(arg);
    let many = matches!(arg.get_action(), ArgAction::Append)
        || arg.get_num_args().is_some_and(|n| n.max_values() > 1);
    let dots = if many { "..." } else { "" };
    if arg.is_required_set() { format!("<{name}>{dots}") } else { format!("[{name}]{dots}") }
}

fn help_of(arg: &Arg) -> String {
    arg.get_long_help().or(arg.get_help()).map(|h| sentence(&h.to_string())).unwrap_or_default()
}

/// O clap tira o ponto final da primeira linha do doc comment; a página põe de volta.
fn sentence(text: &str) -> String {
    let mut text = one_line(text);
    if !text.is_empty() && !text.ends_with(['.', '!', '?', ':']) {
        text.push('.');
    }
    text
}

fn or_dash(text: &str) -> &str {
    if text.is_empty() { "-" } else { text }
}

/// Junta as linhas de um parágrafo; parágrafos separados continuam separados.
fn paragraphs(text: &str) -> String {
    text.split("\n\n").map(sentence).collect::<Vec<_>>().join("\n\n")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

/// Âncora no estilo do GitHub: minúsculas, sem pontuação, espaços viram `-`.
fn anchor(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn referencia_da_cli_em_dia() {
        let crate_dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("rode pelo cargo");
        let path = std::path::Path::new(&crate_dir).join("../../docs/referencia/cli.md");
        let page = render();
        // Sem CRLF: num checkout antigo do Windows (de antes do `eol=lf` do `.gitattributes`) só o fim de linha difere.
        if std::fs::read_to_string(&path).ok().map(|text| text.replace("\r\n", "\n")).as_deref() == Some(page.as_str()) {
            return;
        }
        assert_eq!(
            std::env::var("UPDATE_REFERENCE_DOCS").as_deref(),
            Ok("1"),
            "docs/referencia/cli.md está desatualizado. Rode `UPDATE_REFERENCE_DOCS=1 cargo test -p av referencia_da_cli_em_dia`."
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, page).unwrap();
    }

    #[test]
    fn referencia_da_cli_lista_todos_os_comandos() {
        let page = render();
        for command in Cli::command().get_subcommands().filter(|c| !c.is_hide_set()) {
            assert!(page.contains(&format!("### `av {}`", command.get_name())), "{}", command.get_name());
        }
        assert!(page.contains("`--addr <ADDR>`") && page.contains("`AV_ADDR`"));
    }
}
