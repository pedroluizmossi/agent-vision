"""Testes das labels de PR. Nada aqui fala com o GitHub."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from pr_labels import area, changes, complete, labels  # noqa: E402


class Labels(unittest.TestCase):
    def test_cada_caminho_tem_a_sua_area(self):
        for path, name in {
            "app/src/api.ts": "app", "app/src-tauri/src/main.rs": "desktop", "crates/core/src/model.rs": "core", "crates/fake-cli/src/lib.rs": "core",
            "crates/daemon/src/lib.rs": "daemon", "crates/cli/src/main.rs": "cli", "crates/plugin-sdk/ts/a.ts": "plugins",
            "crates/official-plugins/src/lib.rs": "plugins", "site/a.ts": "site", "docs/README.md": "docs", "AGENTS.md": "docs",
            "Cargo.toml": "infra", ".github/workflows/ci.yml": "infra", "scripts/a.py": "infra",
        }.items():
            self.assertEqual(area(path), name, path)

    def test_o_tamanho_muda_logo_depois_do_limite(self):
        for lines, size in {100: "P", 101: "M", 500: "M", 501: "G", 1500: "G", 1501: "GG"}.items():
            self.assertEqual(labels([("docs/a.md", lines)])[0], f"tamanho: {size}")

    def test_entram_a_maior_area_e_as_que_tem_dez_por_cento(self):
        self.assertEqual(labels([("app/src/a.ts", 90), ("docs/a.md", 10)]), ["tamanho: P", "área: app", "área: docs"])
        self.assertEqual(labels([("app/src/a.ts", 91), ("docs/a.md", 9)]), ["tamanho: P", "área: app"])

    def test_arquivo_gerado_so_conta_quando_esta_sozinho(self):
        self.assertEqual(labels([("Cargo.lock", 9000), ("docs/a.md", 3)]), ["tamanho: P", "área: docs"])
        self.assertEqual(labels([("Cargo.lock", 200)]), ["tamanho: M", "área: infra"])

    def test_sem_linhas_a_area_sai_dos_arquivos(self):
        self.assertEqual(labels([("app/src/a.ts", 0), ("app/src/a.tsx", 0), ("docs/a.md", 0)]), ["tamanho: P", "área: app", "área: docs"])
        self.assertEqual(labels([]), [])

    def test_troca_so_as_labels_daqui(self):
        add, remove = changes(["bug", "tamanho: P", "área: docs"], ["tamanho: M", "área: docs"])
        self.assertEqual((add, remove), (["tamanho: M"], ["tamanho: P"]))

    def test_o_check_pede_um_tamanho_e_uma_area(self):
        self.assertTrue(complete(["bug", "tamanho: P", "área: docs", "área: app"]))
        for current in ([], ["tamanho: P"], ["área: docs"], ["tamanho: P", "tamanho: M", "área: docs"]):
            self.assertFalse(complete(current), current)


if __name__ == "__main__":
    unittest.main()
