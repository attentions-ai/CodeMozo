"""Makes the .mcpb package of each system from the archives of a release, and server.json for the MCP Registry.

An .mcpb is a zip with the program and a manifest, which Claude Desktop and others open to set up the
server. The registry lists the packages by address and checksum. Nothing here goes on the network.

    python3 packaging/pack.py --version 0.1.12 --archives archives --tools tools.json --out packages

`tools.json` is what the program itself answers to `tools/list`, so the manifest cannot name other tools.
"""

import argparse
import hashlib
import json
import sys
import tarfile
import zipfile
from pathlib import Path

HERE = Path(__file__).parent
REPOSITORY = "https://github.com/attentions-ai/CodeMozo"
WEBSITE = "https://codemozo.ai"
# The registry takes at most 100 characters.
DESCRIPTION = "Find what breaks across repositories before you change code. Local and offline."
# The target of the archive, and the system and chip as a package names them
SYSTEMS = [
    ("aarch64-apple-darwin", "darwin", "arm64"),
    ("x86_64-apple-darwin", "darwin", "x64"),
    ("x86_64-unknown-linux-gnu", "linux", "x64"),
    ("aarch64-unknown-linux-gnu", "linux", "arm64"),
    ("x86_64-pc-windows-msvc", "win32", "x64"),
]


def contents(archives, version, target):
    """The program and the licence files in the archive of one target"""
    windows = "windows" in target
    name = f"codemozo-{version}-{target}"
    program = "codemozo.exe" if windows else "codemozo"
    wanted = [program, "LICENSE", "NOTICE"]
    if windows:
        with zipfile.ZipFile(archives / f"{name}.zip") as z:
            found = [z.read(f"{name}/{file}") for file in wanted]
    else:
        with tarfile.open(archives / f"{name}.tar.gz") as tar:
            found = [tar.extractfile(f"{name}/{file}").read() for file in wanted]
    return dict(zip(wanted, found))


def manifest(version, platform, program, tools):
    return {
        "manifest_version": "0.3",
        "name": "codemozo",
        "display_name": "CodeMozo",
        "version": version,
        "description": DESCRIPTION,
        "author": {"name": "Attentions Ai Labs", "url": WEBSITE},
        "repository": {"type": "git", "url": REPOSITORY},
        "homepage": WEBSITE,
        "license": "Apache-2.0",
        "icon": "icon.png",
        "server": {
            "type": "binary",
            "entry_point": program,
            "mcp_config": {
                "command": "${__dirname}/" + program,
                # A desktop app starts the server in a folder where it may not write, so the user names one.
                "args": ["mcp", "--map", "${user_config.folder}/codemozo.db"],
            },
        },
        "user_config": {
            "folder": {
                "type": "directory",
                "title": "Folder with your code",
                "description": "A repository, or a folder of repositories. CodeMozo keeps its map, codemozo.db, in it",
                "required": True,
            }
        },
        "compatibility": {"platforms": [platform]},
        "tools": tools,
    }


def add(package, name, data, mode=0o644):
    # A fixed time, so that the same files always give the same checksum
    info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
    info.create_system = 3
    info.external_attr = (0o100000 | mode) << 16
    package.writestr(info, data, zipfile.ZIP_DEFLATED)


def server_json(version, packages):
    return {
        "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
        "name": "ai.codemozo/codemozo",
        "title": "CodeMozo",
        "description": DESCRIPTION,
        "version": version,
        "websiteUrl": WEBSITE,
        "repository": {"url": REPOSITORY, "source": "github"},
        "packages": [
            {
                "registryType": "mcpb",
                "identifier": f"{REPOSITORY}/releases/download/v{version}/{path.name}",
                "version": version,
                "fileSha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                "transport": {"type": "stdio"},
            }
            for path in packages
        ],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", required=True)
    for name in ("--archives", "--tools", "--out"):
        parser.add_argument(name, required=True, type=Path)
    args = parser.parse_args()
    listed = json.loads(args.tools.read_text())["result"]["tools"]
    tools = [{"name": tool["name"], "description": tool["description"]} for tool in listed]
    if not tools:
        sys.exit(f"{args.tools} names no tools")
    # Everything is read before anything is written, so a missing archive leaves no half of a release.
    read = [contents(args.archives, args.version, target) for target, _, _ in SYSTEMS]
    icon = (HERE / "icon.png").read_bytes()
    args.out.mkdir(parents=True, exist_ok=True)
    packages = []
    for files, (_, platform, chip) in zip(read, SYSTEMS):
        path = args.out / f"codemozo-{args.version}-{platform}-{chip}.mcpb"
        with zipfile.ZipFile(path, "w") as package:
            program = next(name for name in files if name.startswith("codemozo"))
            described = manifest(args.version, platform, f"server/{program}", tools)
            add(package, "manifest.json", json.dumps(described, indent=2) + "\n")
            add(package, "icon.png", icon)
            for name, data in files.items():
                add(package, f"server/{name}" if name == program else name, data, 0o755 if name == program else 0o644)
        packages.append(path)
    (args.out / "server.json").write_text(json.dumps(server_json(args.version, packages), indent=2) + "\n")
    for path in packages:
        print(path)


if __name__ == "__main__":
    main()
