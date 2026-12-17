"""Count public paths in the Rust 1.99.1 distribution's module indexes."""

import argparse
import hashlib
import re
from pathlib import Path

RELEASE = "1.99.1"
COMMIT = "58cf8f9c35b355199727627d07ae34a4e2846d67"
ROOTS = ("core", "alloc", "std")


def exports(html, module):
    page = html.joinpath(*module.split("::"), "index.html")
    source = page.read_text(encoding="utf-8")
    for table in re.findall(r'<dl class="item-table[^"]*">(.*?)</dl>', source, re.DOTALL):
        for row in re.findall(r"<dt(.*?)</dt>", table, re.DOTALL):
            link = re.search(r'<a class="(\w+)" href="[^"]+" title="\w+ ([\w:]+)"', row)
            if "::*;" in row:
                yield from exports(html, link[2])
                continue
            if re.search(r'class="(?:primitive|keyword|attribute)"', row):
                continue
            if link and link[1] == "mod":
                yield "module", link[2], False
                continue
            alias = re.search(r'id="reexport\.(\w+)(?:-\d+)?"', row)
            name = alias[1] if alias else link[2].split("::")[-1]
            kind = "variant" if "#variant." in row else "declaration"
            yield kind, name, "stab unstable" in row


def inventory(html, module, path):
    names = set()
    for kind, name, _ in exports(html, module):
        if kind == "module":
            child = path + "::" + name.split("::")[-1]
            if name == module:
                yield child, set()
            else:
                yield from inventory(html, name, child)
        elif kind == "declaration":
            names.add(name)
    yield path, names


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path, help="directory containing version_info.html")
    parser.add_argument("--paths", action="store_true", help="list every path instead of totals")
    args = parser.parse_args()
    version = (args.html / "version_info.html").read_text(encoding="utf-8")
    if f" {RELEASE}</span>" not in version or f"/commit/{COMMIT}" not in version:
        parser.error(f"expected Rust {RELEASE} at {COMMIT}")

    modules = {path: names for root in ROOTS for path, names in inventory(args.html, root, root)}

    if args.paths:
        for path, names in sorted(modules.items()):
            print("root" if path in ROOTS else "module", path)
            for name in sorted(names):
                print("declaration", f"{path}::{name}")
        return

    print(f"Rust {RELEASE} {COMMIT}")
    print("root modules declarations below_arch")
    arch_total = 0
    for root in ROOTS:
        paths = [p for p in modules if p.split("::")[0] == root]
        total = sum(len(modules[p]) for p in paths)
        arch = sum(len(modules[p]) for p in paths if p.startswith(root + "::arch::"))
        arch_total += arch
        print(root, len(paths) - 1, total, arch)
    print("total", len(modules) - len(ROOTS), sum(map(len, modules.values())), arch_total)

    for mode, crate, roots in [("standard", "std", "core std"), ("no_std", "core", "core")]:
        prelude = crate + "::prelude::rust_2024"
        entries = list(exports(args.html, prelude))
        names = {name for _, name, _ in entries}
        unmarked = {name for _, name, unstable in entries if not unstable}
        print(f"\n{mode} extern {roots}")
        print(prelude, len(names))
        print("unmarked", len(unmarked), *sorted(unmarked))
        print("experimental", len(names - unmarked), *sorted(names - unmarked))

    print("\nmodule declarations sha256")
    for path, names in sorted(modules.items()):
        data = "".join(f"{name}\n" for name in sorted(names))
        print(path, len(names), hashlib.sha256(data.encode()).hexdigest())


if __name__ == "__main__":
    main()
