"""Writes the licenses of everything that is built into the program: licenses.py <target triple> <file>"""
import json, pathlib, subprocess, sys

here = pathlib.Path(__file__).parent
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", sys.argv[1]], cwd=here.parent))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
used, todo = set(), [meta["resolve"]["root"]]
while todo:
    id = todo.pop()
    if id not in used:
        used.add(id)
        todo += [d["pkg"] for d in nodes[id]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
more = (here / "more-licenses.txt").read_text(encoding="utf-8").strip()
texts = {}
for p in sorted((packages[i] for i in used - {meta["resolve"]["root"]}), key=lambda p: p["name"]):
    name = "%s %s (%s)" % (p["name"], p["version"], p["license"])
    files = [f for f in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))]
    for f in files:
        texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append(name)
    if not files and "\n%s\n" % p["name"] not in more:
        sys.exit(name + " brings no license text: add it to more-licenses.txt, " + str(p["repository"]))
line = "\n\n" + "=" * 100 + "\n"
out = "Vesper\n\n" + (here.parent.parent / "LICENSE").read_text(encoding="utf-8").strip()
out += line + "Vesper contains the work of others, under these licenses.\n\n" + more
for text, names in texts.items():
    out += line + "\n".join(dict.fromkeys(names)) + "\n\n" + text
pathlib.Path(sys.argv[2]).write_text(out + "\n", encoding="utf-8")
print(len(used) - 1, "libraries,", len(texts), "texts")
