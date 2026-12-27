"""Compare the native formatter with the pinned rustfmt on crates.io packages.

Usage: formatter.py plan [SELECTION] | worker JOB | report | local [SELECTION] | accept [REPORT]
SELECTION is `all`, `top:N`, or a comma list of NAME or NAME@VERSION. Without it, each crate of `.github/formatter.tsv`
is compared. A crate of that table has the version and the settings there. Another one has the default settings.

Each file that `cargo fmt` formats in a package gets both style editions with each of the settings.
`cargo xtask compare-fmt` judges each one: exact, a layout that rustfmt accepts, a layout that rustfmt edits, or a
safety failure (declined, unstable, or a changed tree or macro token). It also counts the rows that keep the layout of
the source. The report fails for a safety failure, a missing crate, a difference from the table, and a formatter that
needs more than CPU_LIMIT of the time of rustfmt. `accept` copies the counts of a report into the table.
"""
import collections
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
TABLE = ROOT / ".github/formatter.tsv"
# The text of `rustfmt.toml` for each of the settings in the table.
SETTINGS = {
    "default": "",
    "max": 'use_small_heuristics = "Max"\n',
    "narrow": 'max_width = 80\nuse_small_heuristics = "Off"\n',
}
GROUPS = ("exact", "rustfmt accepts", "rustfmt edits")
# The share was 0.29 on arm64 on 27 December 2026. The x64 runners of GitHub measure about 1.2 times the share of arm64.
CPU_LIMIT = 0.40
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


def table(path):
    """The counts of each crate with each of its settings: a file for each of GROUPS, then the rows without a layout."""
    rows = [line.split("\t") for line in path.read_text(encoding="utf-8").splitlines()[1:]]
    return {(crate, settings): [int(count) for count in counts] for crate, settings, *counts in rows}


def write_table(path, rows):
    head = ("crate", "settings", "exact", "accepts", "edits", "kept")
    lines = ["\t".join(map(str, line)) for line in (head, *((*key, *counts) for key, counts in rows.items()))]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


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
    records = [json.loads(line) for line in lines if line.strip()]
    if version is not None:
        return next((record for record in records if record["vers"] == version), None)
    stable = [record for record in records if not record.get("yanked") and stable_key(record["vers"])]
    return max(stable, key=lambda record: stable_key(record["vers"]), default=None)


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
                names.append(f"{krate['name']}@{version}")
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
                crates.append(f"{found['name']}@{found['vers']}")
    return crates


