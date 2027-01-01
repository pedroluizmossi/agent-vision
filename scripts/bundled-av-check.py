#!/usr/bin/env python3
"""Confere que o app instalado traz o `av` e que o daemon dele o usa (ADR 0119).

    python3 scripts/bundled-av-check.py <executável do app> <versão>

O daemon sobe num perfil e numa porta temporários, com um PATH sem Rust, Git nem Node: o computador de quem só instalou o app.
"""

import json
import os
import pathlib
import socket
import subprocess
import sys
import tempfile
import time
from urllib.error import URLError
from urllib.request import ProxyHandler, Request, build_opener

AV = "av.exe" if os.name == "nt" else "av"


def bare_path() -> str:
    if os.name == "nt":
        root = pathlib.Path(os.environ["SystemRoot"])
        return os.pathsep.join(str(p) for p in (root / "System32", root))
    return "/usr/bin:/bin"


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    app, version = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2]
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        addr = f"127.0.0.1:{sock.getsockname()[1]}"
    opener = build_opener(ProxyHandler({}))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        home = pathlib.Path(folder).resolve()
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("AV_") and k.upper() != "PATH"}
        env.update(PATH=bare_path(), HOME=str(home), USERPROFILE=str(home), AV_ADDR=addr, AV_DB=str(home / "dados" / "av.db"),
                   CODEX_HOME=str(home / ".codex"), CLAUDE_CONFIG_DIR=str(home / ".claude"), AV_LIMITS_DIR=str(home / "limits"))

        def api(path: str, method: str = "GET"):
            token = (home / "dados" / "token").read_text().strip()
            request = Request(f"http://{addr}/api{path}", method=method, headers={"Authorization": f"Bearer {token}"})
            with opener.open(request, timeout=30) as response:
                data = response.read()
                return json.loads(data) if data else None

        daemon = subprocess.Popen([app, "daemon"], cwd=home, env=env)
        try:
            deadline = time.monotonic() + 60
            while True:
                if daemon.poll() is not None:
                    sys.exit(f"o daemon do app terminou antes de responder (código {daemon.returncode})")
                try:
                    found = api("/hub/clis")["av"]
                    break
                except (FileNotFoundError, URLError):
                    if time.monotonic() > deadline:
                        sys.exit("o daemon do app não respondeu em 60 s")
                    time.sleep(0.2)
            kept = home / "dados" / "bin" / AV
            if found is None or pathlib.Path(found) != kept:
                sys.exit(f"o daemon usa o av de {found}, e não a cópia do app em {kept}")
            said = subprocess.run([kept, "--version"], env=env, check=True, capture_output=True, text=True).stdout.split()
            if said[-1:] != [version]:
                sys.exit(f"o av do app diz {said}, e a versão é a {version}")
            print("o app traz o av", version)
            api("/shutdown", "POST")
            daemon.wait(timeout=30)
        finally:
            if daemon.poll() is None:
                daemon.kill()
                daemon.wait()


if __name__ == "__main__":
    main()
