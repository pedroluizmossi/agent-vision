"""Testes da limpeza dos caches do Actions. Nada aqui fala com o GitHub."""
import runpy
import unittest
from pathlib import Path

superseded = runpy.run_path(str(Path(__file__).with_name("prune-caches.py")))["superseded"]
MASTER = "refs/heads/master"


def cache(id, key, ref=MASTER):
    return {"id": id, "key": key, "ref": ref, "created_at": f"2026-12-31T04:{id:02}:00.000000Z"}


def ids(*caches):
    return sorted(c["id"] for c in superseded(caches))


class Limpeza(unittest.TestCase):
    def test_fica_o_mais_novo_de_cada_cache_do_rust(self):
        cli, app = "v0-rust-release-cli-x86_64-pc-windows-msvc-cli-Windows_NT-x64", "v0-rust-release-x86_64-pc-windows-msvc-desktop-Windows_NT-x64"
        # O 1 é de outro `Cargo.lock`, e o 2, de outra versão do Rust.
        self.assertEqual(ids(cache(3, f"{cli}-c8515d86-6e760106"), cache(1, f"{cli}-c8515d86-6fb3c57e"),
                             cache(2, f"{cli}-15d7adf4-6e760106"), cache(4, f"{app}-c8515d86-6e760106")), [1, 2])

    def test_fica_a_base_mais_nova_de_cada_linguagem_do_codeql(self):
        def base(id, language, sha):
            return cache(id, f"codeql-overlay-base-database-2-673738e94a8102ad-{language}-2.27.7-{sha * 40}-5291223287{id}-1")
        self.assertEqual(ids(base(1, "javascript", "a"), base(2, "javascript", "b"), base(3, "python", "a")), [1])

    def test_pr_pnpm_e_chave_desconhecida_ficam(self):
        rust = "v0-rust-tauri-tauri-Linux-x64-17d79387-"
        pnpm = "node-cache-Linux-x64-pnpm-"
        self.assertEqual(ids(cache(1, rust + "6fb3c57e", "refs/pull/350/merge"), cache(2, rust + "6e760106"),
                             cache(3, pnpm + "3" * 64), cache(4, pnpm + "e" * 64),
                             cache(5, "outro-1"), cache(6, "outro-2")), [])


if __name__ == "__main__":
    unittest.main()