def plan(selection=""):
    """The crates with their settings, the largest crates of the table first. Each job takes them in turn."""
    listed = {}
    for (crate, settings), counts in sorted(table(TABLE).items(), key=lambda row: -sum(row[1][:3])):
        listed.setdefault(crate, []).append(settings)
    if not selection:
        crates = list(listed)
    elif selection == "all":
        with tempfile.TemporaryDirectory() as temp:
            crates = everything(Path(temp))
    elif selection.startswith("top:"):
        count = int(selection.removeprefix("top:"))
        if not 1 <= count <= 100_000:
            raise ValueError("select top:1 to top:100000")
        crates = top(count)
    else:
        crates, versions = [], dict(crate.split("@") for crate in listed)
        for item in filter(None, (part.strip() for part in selection.split(","))):
            name, _, version = item.partition("@")
            found = record(name, version or versions.get(name))
            crates.append(f"{found['name']}@{found['vers']}")
    if not crates or len(set(crates)) != len(crates):
        raise ValueError("the selection is empty or names a crate twice")
    revision = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, check=True, capture_output=True, text=True)
    return {"revision": revision.stdout.strip(), "toolchain": PIN, "selection": selection or "formatter.tsv",
            "crates": {crate: listed.get(crate, ["default"]) for crate in crates},
            "jobs": min(MAX_JOBS, -(-len(crates) // CRATES_PER_JOB))}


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


def compare(binary, rows, config, capture):
    """Run one comparison. Return its rows, and the CPU time of the native formatter and of rustfmt."""
    manifest = capture.with_suffix(".tsv")
    manifest.write_text("".join(f"{edition}\t{path}\n" for path, edition in rows), encoding="utf-8")
    env = os.environ | {"RUSTUP_TOOLCHAIN": PIN, "RUSTUP_AUTO_INSTALL": "0"}
    run = subprocess.run([binary, manifest, "--capture", capture, config], capture_output=True, text=True, timeout=900,
                         env=env)
    *lines, last = run.stdout.splitlines() or [""]
    if not last.startswith("Counts {"):
        raise RuntimeError((run.stderr.strip().splitlines() or ["the comparison stopped"])[-1])
    found = []
    for line in lines:
        _, edition, style, kept, outcome, path = line.split("\t", 5)
        found.append({"path": path, "edition": edition, "style": style, "kept": int(kept), "outcome": outcome})
    return found, [int(re.search(rf"\b{name}: (\d+)", last)[1]) for name in ("native", "rustfmt")]


def check_crate(crate, settings, binary, cargo, rustfmt, configs, keep):
    name, version = crate.split("@")
    result = {"crate": crate, "files": 0, "rows": [], "cpu": [0, 0], "status": "compared"}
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
            files = selected(package, work, cargo, rustfmt, configs / "default.toml", notes)
            if notes:
                result["notes"] = notes
        except (OSError, RuntimeError, ValueError, KeyError, tarfile.TarError, subprocess.SubprocessError) as error:
            return result | {"status": "unavailable", "error": str(error)[:300]}
        large = [path for path in files if path.stat().st_size > FILE_LIMIT]
        rows = sorted((path, edition) for path, edition in files.items() if path not in large)
        result["files"] = len(rows)
        result["skipped"] = [str(path.relative_to(package)) for path in large]
        failures = []
        chunks = [(profile, rows[at:at + CHUNK]) for profile in settings for at in range(0, len(rows), CHUNK)]
        # One file can stop the comparison of its chunk. Then the loop compares each file of the chunk alone.
        for number, (profile, chunk) in enumerate(chunks):
            capture = work / f"capture-{number}"
            try:
                found, cpu = compare(binary, chunk, configs / f"{profile}.toml", capture)
            except (RuntimeError, subprocess.SubprocessError) as error:
                if len(chunk) > 1:
                    chunks += [(profile, [row]) for row in chunk]
                else:
                    failures.append({"path": str(chunk[0][0].relative_to(package)), "error": str(error)[:300]})
                continue
            for row in found:
                row |= {"settings": profile, "path": str(Path(row["path"]).relative_to(package))}
            result["rows"] += found
            result["cpu"] = [a + b for a, b in zip(result["cpu"], cpu)]
            retain(found, capture, keep / f"{crate}-{profile}-{number}")
        if failures:
            result["status"] = "rustfmt failed"
            result["failures"] = failures
    return result


def retain(found, capture, keep):
    """Keep the capture of a run that needs a review, up to KEPT captures for each job."""
    wrong = any(outcome_group(row["outcome"]) not in GROUPS[:2] for row in found)
    if wrong and len(list(keep.parent.iterdir())) < KEPT:
        shutil.copytree(capture, keep)
        (keep / "paths.tsv").write_text(
            "".join("\t".join(row[key] for key in ("path", "edition", "style", "outcome")) + "\n" for row in found),
            encoding="utf-8")


def worker(data, job, parts):
    current = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, check=True, capture_output=True, text=True)
    if data["revision"] != current.stdout.strip() or data["toolchain"] != PIN:
        raise ValueError("the worker does not match the plan")
    subprocess.run(["cargo", "build", "--release", "--locked", "--quiet", "-p", "rsc-fmt", "--example", "compare"],
                   cwd=ROOT, check=True, timeout=1800)
    binary = ROOT / "target/release/examples/compare"
    out = parts / f"part-{job}"
    keep = out / "captures"
    keep.mkdir(parents=True)
    cargo, rustfmt = tool("cargo"), tool("rustfmt")
    deadline = time.monotonic() + 330 * 60
    entries = list(data["crates"].items())[job::data["jobs"]]
    with tempfile.TemporaryDirectory() as configs, (out / "crates.jsonl").open("w", encoding="utf-8") as log:
        for name, text in SETTINGS.items():
            Path(configs, f"{name}.toml").write_text(text, encoding="utf-8")

        def one(entry):
            if time.monotonic() > deadline:
                return {"crate": entry[0], "files": 0, "rows": [], "cpu": [0, 0], "status": "unavailable",
                        "error": "the job reached its time limit"}
            return check_crate(*entry, binary, cargo, rustfmt, Path(configs), keep)

        with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
            for done, result in enumerate(pool.map(one, entries), 1):
                print(json.dumps(result, separators=(",", ":")), file=log, flush=True)
                if done % 25 == 0 or done == len(entries):
                    print(f"compared {done} of {len(entries)} crates", flush=True)


def outcome_group(outcome):
    return next((group for group in GROUPS if outcome.startswith(group)), outcome)


def suspects(rows, old, new):
    """At most five files that can hold the new edit, or the new rows without a layout."""
    edits = [row for row in rows if new[2] > old[2] and row["outcome"].startswith(GROUPS[2])]
    kept = [row for row in rows if new[3] > old[3] and row["kept"]]
    found = edits + sorted(kept, key=lambda row: -row["kept"])
    return ", ".join(list(dict.fromkeys(f"`{row['path']}`" for row in found))[:5])


def report(data, parts, out):
    """Account for each planned crate, compare the counts with the table, and return the exit status."""
    results = {}
    for log in sorted(parts.glob("part-*/crates.jsonl")):
        for line in log.read_text(encoding="utf-8").splitlines():
            result = json.loads(line)
            if result["crate"] in results:
                raise ValueError(f"two results for {result['crate']}")
            results[result["crate"]] = result
    missing = [crate for crate in data["crates"] if crate not in results]
    out.mkdir(parents=True, exist_ok=True)
    # The rows and the counts of each crate with each of its settings.
    rows = {(crate, name): [row for row in result["rows"] if row["settings"] == name]
            for crate, result in results.items() if result["status"] != "unavailable" for name in data["crates"][crate]}
    counts = {key: [*(sum(row["outcome"].startswith(group) for row in found) for group in GROUPS),
                    sum(row["kept"] for row in found)] for key, found in rows.items()}
    write_table(out / "formatter.tsv", counts)
    fields = ("settings", "edition", "style", "kept", "outcome", "path")
    with (out / "rows.tsv").open("w", encoding="utf-8") as stream:
        stream.write("\t".join(("crate", *fields)) + "\n")
        stream.writelines("\t".join((crate, *(str(row[key]) for key in fields))) + "\n"
                          for (crate, _), found in rows.items() for row in found)
    with (out / "crates.tsv").open("w", encoding="utf-8") as stream:
        stream.write("crate\tstatus\tfiles\tnot exact\terror\n")
        for crate, result in results.items():
            other = sum(row["outcome"] != "exact" for row in result["rows"])
            error = result.get("error") or "; ".join(f"{f['path']}: {f['error']}" for f in result.get("failures", []))
            stream.write(f"{crate}\t{result['status']}\t{result['files']}\t{other}\t{error}\n")

    totals = collections.Counter((name, outcome_group(row["outcome"])) for (_, name), found in rows.items()
                                 for row in found)
    safety = sum(totals[name, group] for name in SETTINGS for group in SAFETY)
    known = {key: old for key, old in table(TABLE).items() if key[0] in data["crates"]}
    changed = [(key, old, counts.get(key)) for key, old in known.items() if counts.get(key) != old]
    worse = [row for row in changed if row[2] is None or row[2][2] > row[1][2] or row[2][3] > row[1][3]]
    native, rustfmt = (sum(result["cpu"][i] for result in results.values()) for i in (0, 1))
    failures = [text for wrong, text in (
        (missing, f"{len(missing)} planned crates have no result, such as {missing[:1]}."),
        (safety, f"{safety} files have no safe layout (declined, unstable or structure)."),
        (changed, f"{len(changed)} rows differ from `.github/formatter.tsv`, and {len(worse)} of them are worse."),
        # A short run has too few ticks of 10 ms.
        (rustfmt > 1000 and native > CPU_LIMIT * rustfmt, f"The CPU time is above {CPU_LIMIT:.0%} of rustfmt."),
    ) if wrong]

    used = [name for name in SETTINGS if any(name in settings for settings in data["crates"].values())]
    share = {name: 100 / max(1, sum(count for (other, _), count in totals.items() if other == name)) for name in used}
    lines = [f"# Formatter comparison: {data['selection']}", "",
             f"rsc `{data['revision'][:12]}`, rustfmt of `{data['toolchain']}`, both style editions.", "",
             *([f"- **Failed:** {text}" for text in failures] or ["Passed."]), "",
             "| Crates | Count |", "| --- | ---: |", f"| Selected | {len(data['crates'])} |"]
    statuses = collections.Counter(result["status"] for result in results.values())
    lines += [f"| {status} | {count} |" for status, count in sorted(statuses.items())]
    lines += ["", f"| File and style | {' | '.join(used)} |", f"| --- |{' ---: |' * len(used)}"]
    for group in (*GROUPS, *SAFETY):
        cells = [f"{totals[name, group]} ({totals[name, group] * share[name]:.2f}%)" for name in used]
        lines.append(f"| {group} | {' | '.join(cells)} |")
    time = f"{native / max(1, rustfmt):.0%} of rustfmt, {native / 100:.0f} s of {rustfmt / 100:.0f} s"
    lines += ["", "Rustfmt edits: the native layout differs. Rustfmt accepts: rustfmt has no layout there.",
              f"CPU time: {time}.", ""]
    if changed:
        lines += ["A row is worse when rustfmt edits more files, or when more rows keep the layout of the source.",
                  "Correct the formatter, or give the reason in the commit. Then run"
                  " `python3 -B .github/formatter.py accept` with this report, and commit the table.", "",
                  "| Crate | Settings | Exact | Accepts | Edits | Kept | Files |", f"|{' --- |' * 7}"]
        for key, old, new in (worse + [row for row in changed if row not in worse])[:100]:
            cells = [str(a) if a == b else f"{a} → {b}" for a, b in zip(old, new or ["no result"] * 4)]
            lines.append(f"| {' | '.join((*key, *cells, suspects(rows[key], old, new) if new else ''))} |")
        lines.append("")
    flagged = [(crate, row) for groups in (SAFETY, GROUPS[2:]) for (crate, _), found in rows.items() for row in found
               if outcome_group(row["outcome"]) in groups][:200]
    if flagged:
        lines += ["| Crate | Settings | Edition | Style | Outcome | Path |", "| --- | --- | --- | --- | --- | --- |"]
        shown = ("settings", "edition", "style", "outcome")
        lines += [f"| {crate} | {' | '.join(row[key] for key in shown)} | `{row['path']}` |" for crate, row in flagged]
    summary = "\n".join(lines) + "\n"
    (out / "summary.md").write_text(summary, encoding="utf-8")
    for captures in sorted(parts.glob("part-*/captures")):
        shutil.copytree(captures, out / "captures", dirs_exist_ok=True)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as stream:
            stream.write(summary)
    print(summary)
    return 1 if failures else 0


def accept(folder=None):
    """Copy the counts of the report in FOLDER, or of the newest local report, into the table."""
    folder = Path(folder) if folder else max((ROOT / "target/formatter").iterdir())
    new = table(folder / "formatter.tsv")
    write_table(TABLE, {key: new.get(key, counts) for key, counts in table(TABLE).items()})


def main(action, *args):
    if action == "accept":
        accept(*args)
        return 0
    if action in ("plan", "local"):
        data = plan(*args)
    else:
        data = json.loads(Path("plan.json").read_text(encoding="utf-8"))
    if action == "plan":
        Path("plan.json").write_text(json.dumps(data), encoding="utf-8")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as stream:
            print(f"jobs={list(range(data['jobs']))}", file=stream)
        print(f"{len(data['crates'])} crates in {data['jobs']} jobs")
        return 0
    if action == "local":
        out = ROOT / "target/formatter" / time.strftime("%Y%m%d-%H%M%S")
        with tempfile.TemporaryDirectory() as temp:
            worker(data | {"jobs": 1}, 0, Path(temp))
            return report(data, Path(temp), out)
    if action == "worker":
        worker(data, int(args[0]), Path("parts"))
        return 0
    if action == "report":
        return report(data, Path("parts"), Path("report"))
    raise ValueError(f"unknown action {action}")


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
