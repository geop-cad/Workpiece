"""The Model Context Protocol server speaks the protocol (no part is built here).

    python3 hosts/python/tests/test_mcp.py
"""

import io
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))

from workpiece import mcp  # noqa: E402


def talk(*messages, folder=None):
    """What the server answers to `messages`, by id."""
    inp = io.BytesIO(b"".join(json.dumps(m).encode() + b"\n" for m in messages))
    out = io.BytesIO()
    stdout = sys.stdout
    try:
        mcp.Server(folder).serve(inp, out)
    finally:
        sys.stdout = stdout
    return {a.get("id"): a for a in (json.loads(line) for line in out.getvalue().splitlines())}


def ask(id, method, **params):
    return {"jsonrpc": "2.0", "id": id, "method": method, "params": params}


class Protocol(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.mkdtemp()

    def test_it_says_what_it_is_and_lists_its_tools(self):
        said = talk(ask(1, "initialize", protocolVersion="2025-06-18", capabilities={}),
                    {"jsonrpc": "2.0", "method": "notifications/initialized"},
                    ask(2, "tools/list"), ask(3, "ping"), folder=self.folder)
        self.assertEqual(said[1]["result"]["protocolVersion"], "2025-06-18")
        self.assertEqual(said[1]["result"]["serverInfo"]["name"], "workpiece")
        names = [t["name"] for t in said[2]["result"]["tools"]]
        self.assertEqual(names, ["help", "examples", "run", "look", "check", "export", "open", "files"])
        for tool in said[2]["result"]["tools"]:
            self.assertEqual(tool["inputSchema"]["type"], "object")
        self.assertEqual(said[3]["result"], {})
        self.assertEqual(len(said), 3)  # the notification has no answer

    def test_the_tools_listed_are_the_methods_that_run(self):
        import inspect
        listed = {t["name"]: t for t in mcp.Server(self.folder).tools_list()}
        methods = {n[len("tool_"):]: f for n, f in vars(mcp.Server).items() if n.startswith("tool_")}
        self.assertEqual(list(listed), list(methods))
        for name, method in methods.items():
            params = {p.name: p for p in inspect.signature(method).parameters.values() if p.name != "self"}
            schema = listed[name]["inputSchema"]
            self.assertEqual(list(schema["properties"]), list(params), name)
            self.assertEqual(schema["required"], [n for n, p in params.items() if p.default is p.empty], name)
            self.assertTrue(listed[name]["description"])
            for arg in schema["properties"].values():
                self.assertTrue(arg["description"])
                self.assertIn(arg["type"], ("string", "number", "integer", "boolean", "array", "object"))
        self.assertEqual(listed["look"]["inputSchema"]["properties"]["what"]["enum"], ["pictures", "sheets", "all"])

    def test_a_tool_that_says_nothing_of_an_argument_is_a_mistake(self):
        class Wrong(mcp.Server):
            def tool_spin(self, speed: float = 1.0) -> list:
                """Spins."""
        with self.assertRaises(TypeError):
            mcp._tool_specs(Wrong)

    def test_an_argument_a_tool_does_not_take_is_said(self):
        said = talk(ask(1, "tools/call", name="files", arguments={"folder": "x"}), folder=self.folder)
        self.assertTrue(said[1]["result"]["isError"])
        self.assertIn("has no argument folder", said[1]["result"]["content"][0]["text"])

    def test_a_revision_it_does_not_know_is_answered_with_its_newest(self):
        said = talk(ask(1, "initialize", protocolVersion="1999-01-01"), folder=self.folder)
        self.assertEqual(said[1]["result"]["protocolVersion"], mcp.PROTOCOLS[0])

    def test_help_is_the_readme_by_topic(self):
        said = talk(ask(1, "tools/call", name="help", arguments={}),
                    ask(2, "tools/call", name="help", arguments={"topic": "quick"}),
                    ask(3, "tools/call", name="help", arguments={"topic": "no such thing"}), folder=self.folder)
        self.assertIn("quick-reference", said[1]["result"]["content"][0]["text"])
        self.assertIn("Quick reference", said[2]["result"]["content"][0]["text"])
        self.assertTrue(said[3]["result"]["isError"])

    def test_what_is_wrong_is_said_not_thrown(self):
        said = talk(ask(1, "tools/call", name="look", arguments={"path": "nothing.wpc"}),
                    ask(2, "tools/call", name="look", arguments={}),
                    ask(3, "tools/call", name="polish", arguments={}),
                    ask(4, "nonsense/method"), folder=self.folder)
        self.assertTrue(said[1]["result"]["isError"])
        self.assertIn("needs path", said[2]["result"]["content"][0]["text"])
        self.assertEqual(said[3]["error"]["code"], -32602)
        self.assertEqual(said[4]["error"]["code"], -32601)

    def test_a_script_runs_in_the_work_folder(self):
        said = talk(ask(1, "tools/call", name="run", arguments={
            "code": "open('made.txt', 'w').write('x')\nprint('done')", "file": "try.py"}),
            ask(2, "tools/call", name="run", arguments={"code": "raise SystemExit(3)"}), folder=self.folder)
        text = said[1]["result"]["content"][0]["text"]
        self.assertIn("done", text)
        self.assertIn("made.txt", text)
        self.assertFalse(said[1]["result"]["isError"])
        self.assertTrue(os.path.isfile(os.path.join(self.folder, "made.txt")))
        self.assertTrue(said[2]["result"]["isError"])


if __name__ == "__main__":
    unittest.main()
