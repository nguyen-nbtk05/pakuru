#!/usr/bin/env python3
"""Updates Scoop and Homebrew manifests from a release tag and checksums.sha256."""

import argparse
import json
import pathlib
import tempfile

TARGETS = {
    "win_x64": ("x86_64-pc-windows-msvc", "zip"),
    "win_arm64": ("aarch64-pc-windows-msvc", "zip"),
    "mac_arm64": ("aarch64-apple-darwin", "tar.gz"),
    "mac_x64": ("x86_64-apple-darwin", "tar.gz"),
    "linux_arm64": ("aarch64-unknown-linux-gnu", "tar.gz"),
    "linux_x64": ("x86_64-unknown-linux-gnu", "tar.gz"),
}


def parse_checksums(raw: str) -> dict[str, str]:
    mapping: dict[str, str] = {}
    for line in raw.splitlines():
        parts = line.strip().split()
        if len(parts) >= 2:
            digest = parts[0].lower()
            filename = pathlib.Path(parts[1]).name
            mapping[filename] = digest
    return mapping


def render_formula(tag: str, hashes: dict[str, str]) -> str:
    version = tag.lstrip("v")
    base = f"https://github.com/nguyen-nbtk05/pakuru/releases/download/{tag}"

    def asset_block(key: str, indent: str) -> str:
        triple, ext = TARGETS[key]
        filename = f"pakuru-{tag}-{triple}.{ext}"
        digest = hashes[filename]
        return (
            f'{indent}url "{base}/{filename}"\n'
            f'{indent}sha256 "{digest}"'
        )

    return "\n".join(
        [
            "class Pakuru < Formula",
            '  desc "Terminal video & audio downloader built on yt-dlp"',
            '  homepage "https://github.com/nguyen-nbtk05/pakuru"',
            f'  version "{version}"',
            '  license "MIT"',
            "",
            "  on_macos do",
            "    on_arm do",
            asset_block("mac_arm64", "      "),
            "    end",
            "    on_intel do",
            asset_block("mac_x64", "      "),
            "    end",
            "  end",
            "",
            "  on_linux do",
            "    on_arm do",
            asset_block("linux_arm64", "      "),
            "    end",
            "    on_intel do",
            asset_block("linux_x64", "      "),
            "    end",
            "  end",
            "",
            "  def install",
            '    bin.install "pakuru"',
            "  end",
            "",
            "  test do",
            '    assert_match version.to_s, shell_output("#{bin}/pakuru --version")',
            "  end",
            "end",
            "",
        ]
    )


def update_scoop(scoop_path: pathlib.Path, tag: str, hashes: dict[str, str]) -> None:
    data = json.loads(scoop_path.read_text(encoding="utf-8"))
    version = tag.lstrip("v")
    base = f"https://github.com/nguyen-nbtk05/pakuru/releases/download/{tag}"
    data["version"] = version

    win64 = f"pakuru-{tag}-{TARGETS['win_x64'][0]}.zip"
    win_arm = f"pakuru-{tag}-{TARGETS['win_arm64'][0]}.zip"
    data["architecture"]["64bit"]["url"] = f"{base}/{win64}"
    data["architecture"]["64bit"]["hash"] = hashes[win64]
    data["architecture"]["arm64"]["url"] = f"{base}/{win_arm}"
    data["architecture"]["arm64"]["hash"] = hashes[win_arm]
    scoop_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def run_update(
    tag: str,
    checksums_path: pathlib.Path,
    scoop_path: pathlib.Path,
    formula_path: pathlib.Path,
) -> None:
    hashes = parse_checksums(checksums_path.read_text(encoding="utf-8"))
    for triple, ext in TARGETS.values():
        name = f"pakuru-{tag}-{triple}.{ext}"
        if name not in hashes:
            raise SystemExit(f"Missing checksum for {name}")
    update_scoop(scoop_path, tag, hashes)
    formula_path.write_text(render_formula(tag, hashes), encoding="utf-8")


def self_test(scoop_template: pathlib.Path) -> None:
    tag = "v0.3.0"
    sample_lines = []
    for i, (triple, ext) in enumerate(TARGETS.values()):
        digest = f"{i}" * 64
        sample_lines.append(f"{digest}  pakuru-{tag}-{triple}.{ext}")
    with tempfile.TemporaryDirectory() as tmp:
        tmp_dir = pathlib.Path(tmp)
        ck = tmp_dir / "checksums.sha256"
        sc = tmp_dir / "pakuru.json"
        rb = tmp_dir / "pakuru.rb"
        ck.write_text("\n".join(sample_lines) + "\n", encoding="utf-8")
        sc.write_text(scoop_template.read_text(encoding="utf-8"), encoding="utf-8")
        run_update(tag, ck, sc, rb)
        loaded = json.loads(sc.read_text(encoding="utf-8"))
        assert loaded["version"] == "0.3.0"
        assert loaded["architecture"]["64bit"]["hash"] == "0" * 64
        assert "pakuru-v0.3.0-aarch64-apple-darwin.tar.gz" in rb.read_text(encoding="utf-8")
    print("update_manifests.py self-test OK")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tag")
    parser.add_argument("--checksums", type=pathlib.Path)
    parser.add_argument("--scoop", type=pathlib.Path, default=pathlib.Path("bucket/pakuru.json"))
    parser.add_argument("--formula", type=pathlib.Path, default=pathlib.Path("Formula/pakuru.rb"))
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()

    if args.self_test:
        self_test(args.scoop)
        return
    if not args.tag or not args.checksums:
        raise SystemExit("--tag and --checksums are required unless --self-test is set")
    run_update(args.tag, args.checksums, args.scoop, args.formula)


if __name__ == "__main__":
    main()
