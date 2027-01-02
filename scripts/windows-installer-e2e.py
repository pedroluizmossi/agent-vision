"""Percorre a tela única do instalador do Windows (ADR 0122).

Empacota um app de mentira, com outro nome, usando a CLI do Tauri e o gancho `app/src-tauri/installer/tela.nsh` do repositório.
Depois instala, atualiza e desinstala clicando na janela. Não toca no agent-vision instalado neste computador.

Precisa do Rust, do Node e das dependências do app (`pnpm install` em `app/`):

    python scripts/windows-installer-e2e.py
"""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import winreg

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "app/src-tauri"
NAME = "agent-vision-ensaio"
HOME = Path(os.environ["LOCALAPPDATA"]) / NAME
UNINSTALL = rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{NAME}"
# Os textos nos dois idiomas do instalador: o do Windows decide qual aparece.
INSTALL, UPDATE, REINSTALL = {"Instalar", "Install"}, {"Atualizar", "Update"}, {"Reinstalar", "Reinstall"}
OPTIONS = {"Opções", "Options"}
CLOSE_APP = {f"Feche o {NAME} para continuar.", f"Close {NAME} to continue."}
DONE = {"Tudo pronto", "All set"}
SHORTCUT = {"Criar atalho na área de trabalho", "Create a desktop shortcut"}

user32 = ctypes.WinDLL("user32")
CALLBACK = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
user32.EnumWindows.argtypes = [CALLBACK, wintypes.LPARAM]
user32.EnumChildWindows.argtypes = [wintypes.HWND, CALLBACK, wintypes.LPARAM]
user32.SendMessageTimeoutW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, ctypes.c_void_p, wintypes.UINT,
                                       wintypes.UINT, ctypes.c_void_p]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.IsWindowVisible.argtypes = [wintypes.HWND]
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
WM_GETTEXT, WM_COMMAND, BM_CLICK, IDOK, IDCANCEL = 0x0D, 0x111, 0xF5, 1, 2


def text(window):
    buffer = ctypes.create_unicode_buffer(512)
    user32.SendMessageTimeoutW(window, WM_GETTEXT, 512, buffer, 2, 2000, None)
    return buffer.value


def collect(enum):
    found = []
    callback = CALLBACK(lambda window, _: found.append(window) or True)
    enum(callback)
    return found


class Window:
    """O instalador aberto, lido pelos controles visíveis."""

    def __init__(self, setup, *args):
        self.process = subprocess.Popen([setup, *args])

    def handle(self):
        for window in collect(lambda callback: user32.EnumWindows(callback, 0)):
            pid = wintypes.DWORD()
            user32.GetWindowThreadProcessId(window, ctypes.byref(pid))
            if pid.value == self.process.pid and user32.IsWindowVisible(window):
                return window
        return None

    def controls(self):
        top = self.handle()
        if not top:
            return {}
        children = collect(lambda callback: user32.EnumChildWindows(top, callback, 0))
        return {text(child): child for child in children if user32.IsWindowVisible(child)}

    def wait(self, texts, seconds=30):
        end = time.monotonic() + seconds
        seen = {}
        while time.monotonic() < end:
            seen = self.controls() or seen
            for label in texts:
                if label in seen:
                    return seen[label]
            time.sleep(0.1)
        raise AssertionError(f"Esperava {texts} na janela; havia {sorted(seen)}")

    def click(self, texts):
        user32.PostMessageW(self.wait(texts), BM_CLICK, 0, 0)

    def finish(self):
        self.wait(DONE, 60)
        assert self.process.wait(20) == 0, f"O instalador saiu com {self.process.returncode}"

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.process.poll() is None:
            self.process.kill()


def package(folder, version):
    """Empacota o app de mentira na versão pedida e devolve o `-setup.exe`."""
    config = json.loads((APP / "tauri.conf.json").read_text(encoding="utf8"))
    nsis = config["bundle"]["windows"]["nsis"]
    nsis["compression"] = "none"
    for key in ("installerIcon", "uninstallerIcon", "installerHooks"):
        nsis[key] = str(APP / nsis[key])
    (folder / "src-tauri/src").mkdir(parents=True, exist_ok=True)
    (folder / "dist").mkdir(exist_ok=True)
    (folder / "dist/index.html").write_text("", encoding="utf8")
    (folder / "src-tauri/tauri.conf.json").write_text(json.dumps({
        "productName": NAME, "version": version, "identifier": "dev.agentvision.ensaio",
        "build": {"frontendDist": "../dist"},
        "bundle": {"active": True, "targets": ["nsis"], "icon": [str(APP / "icons/icon.ico")],
                   "windows": {"nsis": nsis, "webviewInstallMode": {"type": "skip"}}},
    }), encoding="utf8")
    (folder / "src-tauri/Cargo.toml").write_text(
        f'[package]\nname = "{NAME}"\nversion = "{version}"\nedition = "2024"\n\n[workspace]\n', encoding="utf8")
    # Com um argumento, fica aberto: é assim que o teste simula o app em uso.
    (folder / "src-tauri/src/main.rs").write_text(
        '#![windows_subsystem = "windows"]\nfn main() {\n    if std::env::args().len() > 1 {\n'
        "        std::thread::sleep(std::time::Duration::from_secs(120));\n    }\n}\n", encoding="utf8")
    env = {**os.environ, "CARGO_TARGET_DIR": str(folder / "target")}
    subprocess.run(["cargo", "build", "--release", "--quiet"], cwd=folder / "src-tauri", env=env, check=True)
    subprocess.run(["node", ROOT / "app/node_modules/@tauri-apps/cli/tauri.js", "bundle", "--bundles", "nsis"],
                   cwd=folder, env=env, check=True)
    return folder / f"target/release/bundle/nsis/{NAME}_{version}_x64-setup.exe"


