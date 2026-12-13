"""Confere o empacotamento mesmo quando não há plugins oficiais."""
import runpy
import tarfile
import tempfile
import unittest
from pathlib import Path

script = runpy.run_path(str(Path(__file__).with_name("plugin-catalog.py")))
entry, sync_sdk = script["entry"], script["sync_sdk"]


class Catalogo(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "exemplo"
        self.output = Path(tmp.name) / "pacotes"
        self.folder.mkdir()
        (self.folder / "plugin.toml").write_text(
            'id="exemplo"\nname="Exemplo"\nversion="1.2.3"\napi=1\ncommand=["programa"]\n'
        )
        (self.folder / "programa").write_bytes(b"teste")
        (self.folder / "privado").write_bytes(b"ignorar")

    def pacote(self, nome):
        (self.folder / "package.toml").write_text(
            'category="teste"\nruntime="rust"\nlicense="MIT"\n'
            f'files=["plugin.toml","{nome}"]\nexecutables=["{nome}"]\n'
        )
        return entry(self.folder, self.output)

    def test_so_inclui_arquivos_listados_e_gera_bytes_identicos(self):
        meta = self.pacote("programa")
        arquivo = self.output / "av-plugin-exemplo-1.2.3.tar.gz"
        original = arquivo.read_bytes()
        with tarfile.open(arquivo) as pacote:
            self.assertEqual(pacote.getnames(), ["exemplo/plugin.toml", "exemplo/programa"])
            self.assertEqual(pacote.getmember("exemplo/programa").mode, 0o755)
        self.assertEqual(meta, self.pacote("programa"))
        self.assertEqual(original, arquivo.read_bytes())

    def test_recusa_links_ocultos_dados_e_travessia(self):
        (self.folder / "atalho").symlink_to("privado")
        for nome in ("atalho", ".env", "data/banco", "../privado"):
            with self.subTest(nome=nome), self.assertRaisesRegex(ValueError, "link proibido|caminho inválido"):
                self.pacote(nome)
        self.assertFalse(self.output.exists())

    def test_iguala_a_copia_do_sdk_e_so_confere_com_check(self):
        sdk = self.folder.parent / "sdk"
        (sdk / "ts").mkdir(parents=True)
        (sdk / "ts" / "av-plugin-sdk.ts").write_text("novo")
        copia = self.folder / "av-plugin-sdk.ts"
        copia.write_text("antigo")
        self.assertEqual(sync_sdk(self.folder, True, sdk), ["plugins/exemplo/av-plugin-sdk.ts"])
        self.assertEqual(copia.read_text(), "antigo")
        self.assertEqual(sync_sdk(self.folder, False, sdk), ["plugins/exemplo/av-plugin-sdk.ts"])
        self.assertEqual(copia.read_text(), "novo")
        self.assertEqual(sync_sdk(self.folder, True, sdk), [])
        # Plugin sem cópia (o Python, aqui) não ganha uma.
        self.assertFalse((self.folder / "av_plugin_sdk.py").exists())


if __name__ == "__main__":
    unittest.main()
