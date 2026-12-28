#!/usr/bin/env python3
"""O canal beta no GitHub (ADR 0078): a versão do próximo beta e o manifesto que quem segue o canal lê.

    python3 scripts/beta-channel.py version <número da execução> <pasta do código>
    python3 scripts/beta-channel.py sync --expect vX.Y.Z[-beta.N] [--create]

`version` só lê o `Cargo.toml` do código e a lista de releases.

`sync` aponta a pré-release `beta` para a versão mais nova entre as estáveis e os betas publicados. Ele parte sempre da lista, e
não de quem o chamou: assim, rodar de novo, fora de ordem ou no lugar de outra execução dá o mesmo resultado. Com `--create`
(o `beta.yml`), cria o canal se faltar e apaga os betas antigos. Sem ele (a `release.yml`), um canal que não existe continua assim.

Usa o `gh`, com `GH_REPO` e `GH_TOKEN` do ambiente.
"""
import argparse
import json
import math
import re
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

CHANNEL = "beta"
KEEP = 5
NUMBER = r"(0|[1-9][0-9]*)"
TAG = re.compile(rf"v{NUMBER}\.{NUMBER}\.{NUMBER}(?:-beta\.([1-9][0-9]*))?")
NOTES = """O endereço fixo do canal beta do agent-vision, com o `latest.json` da versão mais nova. Não é uma versão para baixar.

Como seguir e como sair: https://github.com/pedroluizmossi/agent-vision/blob/master/docs/contribuir/release.md#canal-beta
"""


def parse(tag):
    """A ordem do semver: `(0, 34, 2, 7)` para um beta e infinito no lugar do 7 para a estável. `None` se não é uma versão."""
    match = TAG.fullmatch(tag)
    if not match:
        return None
    *base, beta = match.groups()
    return (*map(int, base), int(beta) if beta else math.inf)


def is_beta(release):
    version = parse(release["tag_name"])
    return version is not None and version[3] != math.inf and release["prerelease"]


def is_stable(release):
    version = parse(release["tag_name"])
    return version is not None and version[3] == math.inf and not release["prerelease"] and not release["draft"]


def next_version(code, run, releases):
    """`X.Y.Z-beta.N`, maior que a última estável e menor que qualquer próxima."""
    current = parse(f"v{code}")
    if current is None or current[3] != math.inf or run < 1:
        raise ValueError(f"versão ou execução inválida: {code}, {run}")
    latest = max((parse(r["tag_name"])[:3] for r in releases if is_stable(r)), default=(0, 0, 0))
    major, minor, patch = current[:3]
    # Também quando o código ficou para trás: um beta dele não pode ser menor que a estável.
    if (major, minor, patch) <= latest:
        major, minor, patch = latest[0], latest[1], latest[2] + 1
    return f"{major}.{minor}.{patch}-beta.{run}"


def newest(releases):
    """A tag que o canal oferece; `None` sem nenhuma versão publicada."""
    published = [r["tag_name"] for r in releases if is_stable(r) or (is_beta(r) and not r["draft"])]
    return max(published, key=parse, default=None)


def outdated(releases, offered):
    """Os betas a apagar: ficam os `KEEP` das últimas execuções e o que o canal oferece. Um rascunho mais novo que os que ficam
    pode ser de uma execução em andamento."""
    order = lambda r: parse(r["tag_name"])[3]
    betas = sorted(filter(is_beta, releases), key=order, reverse=True)
    published = [r for r in betas if not r["draft"]]
    if len(published) <= KEEP:
        return []
    oldest = order(published[KEEP - 1])
    return [r for r in betas if order(r) < oldest and r["tag_name"] != offered]


def gh(*args):
    return subprocess.run(["gh", *args], check=True, stdout=subprocess.PIPE, text=True).stdout


def list_releases(gh):
    pages = json.loads(gh("api", "--paginate", "--slurp", "repos/{owner}/{repo}/releases?per_page=100"))
    return [release for page in pages for release in page]


def sync(gh, expect, create, wait=3):
    if parse(expect) is None:
        raise ValueError(f"tag inválida: {expect}")
    # A lista pode demorar uns segundos para mostrar a release recém-publicada.
    for attempt in range(10):
        if attempt:
            time.sleep(wait)
        releases = list_releases(gh)
        if any(r["tag_name"] == expect and not r["draft"] for r in releases):
            break
    else:
        raise ValueError(f"a release {expect} não apareceu na lista")

    exists = any(r["tag_name"] == CHANNEL for r in releases)
    if not exists and not create:
        print("o canal beta ainda não existe: nada a fazer")
        return
    offered = newest(releases)
    if offered != expect:
        print(f"::warning::O canal beta já oferece a {offered}, que é maior: a {expect} só se instala pela página dela.")
    with tempfile.TemporaryDirectory() as folder:
        gh("release", "download", offered, "--pattern", "latest.json", "--dir", folder)
        manifest = Path(folder) / "latest.json"
        if json.loads(manifest.read_text())["version"] != offered.removeprefix("v"):
            raise ValueError(f"o latest.json da {offered} é de outra versão")
        if exists:
            gh("release", "upload", CHANNEL, str(manifest), "--clobber")
        else:
            gh("release", "create", CHANNEL, str(manifest), "--prerelease", "--latest=false", "--title", "Canal beta", "--notes", NOTES)
    print(f"o canal beta oferece a {offered}")
    if not create:
        return
    for release in outdated(releases, offered):
        tag = release["tag_name"]
        # A tag antes: se a segunda chamada falhar, a release fica na lista (como rascunho) e sai na próxima vez.
        refs = json.loads(gh("api", f"repos/{{owner}}/{{repo}}/git/matching-refs/tags/{tag}"))
        if any(ref["ref"] == f"refs/tags/{tag}" for ref in refs):
            gh("api", "--method", "DELETE", f"repos/{{owner}}/{{repo}}/git/refs/tags/{tag}")
        gh("api", "--method", "DELETE", f"repos/{{owner}}/{{repo}}/releases/{release['id']}")
        print(f"apagado: {tag}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    version = commands.add_parser("version")
    version.add_argument("run", type=int)
    version.add_argument("source", type=Path)
    channel = commands.add_parser("sync")
    channel.add_argument("--expect", required=True)
    channel.add_argument("--create", action="store_true")
    args = parser.parse_args()
    try:
        if args.command == "version":
            code = tomllib.loads((args.source / "Cargo.toml").read_text())["workspace"]["package"]["version"]
            print(next_version(code, args.run, list_releases(gh)))
        else:
            sync(gh, args.expect, args.create)
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"::error::{error}")


if __name__ == "__main__":
    main()
