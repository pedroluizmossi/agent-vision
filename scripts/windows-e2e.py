"""Teste local do Windows. Compile com cargo build -p av e use Node >= 22.18.
Com --github também consulta o repositório pelo gh autenticado (somente leitura).
"""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import tarfile
import tempfile
import time
from urllib.error import URLError
from urllib.request import ProxyHandler, Request, build_opener

ROOT = Path(__file__).resolve().parents[1]
AV = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "debug/av.exe"
# O último My TODO que veio dentro do app. As versões novas são testadas na loja.
TODO = ROOT / "crates/daemon/src/packages/fixtures/plugin/todo-do-app-0.3.0.tar.gz"


def github(api, tmp):
    folder = tmp / "Projeto local"
    subprocess.run(["git", "init", "-q", folder], check=True)
    repo = "pedroluizmossi/agent-vision"
    subprocess.run(["git", "-C", folder, "remote", "add", "origin",
                    f"https://github.com/{repo}.git"], check=True)
    project = api("/projects", {"path": str(folder)})
    [status] = api("/repos/status?refresh=true")
    info = status["remote"]
    assert info["project_id"] == project["id"] and info["repo"] == repo, info
    assert not info.get("error") and info["default_branch"], info
    print("GitHub OK", info["repo"], info["default_branch"], info["ci"])


def todo(api, directory):
    def plugin():
        return next(p for p in api("/plugins") if p["id"] == "todo")

    def wait_ready():
        for _ in range(150):
            if plugin()["runtime"] == "running":
                return
            time.sleep(.1)
        raise TimeoutError(plugin())

    def agenda(control=None, **values):
        body = {"screen": True}
        if control:
            body["interaction"] = {"id": control["id"], "values": values}
        return api("/plugins/todo/actions/agenda", body)["blocks"]

    def block(blocks, kind):
        return next(b for b in blocks if b["type"] == kind)

    p = plugin()
    manifest = p["manifest"]
    approval = dict(manifest["permissions"], command=manifest["command"], digest=p["digest"])
    api("/plugins/todo/enable", approval)
    assert plugin()["runtime"] == "blocked", plugin()
    api("/plugins/todo/disable", {})
    api("/plugins/todo/enable", dict(approval, windows_trusted=True, actions=["agenda"]))
    wait_ready()
    created = agenda(block(agenda(), "form"), title="Ação inicial")
    rows = block(created, "list")
    [item] = rows["items"]
    assert item["label"] == "Ação inicial" and not item["checked"]
    form = block(agenda(rows, item=item["id"], action="edit"), "form")
    fields = {f["id"]: f["value"] for f in form["inputs"] if f.get("value")}
    fields["title"] = "Revisão final"
    edited = block(agenda(form, **fields), "list")
    assert edited["items"][0]["label"] == fields["title"]
    agenda(edited, item=item["id"], checked="true")
    api("/plugins/todo/restart", {})
    wait_ready()
    done = agenda(block(agenda(), "tabs"), value="done")
    [saved] = block(done, "list")["items"]
    assert saved["checked"] and saved["id"] == item["id"] and saved["label"] == fields["title"]
    (directory / "alteracao.txt").write_text("teste")
    assert plugin()["status"] == "needs_approval", plugin()
    print("Todo OK")


def run(tmp, check_github):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        addr = f"127.0.0.1:{sock.getsockname()[1]}"
    plugins = tmp / "plugins"
    with tarfile.open(TODO) as package:
        package.extractall(plugins, filter="data")
    env = dict(os.environ, USERPROFILE=str(tmp), HOME=str(tmp), AV_ADDR=addr, AV_DB=str(tmp / "av.db"),
               AV_PLUGINS_DIR=str(plugins), CODEX_HOME=str(tmp / ".codex"), CLAUDE_CONFIG_DIR=str(tmp / ".claude"),
               AV_LIMITS_DIR=str(tmp / "limits"))
    opener = build_opener(ProxyHandler({}))

    def api(path, body=None):
        token = (tmp / "token").read_text().strip()
        headers = {"Content-Type": "application/json", "Authorization": "Bearer " + token}
        request = Request("http://" + addr + "/api" + path, headers=headers,
                          data=None if body is None else json.dumps(body).encode())
        with opener.open(request, timeout=30) as response:
            data = response.read()
            return json.loads(data) if data else None

    daemon = subprocess.Popen([AV, "daemon"], cwd=tmp, env=env)
    try:
        for _ in range(150):
            if daemon.poll() is not None:
                raise RuntimeError("daemon terminou antes de responder")
            try:
                api("/plugins")
                break
            except (FileNotFoundError, URLError):
                time.sleep(.1)
        else:
            raise TimeoutError("daemon não iniciou")
        if check_github:
            github(api, tmp)
        todo(api, plugins / "todo")
    finally:
        try:
            if daemon.poll() is None:
                subprocess.run([AV, "daemon", "stop"], cwd=tmp, env=env, timeout=15, check=True)
                daemon.wait(timeout=15)
        finally:
            if daemon.poll() is None:
                daemon.kill()
                daemon.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="AV ação ") as name:
        run(Path(name), args.github)
