"""Compare the native formatter with the pinned rustfmt on crates.io packages.

Usage: formatter.py plan SELECTION | worker JOB | report | local SELECTION
SELECTION is `all`, `top:N`, or a comma list of NAME or NAME@VERSION.

Each file that `cargo fmt` formats in a package gets both style editions with default settings.
`cargo xtask compare-fmt` judges each one: exact, a correction, a layout that rustfmt accepts, a layout that rustfmt
edits, or a safety failure (declined, unstable, or a changed tree or macro token). A safety failure fails the report.
"""
import concurrent.futures
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PIN = tomllib.loads((ROOT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]["channel"]
INDEX = "https://index.crates.io/"
AGENT = "rsc-formatter-comparison (https://github.com/rebasedinc/rsc)"
MAX_JOBS = 256
CRATES_PER_JOB = 200
# Rows of one comparison run. The comparison has a budget of 570 seconds for each run.
CHUNK = 400
# The comparison reads each file with a limit of 8 MiB.
FILE_LIMIT = 8 << 20
CRATE_LIMIT = 256 << 20
SAFETY = ("declined", "unstable", "structure")
# Captures that one job keeps for review.
KEPT = 400


def fetch(url, limit=CRATE_LIMIT):
    """Read a URL with three attempts. Each attempt has a 60-second timeout."""
    for attempt in range(3):
        try:
            request = urllib.request.Request(url, headers={"User-Agent": AGENT})
            with urllib.request.urlopen(request, timeout=60) as response:
                body = response.read(limit + 1)
            if len(body) > limit:
                raise ValueError(f"{url} exceeds {limit} bytes")
            return body
        except (OSError, ValueError):
            if attempt == 2:
                raise
            time.sleep(2 ** attempt)
    raise AssertionError("unreachable")


def index_path(name):
    name = name.lower()
    if len(name) <= 2:
        return f"{len(name)}/{name}"
    if len(name) == 3:
        return f"3/{name[0]}/{name}"
    return f"{name[:2]}/{name[2:4]}/{name}"


def stable_key(version):
    """The order of a stable SemVer version. A pre-release has no key."""
    core = version.split("+", 1)[0]
    if "-" in core:
        return None
    parts = core.split(".")
    if len(parts) != 3 or not all(part.isdigit() for part in parts):
        return None
    return tuple(int(part) for part in parts)


def newest(lines, version=None):
    """The record of VERSION, or of the newest stable version that is not yanked."""
    best = None
    for line in lines:
        if not line.strip():
            continue
        record = json.loads(line)
        if record.get("yanked"):
            continue
        if version is not None:
            if record["vers"] == version:
                return record
            continue
        key = stable_key(record["vers"])
        if key is not None and (best is None or key > best[0]):
            best = (key, record)
    return best[1] if best else None


def record(name, version=None):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", name):
        raise ValueError(f"invalid crate name {name!r}")
    lines = fetch(INDEX + index_path(name)).decode("utf-8").splitlines()
    found = newest(lines, version)
    if found is None:
        raise ValueError(f"crates.io has no eligible version of {name}" + (f"@{version}" if version else ""))
    return found


def top(count):
    """The COUNT crates with the most downloads, each at its newest stable version."""
    names, seen, query = [], set(), "?page=1&per_page=100&sort=downloads"
    while query and len(names) < count:
        # The crawler policy of crates.io asks for at most one request each second.
        if names:
            time.sleep(1)
        document = json.loads(fetch("https://crates.io/api/v1/crates" + query))
        for krate in document["crates"]:
            version = krate.get("max_stable_version")
            if version and krate["name"] not in seen and len(names) < count:
                seen.add(krate["name"])
                names.append(f"{krate['name']} {version}")
        query = document["meta"].get("next_page") or ""
    if len(names) < count:
        raise ValueError(f"crates.io lists {len(names)} crates with a stable version, not {count}")
    return names


def everything(work):
    """Each crate of the index at its newest stable version that is not yanked."""
    index = work / "index"
    subprocess.run(["git", "clone", "--quiet", "--depth", "1", "https://github.com/rust-lang/crates.io-index", index],
                   check=True, timeout=1800)
    crates = []
    for path in sorted(index.rglob("*")):
        if path.is_file() and not path.relative_to(index).parts[0].startswith(".") and path.name != "config.json":
            found = newest(path.read_text(encoding="utf-8").splitlines())
            if found:
                crates.append(f"{found['name']} {found['vers']}")
    return crates


def plan(selection):
    if selection == "all":
        with tempfile.TemporaryDirectory() as temp:
            crates = everything(Path(temp))
    elif selection.startswith("top:"):
        count = int(selection.removeprefix("top:"))
        if not 1 <= count <= 100_000:
            raise ValueError("select top:1 to top:100000")
        crates = top(count)
    else:
        crates = []
        for item in filter(None, (part.strip() for part in selection.split(","))):
            name, _, version = item.partition("@")
            found = record(name, version or None)
            crates.append(f"{found['name']} {found['vers']}")
    if not crates or len(set(crates)) != len(crates):
        raise ValueError("the selection is empty or names a crate twice")
    count = min(MAX_JOBS, -(-len(crates) // CRATES_PER_JOB))
    size = -(-len(crates) // count)
    revision = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, check=True, capture_output=True, text=True)
    return {"revision": revision.stdout.strip(), "toolchain": PIN, "selection": selection, "crates": crates,
            "jobs": [{"id": str(i), "start": i * size, "end": min(len(crates), (i + 1) * size)} for i in range(count)]}


def tool(name):
    return subprocess.run(["rustup", "which", name, "--toolchain", PIN], check=True, capture_output=True,
                          text=True).stdout.strip()


def selected(package, work, cargo, rustfmt, empty, notes):
    """The files that `cargo fmt` formats, with the language edition of their target. NOTES gets rustfmt errors."""
    env = os.environ | {"CARGO_HOME": str(work / "cargo-home"), "RUSTUP_TOOLCHAIN": PIN}
    metadata = subprocess.run([cargo, "metadata", "--no-deps", "--offline", "--format-version", "1",
                               "--manifest-path", package / "Cargo.toml"], capture_output=True, text=True,
                              timeout=120, env=env)
    if metadata.returncode:
        raise RuntimeError("manifest: " + (metadata.stderr.strip().splitlines() or ["cargo metadata failed"])[-1])
    roots = {}
    for member in json.loads(metadata.stdout)["packages"]:
        for target in member["targets"]:
            roots.setdefault(target["edition"], []).append(target["src_path"])
    files, base = {}, package.resolve()
    for edition, paths in sorted(roots.items()):
        listing = subprocess.run([rustfmt, "--edition", edition, "--config-path", empty, "--check", "-v", *paths],
                                 cwd=package, capture_output=True, text=True, timeout=300, env=env)
        for line in listing.stdout.splitlines():
            if line.startswith("Formatting "):
                path = Path(line.removeprefix("Formatting ")).resolve()
                if path.is_relative_to(base) and path.suffix == ".rs" and not set(str(path)) & {"\t", "\r"}:
                    files.setdefault(path, edition)
        errors = [line for line in listing.stderr.splitlines() if line.startswith("error")]
        if errors:
            notes.append(f"rustfmt ({edition}): {errors[0][:300]}")
    return files


def compare(binary, rows, capture):
    """Run one comparison. Return its rows, or None when the run stopped before its report."""
    manifest = capture.with_suffix(".tsv")
    manifest.write_text("".join(f"{edition}\t{path}\n" for path, edition in rows), encoding="utf-8")
    env = os.environ | {"RUSTUP_TOOLCHAIN": PIN, "RUSTUP_AUTO_INSTALL": "0"}
    run = subprocess.run([binary, manifest, "--capture", capture], capture_output=True, text=True, timeout=900,
                         env=env)
    lines = run.stdout.splitlines()
    if not lines or not lines[-1].startswith("Counts {"):
        return None, (run.stderr.strip().splitlines() or ["the comparison stopped"])[-1]
    found = []
    for line in lines[:-1]:
        number, edition, style, outcome, _ = line.split("\t", 4)
        found.append((rows[int(number) - 1][0], edition, style, outcome))
    return found, None


def check_crate(entry, binary, cargo, rustfmt, empty, keep):
    name, version = entry.split(" ")
    result = {"crate": name, "version": version, "files": 0, "rows": [], "status": "compared"}
    with tempfile.TemporaryDirectory(prefix="rsc-fmt-crates-") as temp:
        work = Path(temp).resolve()
        try:
            expected = record(name, version)["cksum"]
            archive = fetch(f"https://static.crates.io/crates/{name}/{name}-{version}.crate")
            if hashlib.sha256(archive).hexdigest() != expected:
                raise RuntimeError("download: the archive does not match its index checksum")
            (work / "crate.tar.gz").write_bytes(archive)
            with tarfile.open(work / "crate.tar.gz") as tar:
                tar.extractall(work / "src", filter="data")
            package = work / "src" / f"{name}-{version}"
            notes = []
            files = selected(package, work, cargo, rustfmt, empty, notes)
            if notes:
                result["notes"] = notes
        except (OSError, RuntimeError, ValueError, KeyError, tarfile.TarError, subprocess.SubprocessError) as error:
            return result | {"status": "unavailable", "error": str(error)[:300]}
        large = [path for path in files if path.stat().st_size > FILE_LIMIT]
        rows = sorted((path, edition) for path, edition in files.items() if path not in large)
        result["files"] = len(rows)
        result["skipped"] = [str(path.relative_to(package)) for path in large]
        failures = []
        for start in range(0, len(rows), CHUNK):
            chunk = rows[start:start + CHUNK]
            capture = work / f"capture-{start}"
            found, error = compare(binary, chunk, capture)
            if found is not None:
                retain(found, capture, keep, f"{name}-{version}-{start}", package)
            else:
                # Find the file that stops the comparison. Compare each other file alone.
                found = []
                for offset, single in enumerate(chunk):
                    capture = work / f"capture-{start + offset}-alone"
                    one, error = compare(binary, [single], capture)
                    if one is None:
                        failures.append({"path": str(single[0].relative_to(package)), "error": error[:300]})
                    else:
                        found += one
                        retain(one, capture, keep, f"{name}-{version}-{start + offset}-alone", package)
            result["rows"] += [{"path": str(path.relative_to(package)), "edition": edition, "style": style,
                                "outcome": outcome} for path, edition, style, outcome in found]
        if failures:
            result["status"] = "rustfmt failed"
            result["failures"] = failures
    return result


def retain(found, capture, keep, label, package):
    """Keep the capture of a run with a row that is not exact, up to KEPT captures for each job."""
    if any(outcome != "exact" for *_, outcome in found) and len(list(keep.iterdir())) < KEPT:
        shutil.copytree(capture, keep / label)
        (keep / label / "paths.tsv").write_text(
            "".join(f"{path.relative_to(package)}\t{edition}\t{style}\t{outcome}\n"
                    for path, edition, style, outcome in found), encoding="utf-8")


def worker(data, job, parts, threads=None):
    current = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, check=True, capture_output=True, text=True)
    if data["revision"] != current.stdout.strip() or data["toolchain"] != PIN:
        raise ValueError("the worker does not match the plan")
    subprocess.run(["cargo", "build", "--release", "--locked", "--quiet", "-p", "rsc-fmt", "--example", "compare"],
                   cwd=ROOT, check=True, timeout=1800)
    binary = ROOT / "target/release/examples/compare"
    out = parts / f"part-{job['id']}"
    keep = out / "captures"
    keep.mkdir(parents=True)
    cargo, rustfmt = tool("cargo"), tool("rustfmt")
    deadline = time.monotonic() + 330 * 60
    entries = data["crates"][job["start"]:job["end"]]
    with tempfile.TemporaryDirectory() as empty, (out / "crates.jsonl").open("w", encoding="utf-8") as log:
        Path(empty, "rustfmt.toml").write_bytes(b"")

        def one(entry):
            if time.monotonic() > deadline:
                name, version = entry.split(" ")
                return {"crate": name, "version": version, "files": 0, "rows": [], "status": "unavailable",
                        "error": "the job reached its time limit"}
            return check_crate(entry, binary, cargo, rustfmt, empty, keep)

        with concurrent.futures.ThreadPoolExecutor(threads or os.cpu_count() or 1) as pool:
            for done, result in enumerate(pool.map(one, entries), 1):
                print(json.dumps(result, separators=(",", ":")), file=log, flush=True)
                if done % 25 == 0 or done == len(entries):
                    print(f"compared {done} of {len(entries)} crates", flush=True)


def outcome_group(outcome):
    if outcome in ("exact", "correction"):
        return outcome
    if outcome.startswith("rustfmt accepts"):
        return "rustfmt accepts"
    if outcome.startswith("rustfmt edits"):
        return "rustfmt edits"
    if outcome in SAFETY:
        return outcome
    return "reference conflict"


def report(data, parts, out):
    """Account for each planned crate, write the tables, and return the exit status."""
    results = {}
    for log in sorted(parts.glob("part-*/crates.jsonl")):
        for line in log.read_text(encoding="utf-8").splitlines():
            result = json.loads(line)
            key = f"{result['crate']} {result['version']}"
            if key in results:
                raise ValueError(f"two results for {key}")
            results[key] = result
    missing = [entry for entry in data["crates"] if entry not in results]
    out.mkdir(parents=True, exist_ok=True)
    totals, crates, rows = {}, {}, []
    for entry in data["crates"]:
        result = results.get(entry, {"status": "missing", "rows": [], "files": 0})
        crates[result["status"]] = crates.get(result["status"], 0) + 1
        for row in result["rows"]:
            group = outcome_group(row["outcome"])
            totals[group] = totals.get(group, 0) + 1
            rows.append((entry.replace(" ", "@"), row["edition"], row["style"], group, row["outcome"], row["path"]))
    with (out / "rows.tsv").open("w", encoding="utf-8") as stream:
        stream.write("crate\tedition\tstyle\tgroup\toutcome\tpath\n")
        stream.writelines("\t".join(row) + "\n" for row in rows)
    with (out / "crates.tsv").open("w", encoding="utf-8") as stream:
        stream.write("crate\tstatus\tfiles\tnot exact\terror\n")
        for entry in data["crates"]:
            result = results.get(entry, {"status": "missing", "rows": [], "files": 0})
            other = sum(1 for row in result["rows"] if outcome_group(row["outcome"]) not in ("exact", "correction"))
            error = result.get("error") or "; ".join(f"{f['path']}: {f['error']}" for f in result.get("failures", []))
            stream.write(f"{entry.replace(' ', '@')}\t{result['status']}\t{result['files']}\t{other}\t{error}\n")
    total = sum(totals.values())
    safety = sum(totals.get(name, 0) for name in SAFETY)
    lines = [f"# Formatter comparison: {data['selection']}", "",
             f"rsc `{data['revision'][:12]}`, rustfmt of `{data['toolchain']}`, default settings, both style editions.", "",
             "| Crates | Count |", "| --- | ---: |", f"| Selected | {len(data['crates'])} |"]
    lines += [f"| {status} | {count} |" for status, count in sorted(crates.items())]
    lines += ["", "| File and style | Count | Share |", "| --- | ---: | ---: |"]
    for group in ("exact", "correction", "rustfmt accepts", "rustfmt edits", *SAFETY, "reference conflict"):
        count = totals.get(group, 0)
        lines.append(f"| {group} | {count} | {100 * count / total if total else 0:.2f}% |")
    lines += ["", f"Safety failures: {safety}. A safety failure fails this report.",
              "Rustfmt edits mark a native layout difference. Rustfmt accepts marks a layout where rustfmt has none.", ""]
    flagged = [row for row in rows if row[3] in SAFETY][:100] + [row for row in rows if row[3] == "rustfmt edits"][:100]
    if flagged:
        lines += ["| Crate | Edition | Style | Outcome | Path |", "| --- | --- | --- | --- | --- |"]
        lines += [f"| {c} | {e} | {s} | {o} | `{p}` |" for c, e, s, _, o, p in flagged]
    summary = "\n".join(lines) + "\n"
    (out / "summary.md").write_text(summary, encoding="utf-8")
    for captures in sorted(parts.glob("part-*/captures")):
        shutil.copytree(captures, out / "captures", dirs_exist_ok=True)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as stream:
            stream.write(summary)
    print(summary)
    if missing:
        print(f"{len(missing)} planned crates have no result, such as {missing[0]}", file=sys.stderr)
    return 1 if safety or missing else 0


def main(action, *args):
    if action == "plan":
        data = plan(*args)
        Path("plan.json").write_text(json.dumps(data), encoding="utf-8")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as stream:
            print("jobs=" + json.dumps([job["id"] for job in data["jobs"]]), file=stream)
        print(f"{len(data['crates'])} crates in {len(data['jobs'])} jobs")
        return 0
    if action == "local":
        data = plan(*args)
        out = ROOT / "target/formatter" / time.strftime("%Y%m%d-%H%M%S")
        with tempfile.TemporaryDirectory() as temp:
            for job in data["jobs"]:
                worker(data, job, Path(temp), threads=4)
            return report(data, Path(temp), out)
    data = json.loads(Path("plan.json").read_text(encoding="utf-8"))
    if action == "worker":
        job, = [job for job in data["jobs"] if job["id"] == args[0]]
        worker(data, job, Path("parts"))
        return 0
    if action == "report":
        return report(data, Path("parts"), Path("report"))
    raise ValueError(f"unknown action {action}")


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
