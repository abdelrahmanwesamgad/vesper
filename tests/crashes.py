# What the crash reports in a folder say, for GitHub's log: python3 tests/crashes.py <folder>
import json, pathlib, sys

for file in sorted(pathlib.Path(sys.argv[1]).rglob("*.ips")):
    try:
        head, _, body = file.read_text(errors="replace").partition("\n")
        report = json.loads(body)
        images = report["usedImages"]
        thread = report["threads"][report["faultingThread"]]
        print(f"crash {file.name}: {report['exception']} {report.get('asi', '')} thread {thread.get('name') or thread.get('queue') or report['faultingThread']}")
        for frame in thread["frames"][:25]:
            print(f"  {images[frame['imageIndex']].get('name', '?')} {frame.get('symbol', '')} +{frame.get('symbolLocation', frame['imageOffset'])} {frame.get('sourceFile', '')}:{frame.get('sourceLine', '')}")
    except (ValueError, KeyError, IndexError, TypeError) as e:
        print(f"crash {file.name}: cannot be read: {e!r}")
