"""python3 -m unittest discover -s packaging"""

import hashlib
import io
import json
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).parent
VERSION = "1.2.3"
MAC = ["aarch64-apple-darwin", "x86_64-apple-darwin"]
LINUX = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]
WINDOWS = "x86_64-pc-windows-msvc"
PACKAGES = {
    "codemozo-1.2.3-darwin-arm64.mcpb": ("darwin", MAC[0]),
    "codemozo-1.2.3-darwin-x64.mcpb": ("darwin", MAC[1]),
    "codemozo-1.2.3-linux-x64.mcpb": ("linux", LINUX[0]),
    "codemozo-1.2.3-linux-arm64.mcpb": ("linux", LINUX[1]),
    "codemozo-1.2.3-win32-x64.mcpb": ("win32", WINDOWS),
}


class Pack(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.archives = Path(self.folder.name, "archives")
        self.out = Path(self.folder.name, "out")
        self.archives.mkdir()
        for target in MAC + LINUX:
            name = f"codemozo-{VERSION}-{target}"
            with tarfile.open(self.archives / f"{name}.tar.gz", "w:gz") as tar:
                for file, text in self.files("codemozo", target).items():
                    info = tarfile.TarInfo(f"{name}/{file}")
                    info.size = len(text)
                    tar.addfile(info, io.BytesIO(text))
        name = f"codemozo-{VERSION}-{WINDOWS}"
        with zipfile.ZipFile(self.archives / f"{name}.zip", "w") as z:
            for file, text in self.files("codemozo.exe", WINDOWS).items():
                z.writestr(f"{name}/{file}", text)
        self.tools = Path(self.folder.name, "tools.json")
        tools = [{"name": f"tool{n}", "description": f"Does {n}", "inputSchema": {}} for n in range(13)]
        self.tools.write_text(json.dumps({"jsonrpc": "2.0", "id": 2, "result": {"tools": tools}}))

    def files(self, program, target):
        return {program: f"the program for {target}".encode(), "LICENSE": b"license", "NOTICE": b"notice", "README.md": b"readme"}

    def pack(self):
        args = ["--version", VERSION, "--archives", self.archives, "--tools", self.tools, "--out", self.out]
        return subprocess.run([sys.executable, HERE / "pack.py", *args], capture_output=True, text=True)

    def packed(self):
        done = self.pack()
        self.assertEqual(done.returncode, 0, done.stderr)

    def test_each_system_gets_its_package(self):
        self.packed()
        self.assertEqual({p.name for p in self.out.glob("*.mcpb")}, set(PACKAGES))
        for name, (platform, target) in PACKAGES.items():
            program = "server/codemozo.exe" if platform == "win32" else "server/codemozo"
            with zipfile.ZipFile(self.out / name) as z:
                self.assertEqual(sorted(z.namelist()), sorted(["manifest.json", "icon.png", "LICENSE", "NOTICE", program]))
                self.assertEqual(z.read(program), f"the program for {target}".encode())
                # Without this, macOS and Linux cannot start the program after unpacking.
                self.assertEqual(z.getinfo(program).external_attr >> 16 & 0o777, 0o755)
                self.assertEqual(z.getinfo("LICENSE").external_attr >> 16 & 0o777, 0o644)
                manifest = json.loads(z.read("manifest.json"))
            self.assertEqual(manifest["compatibility"]["platforms"], [platform])
            self.assertEqual(manifest["version"], VERSION)
            self.assertEqual(manifest["server"]["entry_point"], program)
            config = manifest["server"]["mcp_config"]
            self.assertEqual(config["command"], "${__dirname}/" + program)
            self.assertEqual(config["args"], ["mcp", "--map", "${user_config.folder}/codemozo.db"])
            self.assertTrue(manifest["user_config"]["folder"]["required"])
            self.assertEqual(manifest["tools"][12], {"name": "tool12", "description": "Does 12"})
            self.assertEqual(len(manifest["tools"]), 13)

    def test_the_same_files_give_the_same_package(self):
        self.packed()
        first = {p.name: p.read_bytes() for p in self.out.iterdir()}
        self.packed()
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, first)

    def test_a_missing_archive_makes_no_package(self):
        (self.archives / f"codemozo-{VERSION}-{WINDOWS}.zip").unlink()
        done = self.pack()
        self.assertNotEqual(done.returncode, 0)
        self.assertIn(f"codemozo-{VERSION}-{WINDOWS}.zip", done.stderr)
        self.assertFalse(self.out.exists() and list(self.out.iterdir()))

    def test_no_tools_makes_no_package(self):
        self.tools.write_text(json.dumps({"result": {"tools": []}}))
        self.assertNotEqual(self.pack().returncode, 0)
        self.assertFalse(self.out.exists() and list(self.out.iterdir()))

    def test_server_json_names_every_package(self):
        self.packed()
        server = json.loads((self.out / "server.json").read_text())
        self.assertEqual(server["$schema"], "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json")
        self.assertEqual((server["name"], server["title"], server["version"]), ("ai.codemozo/codemozo", "CodeMozo", VERSION))
        # The registry refuses a longer one.
        self.assertLessEqual(len(server["description"]), 100)
        self.assertEqual(server["repository"], {"url": "https://github.com/attentions-ai/CodeMozo", "source": "github"})
        self.assertEqual(server["websiteUrl"], "https://codemozo.ai")
        address = f"https://github.com/attentions-ai/CodeMozo/releases/download/v{VERSION}/"
        self.assertEqual([p["identifier"] for p in server["packages"]], [address + name for name in PACKAGES])
        for package, name in zip(server["packages"], PACKAGES):
            self.assertEqual((package["registryType"], package["version"]), ("mcpb", VERSION))
            self.assertEqual(package["transport"], {"type": "stdio"})
            self.assertEqual(package["fileSha256"], hashlib.sha256((self.out / name).read_bytes()).hexdigest())

    def test_the_icon_is_a_square_png(self):
        icon = (HERE / "icon.png").read_bytes()
        self.assertEqual(icon[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual((int.from_bytes(icon[16:20]), int.from_bytes(icon[20:24])), (512, 512))


if __name__ == "__main__":
    unittest.main()
