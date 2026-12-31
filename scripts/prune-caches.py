#!/usr/bin/env python3
"""Apaga da master os caches do Actions que uma entrada mais nova substituiu (`cache.yml`).

O repositório tem 10 GB. Acima disso o GitHub apaga o que está há mais tempo sem uso, e o cache da release é o primeiro a
sair: o app do Windows passa a compilar do zero. Os caches de PR e os do pnpm ficam como estão, porque são pequenos.
"""
import argparse
import json
import re
import subprocess

# A chave sem o que muda a cada gravação: no rust-cache, os resumos do ambiente e do `Cargo.lock`; no CodeQL, a versão da
# ferramenta, o commit e a execução.
FAMILIES = [
    re.compile(r"(v0-rust-.+)-[0-9a-f]{8}-[0-9a-f]{8}"),
    re.compile(r"(codeql-overlay-base-database-.+)-[0-9.]+-[0-9a-f]{40}-[0-9]+-[0-9]+"),
]


def superseded(caches, ref="refs/heads/master"):
    """Os caches de `ref` que não são o mais novo da própria família. Uma chave desconhecida nunca entra."""
    seen, old = set(), []
    for cache in sorted(caches, key=lambda c: (c["created_at"], c["id"]), reverse=True):
        family = next((m[1] for p in FAMILIES if (m := p.fullmatch(cache["key"]))), None)
        if cache["ref"] != ref or family is None:
            continue
        if family in seen:
            old.append(cache)
        seen.add(family)
    return old


def gh(*args):
    return subprocess.run(["gh", "api", *args], check=True, capture_output=True, text=True).stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true", help="só lista o que seria apagado")
    args = parser.parse_args()
    base = "repos/{owner}/{repo}/actions/caches"
    pages = json.loads(gh("--paginate", "--slurp", f"{base}?per_page=100"))
    caches = [cache for page in pages for cache in page["actions_caches"]]
    old = superseded(caches)
    for cache in old:
        print(f"{cache['size_in_bytes'] / 2**20:7.0f} MB  {cache['key']}")
        if not args.dry_run:
            try:
                gh("--method", "DELETE", f"{base}/{cache['id']}")
            except subprocess.CalledProcessError as error:
                # O GitHub pode ter apagado antes, pela cota.
                if "HTTP 404" not in error.stderr:
                    raise SystemExit(error.stderr) from error
    total, freed = (sum(c["size_in_bytes"] for c in group) / 2**30 for group in (caches, old))
    print(f"{total:.1f} GB em uso, {freed:.1f} GB substituídos")


if __name__ == "__main__":
    main()
