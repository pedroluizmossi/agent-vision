#!/usr/bin/env python3
"""Confere a versão ou prepara o próximo lançamento no próprio PR da funcionalidade.

Com `--beta X.Y.Z-beta.N`, carimba os arquivos para a compilação do canal beta. Só o workflow `beta.yml` usa, e o resultado não é
commitado: uma árvore carimbada é recusada por todas as outras formas de uso, inclusive a da release.
"""
import argparse
import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION = r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"


def prepare(root, new=None, tag=None, beta=None):
    cargo = root / "Cargo.toml"
    manifest = tomllib.loads(cargo.read_text(encoding="utf-8"))["workspace"]
    old = manifest["package"]["version"]
    if not re.fullmatch(VERSION, old) or (tag is not None and tag != f"v{old}"):
        raise ValueError(f"versão {old} incompatível com a tag {tag}")
    if new is not None and (not re.fullmatch(VERSION, new) or
                            tuple(map(int, new.split("."))) <= tuple(map(int, old.split(".")))):
        raise ValueError("use uma versão X.Y.Z maior que a atual")
    if beta is not None and (not re.fullmatch(VERSION + r"-beta\.[1-9][0-9]*", beta) or
                             tuple(map(int, beta.split("-")[0].split("."))) < tuple(map(int, old.split(".")))):
        raise ValueError("use uma versão X.Y.Z-beta.N que não seja menor que a atual")
    new = new or beta
    version = new or old
    updates = {}

    def replace(path, text, prefix):
        text, count = re.subn(prefix + re.escape(old) + '(?=")', lambda m: m[1] + version, text, flags=re.M)
        if count != 1:
            raise ValueError(f"versão ausente ou divergente em {path.name}")
        return text

    updates[cargo] = replace(cargo, cargo.read_text(encoding="utf-8"), r'(^\[workspace\.package\]\s+version = ")')
    for path in [root / "app/package.json", root / "app/src-tauri/tauri.conf.json"]:
        text = path.read_text(encoding="utf-8")
        if json.loads(text)["version"] != old:
            raise ValueError(f"versão divergente em {path.name}")
        updates[path] = replace(path, text, r'(^  "version": ")')

    lock = root / "Cargo.lock"
    text = lock.read_text(encoding="utf-8")
    for pattern in manifest["members"]:
        for path in root.glob(pattern + "/Cargo.toml"):
            package = tomllib.loads(path.read_text(encoding="utf-8"))["package"]
            if package.get("version") == {"workspace": True}:
                name = re.escape(package["name"])
                text = replace(lock, text, rf'(^\[\[package\]\]\nname = "{name}"\nversion = ")')
    updates[lock] = text
    # Nenhum arquivo é alterado antes de conferir todos os manifestos e o lockfile.
    if new:
        for path, content in updates.items():
            path.write_bytes(content.encode())
    return version


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("version", nargs="?", help="nova versão X.Y.Z, sem v")
    group.add_argument("--tag", help="confere a tag vX.Y.Z sem editar arquivos")
    group.add_argument("--beta", metavar="X.Y.Z-beta.N", help="carimba a versão do canal beta, sem commit")
    args = parser.parse_args()
    try:
        print(prepare(ROOT, args.version, args.tag, args.beta))
    except ValueError as error:
        parser.error(str(error))
