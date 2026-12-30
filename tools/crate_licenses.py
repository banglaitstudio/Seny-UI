"""Collects the license texts of every Rust package inside Seny.exe.
Usage: python3 tools/crate_licenses.py <target> <out.txt>"""
import json, pathlib, subprocess, sys

target, out = sys.argv[1:]
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Only what is linked in: no build tools, no test helpers.
seen, todo = set(), [i for i, p in packages.items() if p["name"] == "seny"]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

texts, bare = {}, []
for p in sorted((packages[i] for i in seen), key=lambda p: p["name"]):
    if p["source"] is None:
        continue
    name = f'{p["name"]} {p["version"]}'
    folder = pathlib.Path(p["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"))]
    if not files:
        bare.append(f'{name}: {p["license"]}, {p["repository"] or ""}')
    for f in files:
        texts.setdefault(f.read_text(errors="replace").strip(), []).append(name)

with open(out, "w") as o:
    o.write("Seny UI contains these Rust packages. Thank you to everyone who wrote them.\n")
    for text, names in texts.items():
        o.write("\n" + "=" * 78 + "\n" + "\n".join(names) + "\n" + "=" * 78 + "\n\n" + text + "\n")
    if bare:
        o.write("\n" + "=" * 78 + "\nPackages that come without a license file\n" + "=" * 78 + "\n\n" + "\n".join(bare) + "\n")
print(len(seen) - 2, "packages,", len(texts), "texts,", len(bare), "without a file")