def installed():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL) as key:
            return winreg.QueryValueEx(key, "DisplayVersion")[0]
    except FileNotFoundError:
        return None


def user_path():
    """O PATH do usuário como está no registro, com o tipo."""
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as key:
        try:
            return winreg.QueryValueEx(key, "Path")
        except FileNotFoundError:
            return None


def desktop_shortcut():
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER,
                        r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders") as key:
        return Path(os.path.expandvars(winreg.QueryValueEx(key, "Desktop")[0])) / f"{NAME}.lnk"


def uninstall():
    # Com `_?=` o desinstalador roda no lugar e dá para esperar por ele; em troca, não apaga a si mesmo.
    if (HOME / "uninstall.exe").exists():
        subprocess.run(f'"{HOME / "uninstall.exe"}" /S _?={HOME}', check=True, timeout=60)
        (HOME / "uninstall.exe").unlink(missing_ok=True)
        HOME.rmdir()


def check(old, new):
    app = HOME / f"{NAME}.exe"
    shortcut = desktop_shortcut()
    path, av = user_path(), str(Path(os.environ["APPDATA"]) / NAME / "bin")

    def av_in_path():
        return (user_path() or ("", 0))[0].split(";").count(av)

    with Window(old) as window:
        window.wait(INSTALL)
        assert str(HOME) not in window.controls(), "As opções deveriam abrir fechadas"
        window.click(OPTIONS)
        window.wait({str(HOME)})
        window.wait(SHORTCUT)
        window.click(INSTALL)
        window.finish()
    assert app.exists() and installed() == "0.0.1" and shortcut.exists()
    assert av_in_path() == 1, "O av deveria estar no PATH do usuário"
    print("Instalar: OK")

    shortcut.unlink()
    with Window(new) as window:
        window.wait(UPDATE)
        window.click(OPTIONS)
        window.wait(SHORTCUT)
        assert str(HOME) not in window.controls(), "A pasta não muda com o app instalado"
        window.click(UPDATE)
        window.finish()
    assert installed() == "0.0.2", installed()
    assert not shortcut.exists(), "Atualizar não devolve o atalho que a pessoa apagou"
    print("Atualizar: OK")

    with Window(new) as window:
        window.click(REINSTALL)
        window.finish()
    assert installed() == "0.0.2"
    print("Reinstalar: OK")

    with Window(old) as window:
        window.click({"Instalar a 0.0.1", "Install 0.0.1"})
        window.finish()
    assert installed() == "0.0.1"
    print("Voltar de versão: OK")

    # Como o atualizador do app chama (`installMode: passive`).
    subprocess.run([new, "/P", "/UPDATE", "/R"], check=True, timeout=60)
    assert installed() == "0.0.2"
    print("Atualização pelo app: OK")

    running = subprocess.Popen([app, "aberto"])
    try:
        with Window(new) as window:
            window.click(REINSTALL)
            # O Tauri pergunta se pode encerrar o app. Recusar volta para a primeira tela, e aceitar o fecha e segue.
            window.wait({"Cancelar", "Cancel"})
            user32.PostMessageW(window.handle(), WM_COMMAND, IDCANCEL, 0)
            window.wait(CLOSE_APP)
            assert running.poll() is None
            window.click(REINSTALL)
            window.wait({"Cancelar", "Cancel"})
            user32.PostMessageW(window.handle(), WM_COMMAND, IDOK, 0)
            window.finish()
        assert running.wait(5) is not None
    finally:
        running.kill()
        running.wait()
    print("App aberto: OK")

    assert av_in_path() == 1, "Instalar por cima não repete a pasta no PATH"
    uninstall()
    assert installed() is None and not HOME.exists()
    assert user_path() == path, f"Desinstalar devolve o PATH como estava: era {path}, ficou {user_path()}"
    print("Desinstalar: OK")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--keep", type=Path, help="pasta onde deixar os dois instaladores")
    args = parser.parse_args()
    if installed() or HOME.exists():
        raise SystemExit(f"Sobrou um ensaio em {HOME}: desinstale o {NAME} antes.")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        setups = [package(Path(tmp), version) for version in ("0.0.1", "0.0.2")]
        if args.keep:
            args.keep.mkdir(parents=True, exist_ok=True)
            setups = [Path(shutil.copy(setup, args.keep)) for setup in setups]
        try:
            check(*setups)
        finally:
            uninstall()
            desktop_shortcut().unlink(missing_ok=True)


if __name__ == "__main__":
    main()
