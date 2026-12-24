# What the crash reports in a folder say, for GitHub's log: python3 tests/crashes.py <folder>
import functools, json, pathlib, subprocess, sys, tempfile

@functools.cache
def with_lines():
    """The same program once more, with its line numbers: the one that crashed has none."""
    here = pathlib.Path(__file__).resolve().parent.parent
    command = next(line for line in (here / "build.sh").read_text().splitlines() if line.startswith("swiftc ")).replace("$TRIAL ", "").split()
    command[-1] = tempfile.mkdtemp() + "/Vesper"
    subprocess.run([*command, "-g"], cwd=here, capture_output=True)
    return command[-1]

for file in sorted(pathlib.Path(sys.argv[1]).rglob("*.ips")):
    try:
        head, _, body = file.read_text(errors="replace").partition("\n")
        report = json.loads(body)
        images = report["usedImages"]
        thread = report["threads"][report["faultingThread"]]
        print(f"crash {file.name}: {report['exception']} {report.get('asi', '')} thread {thread.get('name') or thread.get('queue') or report['faultingThread']}")
        for frame in thread["frames"][:25]:
            print(f"  {images[frame['imageIndex']].get('name', '?')} {frame.get('symbol', '')} +{frame.get('symbolLocation', frame['imageOffset'])} {frame.get('sourceFile', '')}:{frame.get('sourceLine', '')}")
        ours = [(image["base"] + f["imageOffset"], image["base"]) for f in thread["frames"] for image in [images[f["imageIndex"]]] if image.get("name") == "Vesper"]
        if ours:
            debug = with_lines()
            for at, base in ours:
                print("  line:", subprocess.run(["atos", "-i", "-o", debug, "-l", hex(base), hex(at)], capture_output=True, text=True).stdout.strip().replace("\n", " < "))
            # the machine code before the place it came from
            code = subprocess.run(["otool", "-tV", debug], capture_output=True, text=True, errors="replace").stdout.splitlines()
            here = next((i for i, line in enumerate(code) if line.startswith("%016x" % (ours[0][0] - ours[0][1] + 0x100000000))), 0)
            print("\n".join("  " + line for line in code[max(0, here - 40):here + 1]))
    except (OSError, ValueError, KeyError, IndexError, TypeError) as e:
        print(f"crash {file.name}: cannot be read: {e!r}")
