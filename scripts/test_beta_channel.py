"""Testes do canal beta: a versão, o que o canal oferece, o que é apagado e o manifesto. Nada aqui fala com o GitHub."""
import base64
import contextlib
import io
import json
import os
import re
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
channel = runpy.run_path(str(ROOT / "scripts/beta-channel.py"))
next_version, newest, outdated, sync = (channel[n] for n in ("next_version", "newest", "outdated", "sync"))
MANIFEST = str(ROOT / "scripts/update-manifest.py")


def release(tag, draft=False, prerelease=None):
    return {"id": abs(hash(tag)), "tag_name": tag, "draft": draft, "prerelease": "-" in tag or tag == "beta" if prerelease is None else prerelease}


def betas(*runs, base="0.34.2"):
    return [release(f"v{base}-beta.{n}") for n in runs]


class Versao(unittest.TestCase):
    def test_publicada_usa_o_patch_seguinte_e_a_nova_usa_ela_mesma(self):
        published = [release("v0.34.1"), release("v0.9.0"), *betas(3), release("beta")]
        self.assertEqual(next_version("0.34.1", 7, published), "0.34.2-beta.7")
        self.assertEqual(next_version("0.35.0", 7, published), "0.35.0-beta.7")
        self.assertEqual(next_version("0.35.0", 7, [*published, release("v0.35.0", draft=True)]), "0.35.0-beta.7")

    def test_codigo_atrasado_nao_gera_beta_menor_que_a_estavel(self):
        for code in ("0.34.0", "0.34.5", "0.35.0"):
            self.assertEqual(next_version(code, 7, [release("v0.35.0"), release("v0.34.0")]), "0.35.1-beta.7")

    def test_recusa_versao_com_sufixo(self):
        for code in ("0.34.1-beta.1", "0.34", "x"):
            with self.subTest(code=code), self.assertRaises(ValueError):
                next_version(code, 1, [])


class Canal(unittest.TestCase):
    def test_oferece_a_maior_e_a_estavel_vence_os_betas_dela(self):
        self.assertEqual(newest([release("v0.34.1"), *betas(9, 10), release("beta")]), "v0.34.2-beta.10")
        self.assertEqual(newest([release("v0.34.2"), *betas(9, 10)]), "v0.34.2")
        self.assertEqual(newest([release("v0.34.1"), *betas(9), release("v0.34.2-beta.10", draft=True), release("v0.35.0", draft=True)]),
                         "v0.34.2-beta.9")
        self.assertIsNone(newest([release("beta"), release("v1")]))

    def test_apaga_so_betas_alem_dos_cinco_ultimos(self):
        others = [release("v0.34.1"), release("beta"), release("v0.34.2-beta.1", prerelease=False), release("v0.34.2-beta.01"),
                  release("v0.34.2-rc.1"), release("xv0.34.2-beta.1"), release("v0.34.2-beta.1-x"), release("v0.34.2")]
        gone = lambda runs, offered: [r["tag_name"] for r in outdated([*others, *betas(*runs)], offered)]
        self.assertEqual(gone(range(2, 7), "v0.34.2"), [])
        self.assertEqual(gone([2, 9, 10, 11, 100, 3, 12], "v0.34.2"), ["v0.34.2-beta.3", "v0.34.2-beta.2"])

    def test_o_beta_oferecido_e_o_rascunho_em_andamento_ficam(self):
        high = release("v0.35.0-beta.1")
        drafts = [release("v0.34.2-beta.2", draft=True), release("v0.34.2-beta.20", draft=True)]
        self.assertEqual([r["tag_name"] for r in outdated([high, *drafts, *betas(3, 4, 5, 6, 7)], "v0.35.0-beta.1")], ["v0.34.2-beta.2"])


class GitHub:
    """O `gh` de mentira: guarda as releases e o que foi pedido."""

    def __init__(self, releases, late=0):
        self.releases, self.late, self.calls, self.offered = releases, late, [], None

    def __call__(self, *args):
        self.calls.append(args)
        if args[:2] == ("release", "download"):
            folder = Path(args[args.index("--dir") + 1])
            (folder / "latest.json").write_text(json.dumps({"version": args[2][1:]}))
        elif args[0] == "release":
            manifest = next(a for a in args if a.endswith("latest.json"))
            self.offered = json.loads(Path(manifest).read_text())["version"]
        elif "--slurp" in args:
            self.late -= 1
            return json.dumps([self.releases[1:] if self.late >= 0 else self.releases])
        elif "matching-refs" in args[1]:
            tag = args[1].rsplit("/", 1)[1]
            # A busca do GitHub é por prefixo: `beta.1` também traz `beta.10`.
            return json.dumps([{"ref": f"refs/tags/{tag}"}, {"ref": f"refs/tags/{tag}0"}])
        return ""

    def deleted(self):
        return [c[-1].split("}/", 1)[1].removeprefix("{repo}/") for c in self.calls if "DELETE" in c]


def run(gh, expect, create):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        sync(gh, expect, create, wait=0)
    return out.getvalue()


