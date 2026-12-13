"""Gera o catálogo e os pacotes dos plugins oficiais, sem executar os plugins."""
import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path
import re
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1] / "plugins"
SDK = Path(__file__).resolve().parents[1] / "crates" / "plugin-sdk"
# A cópia do SDK que cada plugin leva para rodar isolado. A fonte é `crates/plugin-sdk`.
SDK_COPIES = {"av-plugin-sdk.ts": "ts/av-plugin-sdk.ts", "av_plugin_sdk.py": "python/av_plugin_sdk.py"}


def sync_sdk(folder, check, sdk=SDK):
    """Iguala as cópias do SDK do plugin à fonte. Com `check`, só devolve as que estão diferentes."""
    stale = []
    for name, source in SDK_COPIES.items():
        copy = folder / name
        if copy.is_symlink() or not copy.is_file():
            continue
        data = (sdk / source).read_bytes()
        if copy.read_bytes() == data:
            continue
        stale.append(f"plugins/{folder.name}/{name}")
        if not check:
            copy.write_bytes(data)
    return stale


def entry(folder, output):
    if folder.is_symlink() or not re.fullmatch(r"[a-z][a-z0-9-]{1,31}", folder.name):
        raise ValueError(f"diretório inválido: {folder}")
    for name in ("plugin.toml", "package.toml"):
        if (folder / name).is_symlink():
            raise ValueError(f"link proibido em {folder}")
    manifest = tomllib.loads((folder / "plugin.toml").read_text(encoding="utf-8"))
    package = tomllib.loads((folder / "package.toml").read_text(encoding="utf-8"))
    if manifest["id"] != folder.name or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", manifest["version"]):
        raise ValueError(f"id ou versão inválida em {folder}")
    meta = {key: manifest[key] for key in ("id", "name", "version", "api")}
    meta.update(description=manifest.get("description", ""), publisher="agent-vision",
                category=package["category"], runtime=package["runtime"], license=package["license"],
                tags=package.get("tags", []), path="plugins/" + folder.name)
    names = package["files"]
    if not isinstance(names, list) or "plugin.toml" not in names or len(set(names)) != len(names):
        raise ValueError("liste plugin.toml e os demais arquivos uma única vez")
    files = []
    payload = []
    for name in sorted(names):
        parts = name.split("/")
        if parts[0] == "data" or any(not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_.-]*", p) for p in parts):
            raise ValueError(f"caminho inválido: {name}")
        path = folder
        for part in parts:
            path = path / part
            if path.is_symlink():
                raise ValueError(f"link proibido: {name}")
        if not path.is_file():
            raise ValueError(f"arquivo obrigatório: {name}")
        data = path.read_bytes()
        executable = name in package.get("executables", [])
        files.append(dict(path=name, sha256=hashlib.sha256(data).hexdigest(), executable=executable))
        payload.append((name, data, executable))
    if output:
        output.mkdir(parents=True, exist_ok=True)
        artifact = output / f"av-plugin-{folder.name}-{manifest['version']}.tar.gz"
        with artifact.open("wb") as file, gzip.GzipFile(filename="", fileobj=file, mode="wb", mtime=0) as gz:
            with tarfile.open(fileobj=gz, mode="w") as archive:
                for name, data, executable in payload:
                    member = tarfile.TarInfo(folder.name + "/" + name)
                    member.size = len(data)
                    member.mode = 0o755 if executable else 0o644
                    archive.addfile(member, io.BytesIO(data))
    return dict(**meta, files=files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    folders = [folder for folder in sorted(ROOT.iterdir()) if folder.is_dir()]
    stale = [path for folder in folders for path in sync_sdk(folder, args.check)]
    if args.check and stale:
        raise SystemExit("cópia do SDK desatualizada (" + ", ".join(stale) + "), rode python3 scripts/plugin-catalog.py")
    plugins = [entry(folder, args.output) for folder in folders]
    text = json.dumps({"version": 1, "plugins": plugins}, indent=2, ensure_ascii=False) + "\n"
    path = ROOT / "catalog.json"
    if args.check:
        if path.read_text(encoding="utf-8") != text:
            raise SystemExit("catálogo desatualizado, rode python3 scripts/plugin-catalog.py")
    else:
        path.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
