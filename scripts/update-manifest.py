#!/usr/bin/env python3
"""Monta o `latest.json` que o app, o daemon e a `av` leem para se atualizar (ADR 0062).

    python3 scripts/update-manifest.py <versão> <pasta com os pacotes e os .sig>

`X.Y.Z` exige os sete pacotes da release. `X.Y.Z-beta.N` leva só os do canal beta: o AppImage, o `-setup.exe` e a `av`
dos dois sistemas.

Cada pacote precisa do `.sig` do `tauri signer sign --app-version <versão>` ao lado. O arquivo sai na mesma pasta. Quem confere a
assinatura é o cliente: aqui só se confere que ela é deste arquivo e desta versão, para não publicar um manifesto que
ninguém aceitaria.
"""

import base64
import datetime
import json
import pathlib
import re
import sys

DOWNLOAD = "https://github.com/pedroluizmossi/agent-vision/releases/download"
BETA = ("linux-x86_64-appimage", "windows-x86_64-nsis", "cli-linux-x86_64", "cli-windows-x86_64")


def packages(version: str) -> dict[str, str]:
    """A chave que cada cliente procura e o arquivo dela."""
    number = r"(?:0|[1-9][0-9]*)"
    match = re.fullmatch(rf"{number}\.{number}\.{number}(-beta\.[1-9][0-9]*)?", version)
    if not match:
        sys.exit(f"versão inválida: {version}")
    names = {
        "linux-x86_64-appimage": f"agent-vision_{version}_amd64.AppImage",
        "linux-x86_64-deb": f"agent-vision_{version}_amd64.deb",
        "linux-x86_64-rpm": f"agent-vision-{version}-1.x86_64.rpm",
        "windows-x86_64-nsis": f"agent-vision_{version}_x64-setup.exe",
        "windows-x86_64-msi": f"agent-vision_{version}_x64_en-US.msi",
        "cli-linux-x86_64": f"av-v{version}-x86_64-unknown-linux-gnu.tar.gz",
        "cli-windows-x86_64": f"av-v{version}-x86_64-pc-windows-msvc.zip",
    }
    return {key: names[key] for key in BETA} if match[1] else names


def signature(path: pathlib.Path, version: str) -> str:
    text = path.with_name(path.name + ".sig").read_text().strip()
    comment = base64.b64decode(text).decode().splitlines()[2]
    fields = dict(part.split(":", 1) for part in comment.removeprefix("trusted comment: ").split("\t"))
    if fields.get("file") != path.name or fields.get("version") != version:
        sys.exit(f"a assinatura de {path.name} é de outro arquivo ou de outra versão: {comment}")
    return text


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    version, folder = sys.argv[1], pathlib.Path(sys.argv[2])
    platforms = {}
    for key, name in packages(version).items():
        if not (folder / name).is_file():
            sys.exit(f"falta o pacote {name}")
        platforms[key] = {"url": f"{DOWNLOAD}/v{version}/{name}", "signature": signature(folder / name, version)}
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    manifest = {"version": version, "notes": "", "pub_date": now, "platforms": platforms}
    (folder / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    main()
