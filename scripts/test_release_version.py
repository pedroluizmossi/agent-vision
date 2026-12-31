"""Testes da preparação de versão em uma cópia descartável dos manifestos."""
import os
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
prepare = runpy.run_path(str(ROOT / "scripts/release-version.py"))["prepare"]


class Versao(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for pattern in ("Cargo.toml", "Cargo.lock", "crates/*/Cargo.toml", "app/src-tauri/Cargo.toml",
                        "app/package.json", "app/src-tauri/tauri.conf.json"):
            for source in ROOT.glob(pattern):
                dest = self.root / source.relative_to(ROOT)
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, dest)
        self.old = prepare(self.root)
        self.new = f"{int(self.old.split('.')[0])+1}.0.0"

    def test_atualiza_workspace_e_app_sem_alterar_dependencias(self):
        lock = self.root / "Cargo.lock"
        extra = f'\n[[package]]\nname = "outra"\nversion = "{self.old}"\n'
        with lock.open("a") as out:
            out.write(extra)
        prepare(self.root, self.new)
        self.assertEqual(prepare(self.root, tag="v" + self.new), self.new)
        self.assertTrue(lock.read_text().endswith(extra))
        with self.assertRaises(ValueError):
            prepare(self.root, tag="v" + self.old)

    def test_preserva_os_acentos_onde_o_sistema_nao_usa_utf8(self):
        cargo = self.root / "Cargo.toml"
        before = cargo.read_bytes()
        code = "import pathlib, runpy, sys; runpy.run_path(sys.argv[1])['prepare'](pathlib.Path(sys.argv[2]), sys.argv[3])"
        # Como no Windows, onde o Python até a 3.14 lê os arquivos na página de código do sistema.
        env = {**os.environ, "LC_ALL": "C", "PYTHONCOERCECLOCALE": "0", "PYTHONUTF8": "0"}
        subprocess.run([sys.executable, "-c", code, ROOT / "scripts/release-version.py", self.root, self.new], env=env, check=True)
        self.assertEqual(cargo.read_bytes(), before.replace(f'version = "{self.old}"'.encode(), f'version = "{self.new}"'.encode(), 1))

    def test_recusa_versoes_invalidas_e_retrocessos(self):
        for version in ("0.0.0", self.old, "v2.0.0", "1.2", "01.2.3", "1.2.3\n"):
            with self.subTest(version=version), self.assertRaises(ValueError):
                prepare(self.root, version)
        self.assertEqual(prepare(self.root), self.old)

    def test_beta_carimba_os_mesmos_arquivos_e_nao_vira_release(self):
        beta = f"{self.old}-beta.7"
        self.assertEqual(prepare(self.root, beta=beta), beta)
        for name in ("Cargo.toml", "Cargo.lock", "app/package.json", "app/src-tauri/tauri.conf.json"):
            self.assertIn(f'"{beta}"', (self.root / name).read_text(), name)
        # Uma árvore carimbada não passa por nenhum caminho da release.
        for args in ({}, {"tag": "v" + beta}, {"new": self.new}):
            with self.subTest(args=args), self.assertRaises(ValueError):
                prepare(self.root, **args)

    def test_estavel_recusa_sufixo_e_beta_exige_um(self):
        beta = f"{self.new}-beta.1"
        with self.assertRaises(ValueError):
            prepare(self.root, beta)
        with self.assertRaises(ValueError):
            prepare(self.root, tag=f"v{self.old}-beta.1")
        for bad in (self.new, "0.0.1-beta.1", self.new + "-beta.0", self.new + "-beta", self.new + "-rc.1", beta + "\n"):
            with self.subTest(beta=bad), self.assertRaises(ValueError):
                prepare(self.root, beta=bad)
        self.assertEqual(prepare(self.root), self.old)

    def test_lock_divergente_nao_deixa_edicao_parcial(self):
        lock = self.root / "Cargo.lock"
        lock.write_text(lock.read_text().replace(f'version = "{self.old}"', 'version = "0.0.0"'))
        before = {p: p.read_bytes() for p in self.root.rglob("*") if p.is_file()}
        with self.assertRaises(ValueError):
            prepare(self.root, self.new)
        for p, data in before.items():
            self.assertEqual(p.read_bytes(), data)


if __name__ == "__main__":
    unittest.main()
