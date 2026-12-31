#!/usr/bin/env python3
"""Põe em um PR as labels de tamanho e de área, calculadas pelos arquivos alterados.

    GH_REPO=dono/repositorio python3 scripts/pr_labels.py <número> [--dry-run | --check]

Roda em `.github/workflows/pr-labels.yml`. Em PR de fork, que só tem permissão de leitura, o workflow usa `--check`: confere se
as labels existem, e um mantenedor as põe rodando este script. Só mexe em `tamanho:` e `área:`; as outras ficam como estão.
"""
import json
import os
import re
import subprocess
import sys
from urllib.parse import quote

# Até quantas linhas (adicionadas + removidas) vai cada tamanho. Acima do último, GG.
SIZES = ((100, "P"), (500, "M"), (1500, "G"))
# Além da maior área, entram as que somam pelo menos esta parte das linhas.
SHARE = 0.10
# A primeira regra que casa decide a área.
AREAS = (
    (r"^app/src-tauri/", "desktop"),
    (r"^app/", "app"),
    (r"^crates/(core|fake-cli)/", "core"),
    (r"^crates/daemon/", "daemon"),
    (r"^crates/cli/", "cli"),
    (r"^crates/(plugin-sdk|official-plugins)/", "plugins"),
    (r"^site/", "site"),
    (r"^docs/|^[^/]+\.md$", "docs"),
)
OTHER = "infra"
# Não contam no tamanho nem na área.
GENERATED = re.compile(r"(^|/)(Cargo\.lock|pnpm-lock\.yaml|package-lock\.json)$|^app/src/bindings/|/fixtures/|\.(png|svg|jpe?g|webp|gif|ico|snap)$")
PREFIXES = ("tamanho: ", "área: ")


def area(path):
    return next((name for pattern, name in AREAS if re.search(pattern, path)), OTHER)


def labels(files):
    """As labels de um PR, a partir de pares (caminho, linhas)."""
    # Um PR só de arquivos gerados ou de imagens ainda precisa de tamanho e área.
    files = [f for f in files if not GENERATED.search(f[0])] or files
    if not files:
        return []
    total = sum(lines for _, lines in files)
    # Renomear ou trocar um binário não soma linhas: aí a área sai da conta de arquivos.
    weights = {}
    for path, lines in files:
        weights[area(path)] = weights.get(area(path), 0) + (lines if total else 1)
    ranked = sorted(weights.items(), key=lambda item: (-item[1], item[0]))
    cut = SHARE * sum(weights.values())
    size = next((name for limit, name in SIZES if total <= limit), "GG")
    return [f"tamanho: {size}"] + [f"área: {name}" for i, (name, weight) in enumerate(ranked) if i == 0 or weight >= cut]


def changes(current, wanted):
    """O que pôr e o que tirar, sem tocar nas labels que não são daqui."""
    managed = [name for name in current if name.startswith(PREFIXES)]
    return [n for n in wanted if n not in current], [n for n in managed if n not in wanted]


def complete(current):
    """Se há exatamente um tamanho e pelo menos uma área."""
    sizes, areas = (sum(name.startswith(prefix) for name in current) for prefix in PREFIXES)
    return sizes == 1 and areas > 0


def gh(*args, body=None):
    done = subprocess.run(["gh", "api", *args], input=body, stdout=subprocess.PIPE, text=True, check=True)
    return done.stdout


def main(argv):
    number, repo = int(argv[0]), os.environ["GH_REPO"]
    issue = f"repos/{repo}/issues/{number}/labels"

    def current():
        return [label["name"] for page in json.loads(gh("--paginate", "--slurp", f"{issue}?per_page=100")) for label in page]

    pages = json.loads(gh("--paginate", "--slurp", f"repos/{repo}/pulls/{number}/files?per_page=100"))
    wanted = labels([(f["filename"], f["additions"] + f["deletions"]) for page in pages for f in page])
    print(f"#{number}: {', '.join(wanted) or 'nenhum arquivo alterado'}")
    if "--dry-run" in argv:
        return 0
    if "--check" in argv:
        if complete(current()):
            return 0
        print(f"::error::Faltam as labels de tamanho e de área. Um mantenedor as põe com: GH_REPO={repo} python3 scripts/pr_labels.py {number}")
        return 1
    add, remove = changes(current(), wanted)
    if add:
        gh("-X", "POST", issue, "--input", "-", body=json.dumps({"labels": add}))
    for name in remove:
        gh("-X", "DELETE", f"{issue}/{quote(name, safe='')}")
    # O check é obrigatório: confere o que ficou no PR, não o que foi pedido.
    final = [name for name in current() if name.startswith(PREFIXES)]
    if not wanted or sorted(final) != sorted(wanted):
        print(f"::error::O PR precisa de uma label de tamanho e uma de área, e ficou com: {', '.join(final) or 'nenhuma'}.")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
