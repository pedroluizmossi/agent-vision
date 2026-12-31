"""Testes do SDK em Python: ``python3 crates/plugin-sdk/python/test_av_plugin_sdk.py``."""

import io
import json
import sys
import unittest

sys.dont_write_bytecode = True

import av_plugin_sdk as sdk  # noqa: E402


def initialize(protocol):
    """A resposta do ``initialize`` com este ``protocol``."""
    out = io.StringIO()
    sdk._answer(sdk.Plugin(), sdk.Context(out), 1, "initialize", {"api": 1, "protocol": protocol})
    return json.loads(out.getvalue())


class Initialize(unittest.TestCase):
    def test_protocol_nulo_nao_derruba_e_o_1_1_volta_como_veio(self):
        self.assertEqual(initialize(None).get("result"), {})
        offered = {"version": "1.1", "capabilities": []}
        self.assertEqual(initialize(offered).get("result"), {"protocol": offered})


if __name__ == "__main__":
    unittest.main()
