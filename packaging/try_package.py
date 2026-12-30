"""Opens a package as an assistant does, and asks the server in it for its tools and for a map.

    python3 packaging/try_package.py packages/codemozo-0.1.12-linux-x64.mcpb tests/worlds/harbor/cargo
"""

import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

package, repository = sys.argv[1:]
with tempfile.TemporaryDirectory() as folder:
    unpacked, code = Path(folder, "unpacked"), Path(folder, "my code")
    # `unzip` keeps the permission to run the program, which the zipfile module of Python does not.
    subprocess.run(["unzip", "-q", package, "-d", unpacked], check=True)
    shutil.copytree(repository, code / "repository")
    manifest = json.loads((unpacked / "manifest.json").read_text())
    config = manifest["server"]["mcp_config"]
    known = {"${__dirname}": str(unpacked), "${user_config.folder}": str(code)}

    def filled(text):
        for name, value in known.items():
            text = text.replace(name, value)
        return text

    calls = [
        ("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "try", "version": "1"}}),
        ("tools/list", {}),
        ("tools/call", {"name": "index", "arguments": {"folders": [str(code)]}}),
        ("tools/call", {"name": "status", "arguments": {}}),
    ]
    sent = "".join(json.dumps({"jsonrpc": "2.0", "id": n, "method": m, "params": p}) + "\n" for n, (m, p) in enumerate(calls))
    command = [filled(part) for part in [config["command"], *config["args"]]]
    # A desktop app may start the server in `/`.
    done = subprocess.run(command, input=sent, capture_output=True, text=True, cwd="/", timeout=120)
    replies = [json.loads(line)["result"] for line in done.stdout.splitlines()]
    if len(replies) != len(calls):
        sys.exit(f"the server answered {len(replies)} of {len(calls)} calls: {done.stderr}")
    version = replies[0]["serverInfo"]["version"]
    if version != manifest["version"]:
        sys.exit(f"the manifest says {manifest['version']} and the program {version}")
    if [tool["name"] for tool in replies[1]["tools"]] != [tool["name"] for tool in manifest["tools"]]:
        sys.exit("the manifest and the program name different tools")
    for reply in replies[2:]:
        if reply["isError"]:
            sys.exit(reply["content"][0]["text"])
    if not (code / "codemozo.db").is_file():
        sys.exit("there is no map in the chosen folder")
    print(f"{Path(package).name}: {len(manifest['tools'])} tools, and a map in the chosen folder")