class Sincronia(unittest.TestCase):
    def test_primeiro_beta_cria_o_canal_sem_marcar_como_mais_recente(self):
        gh = GitHub([*betas(1), release("v0.34.1")], late=2)
        run(gh, "v0.34.2-beta.1", True)
        create = next(c for c in gh.calls if c[:2] == ("release", "create"))
        self.assertEqual(create[2], "beta")
        self.assertTrue({"--prerelease", "--latest=false"} <= set(create))
        self.assertEqual(gh.offered, "0.34.2-beta.1")

    def test_execucao_atrasada_nao_volta_o_canal(self):
        gh = GitHub([*betas(8, 7), release("beta"), release("v0.34.1")])
        self.assertIn("::warning::", run(gh, "v0.34.2-beta.7", True))
        self.assertEqual(gh.offered, "0.34.2-beta.8")

    def test_estavel_atualiza_o_canal_que_existe_e_nao_cria_nem_apaga(self):
        published = [release("v0.34.2"), *betas(*range(1, 9))]
        gh = GitHub(published)
        run(gh, "v0.34.2", False)
        self.assertEqual(len(gh.calls), 1)
        gh = GitHub([*published, release("beta")])
        run(gh, "v0.34.2", False)
        self.assertEqual((gh.offered, gh.deleted()), ("0.34.2", []))

    def test_apaga_a_tag_exata_e_depois_a_release(self):
        releases = [*betas(6, 5, 4, 3, 2, 1), release("beta"), release("v0.34.1")]
        gh = GitHub(releases)
        run(gh, "v0.34.2-beta.6", True)
        self.assertEqual([d.split("/", 1)[1] for d in gh.deleted()], ["refs/tags/v0.34.2-beta.1", str(releases[5]["id"])])

    def test_release_que_nao_aparece_e_tag_estranha_falham(self):
        for expect in ("v0.34.2-beta.9", "beta", "v0.34.2-rc.1"):
            with self.subTest(expect=expect), self.assertRaises(ValueError):
                run(GitHub([*betas(1), release("beta")]), expect, True)


class Manifesto(unittest.TestCase):
    def build(self, version, names):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            for name in names:
                (folder / name).write_text("x")
                comment = f"untrusted comment: x\nsig\ntrusted comment: timestamp:1\tfile:{name}\tversion:{version}\nsig\n"
                (folder / f"{name}.sig").write_text(base64.b64encode(comment.encode()).decode())
            with mock.patch.object(sys, "argv", [MANIFEST, version, tmp]):
                runpy.run_path(MANIFEST, run_name="__main__")
            return json.loads((folder / "latest.json").read_text())

    def names(self, version):
        return runpy.run_path(MANIFEST)["packages"](version)

    def test_beta_leva_o_appimage_o_setup_e_a_cli_dos_dois_sistemas(self):
        version = "0.34.2-beta.7"
        names = self.names(version)
        manifest = self.build(version, names.values())
        self.assertEqual(manifest["version"], version)
        self.assertEqual(set(manifest["platforms"]), {"linux-x86_64-appimage", "windows-x86_64-nsis", "cli-linux-x86_64", "cli-windows-x86_64"})
        self.assertTrue(manifest["platforms"]["linux-x86_64-appimage"]["url"].endswith(
            "/v0.34.2-beta.7/agent-vision_0.34.2-beta.7_amd64.AppImage"))
        # O `beta.yml` confere os mesmos arquivos antes de assinar.
        listed = subprocess.run(["bash", "-c", 'printf "%s\n" ' + self.published()], env={**os.environ, "VERSION": version},
                                stdout=subprocess.PIPE, text=True, check=True).stdout.split()
        self.assertEqual({name for name in listed if not name.endswith(".sha256")}, set(names.values()))

    def published(self):
        text = (ROOT / ".github/workflows/beta.yml").read_text(encoding="utf-8")
        return re.search(r"for file in (.+?); do", text, re.S)[1]

    def test_estavel_continua_exigindo_os_sete(self):
        names = list(self.names("0.34.2").values())
        self.assertEqual(len(self.build("0.34.2", names)["platforms"]), 7)
        with self.assertRaises(SystemExit):
            self.build("0.34.2", names[:-1])
        for version in ("0.34.2-rc.1", "0.34.2-beta", "0.34.2-beta.0", "../0.34.2"):
            with self.subTest(version=version), self.assertRaises(SystemExit):
                self.names(version)


class Workflows(unittest.TestCase):
    read = staticmethod(lambda name: (ROOT / ".github/workflows" / name).read_text())

    def test_tag_de_beta_nao_dispara_a_release(self):
        pattern = re.search(r'^    tags: \["(.+)"\]$', self.read("release.yml"), re.M)[1]
        # Nos filtros do GitHub, `.` é literal, e `[0-9]` e `+` valem como numa expressão regular.
        tag = re.compile(pattern.replace(".", r"\."), re.ASCII)
        self.assertTrue(tag.fullmatch("v0.34.2") and tag.fullmatch("v10.0.12"))
        for other in ("v0.34.2-beta.7", "beta", "v0.34.2-rc.1"):
            self.assertIsNone(tag.fullmatch(other), other)

    def test_o_beta_aproveita_o_cache_da_release(self):
        """A chave do rust-cache leva o nome do job, a entrada `key` e as variáveis `CARGO*` e `RUST*` do ambiente."""
        def cached(text):
            jobs = dict(re.findall(r"^  (\w+):\n((?:(?:    .*)?\n)+)", text.split("\njobs:\n")[1], re.M))
            keys = {job: re.search(r"^          key: (.+)$", body, re.M) for job, body in jobs.items()}
            targets = {job: set(re.findall(r"^ +target: (\S+)$", body, re.M)) for job, body in jobs.items()}
            return {job: (key[1], targets[job]) for job, key in keys.items() if key}
        env = lambda text: re.search(r"^env:\n((?:  .+\n)+)", text, re.M)[1]
        cargo = lambda text: sorted(line for line in env(text).splitlines() if re.match(r"  (CARGO|RUST|CC|CXX|CMAKE)", line))
        stable, beta = self.read("release.yml"), self.read("beta.yml")
        self.assertEqual(set(cached(beta)), {"desktop", "cli"})
        self.assertEqual(cached(beta), cached(stable))
        self.assertEqual(cargo(beta), cargo(stable))


if __name__ == "__main__":
    unittest.main()
