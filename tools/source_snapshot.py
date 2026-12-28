"""Export the maintained SISR sources, without a local build or user state."""
from argparse import ArgumentParser
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile
import os

ROOT = Path(__file__).resolve().parents[1]
FILES = """
.gitattributes .gitignore .gitmodules Cargo.toml Cargo.lock LICENSE
README.md README.zh-CN.md build-rust.ps1 build.cmd build.ps1 build.rs
resources.rc verify-release.ps1 upstream/go.work GIH/tools/bootstrap.ps1
src/i18n/en-US.json
""".split()
TREES = """
src docs tools relay GIH Switcher installer uninstaller assets
Licenses templates examples
""".split()
SKIP = {"bin", "obj", "out", "build", "target", "__pycache__", ".git"}
EXTENSIONS = set("""
.rs .js .go .mod .work .inc .tmpl .py .mjs .cs .csproj .cpp .c .h
.inf .manifest .rc .ps1 .md .txt .vdf .ico .png
""".split())


def sources():
    # Only the embedded dictionary belongs in source. Never sweep local user JSON.
    for name in FILES:
        path = ROOT / name
        if path.is_symlink():
            raise ValueError(path)
        yield path
    # Standalone workspaces keep Packaging beside Source. Never read outside ROOT.
    for path in ("Packaging/Build.cmd", "Packaging/Package.ps1", "Packaging/Repack.cmd",
                 "vendor/gamepad-hidhide/LICENSE", "vendor/gamepad-hidhide/NOTICE",
                 "vendor/gamepad-hidhide/README.md"):
        source = ROOT / path
        if source.is_symlink():
            raise ValueError(source)
        if source.is_file():
            yield source
    for tree in TREES:
        for folder, dirs, names in os.walk(ROOT / tree):
            base = Path(folder)
            dirs[:] = sorted(d for d in dirs if d not in SKIP
                             and not (tree == "GIH" and d == "tools")
                             and not (base / d).is_symlink()
                             and (base / d).resolve().is_relative_to(ROOT))
            for name in sorted(names):
                path = base / name
                if path.suffix.lower() in EXTENSIONS and not path.is_symlink():
                    yield path


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("zip", type=Path)
    target = parser.parse_args().zip
    if target.suffix.lower() != ".zip":
        parser.error("Choose a new .zip file")
    paths = sorted(sources())
    for path in paths:
        if not path.is_file() or not path.resolve().is_relative_to(ROOT):
            raise ValueError(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(target, "x", compression=ZIP_DEFLATED) as archive:
        for path in paths:
            archive.write(path, path.relative_to(ROOT).as_posix())
    with ZipFile(target) as archive:
        if archive.testzip() is not None or len(archive.namelist()) != len(paths):
            raise ValueError("Bad archive")
    print(f"{len(paths)} files")


if __name__ == "__main__":
    main()
