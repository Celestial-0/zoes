import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

LIMIT = 9_000_000_000
BUCKET = "zoes-downloads"
ENDPOINT = "https://13b0c059835249856f1f6fdf715e4c8b.r2.cloudflarestorage.com"
REPO = "mingo023/zoes"
TAG = re.compile(r"v(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.]+)?")
LOCK = ".upload-lock"


def aws(*args, stderr=None):
    return subprocess.check_output(["aws", "--endpoint-url", ENDPOINT, *args], stderr=stderr)


def release(tag=None):
    args = [tag, "--json", "isDraft,assets"] if tag else ["--json", "tagName"]
    try:
        return json.loads(
            subprocess.check_output(["gh", "release", "view", "--repo", REPO, *args], stderr=subprocess.PIPE)
        )
    except subprocess.CalledProcessError as error:
        if tag and error.stderr.strip() == b"release not found":
            return None
        sys.stderr.buffer.write(error.stderr)
        raise


def protected_tags(objects):
    protected = {release()["tagName"]}
    for key in objects:
        if key.startswith("latest/") and key.endswith(".json"):
            manifest = json.loads(aws("s3", "cp", f"s3://{BUCKET}/{key}", "-"))
            protected.add("v" + manifest["version"])
        tag, _, name = key.partition("/")
        latest = objects.get("latest/" + name)
        if TAG.fullmatch(tag) and latest and objects[key]["ETag"] == latest["ETag"]:
            protected.add(tag)
    return protected


def digest(key):
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "asset"
        aws("s3", "cp", f"s3://{BUCKET}/{key}", path, "--only-show-errors")
        sha = hashlib.sha256()
        with path.open("rb") as file:
            for block in iter(lambda: file.read(1024 * 1024), b""):
                sha.update(block)
        return "sha256:" + sha.hexdigest()


def mirrored(tag, keys, objects):
    published = release(tag)
    if not published or published["isDraft"]:
        return False
    assets = {a["name"]: a for a in published["assets"] if a["state"] == "uploaded"}
    for key in keys:
        asset = assets.get(key.split("/", 1)[1])
        if not asset or asset["size"] != objects[key]["Size"] or asset.get("digest") != digest(key):
            return False
    return True


def version(tag):
    major, minor, patch, suffix = TAG.fullmatch(tag).groups()
    parts = suffix[1:].split(".") if suffix else []
    prerelease = [(0, int(p)) if p.isdigit() else (1, p) for p in parts]
    return int(major), int(minor), int(patch), suffix is None, prerelease


def plan(objects, incoming):
    sizes = {k: obj["Size"] for k, obj in objects.items()}
    excess = sum({**sizes, **incoming}.values()) - LIMIT
    if excess <= 0:
        return []

    keep = protected_tags(objects) | {k.split("/")[0] for k in incoming}
    groups = {}
    for key in objects:
        tag, _, name = key.partition("/")
        if TAG.fullmatch(tag) and tag not in keep and name:
            groups.setdefault(tag, []).append(key)

    remove = []
    for tag in sorted(groups, key=version):
        keys = groups[tag]
        if not mirrored(tag, keys, objects):
            continue
        remove.extend(keys)
        excess -= sum(sizes[k] for k in keys)
        if excess <= 0:
            return remove
    raise SystemExit("Cannot fit upload in the R2 budget without deleting protected or unverified files")


def require_fallback(tag):
    github_only_key = tag + "/appcast.xml"
    redirect = subprocess.check_output(
        [
            "curl",
            "-sSI",
            "--max-time",
            "20",
            "-o",
            os.devnull,
            "-w",
            "%{http_code} %{redirect_url}",
            f"https://dl.zoes.dev/{github_only_key}",
        ],
        text=True,
    )
    if redirect != f"302 https://github.com/{REPO}/releases/download/{github_only_key}":
        raise SystemExit("Missing GitHub redirect on dl.zoes.dev. No releases removed.")


def publish(prefix, files):
    listing = aws("s3api", "list-objects-v2", "--bucket", BUCKET, "--output", "json")
    objects = {obj["Key"]: obj for obj in json.loads(listing)["Contents"]}
    incoming = {key: file.stat().st_size for key, file in files.items()}
    remove = plan(objects, incoming)
    if remove:
        require_fallback(remove[0].split("/")[0])
        for key in remove:
            print(f"Removing {key} from R2")
            aws("s3api", "delete-object", "--bucket", BUCKET, "--key", key)

    cache = "public, max-age=300" if prefix == "latest" else "public, max-age=31536000, immutable"

    def growth(key):
        return incoming[key] - objects.get(key, {}).get("Size", 0)

    for key in sorted(files, key=growth):
        aws("s3", "cp", files[key], f"s3://{BUCKET}/{key}", "--cache-control", cache, "--only-show-errors")


@contextmanager
def bucket_lock():
    lock = ["--bucket", BUCKET, "--key", LOCK]
    for _ in range(360):
        try:
            aws("s3api", "put-object", *lock, "--if-none-match", "*", stderr=subprocess.STDOUT)
            break
        except subprocess.CalledProcessError as error:
            if b"PreconditionFailed" not in error.output:
                raise SystemExit(error.output.decode()) from error
            time.sleep(5)
    else:
        raise SystemExit(f"Timed out waiting for {BUCKET}/{LOCK}")
    try:
        yield
    finally:
        aws("s3api", "delete-object", *lock)


def main(prefix="", *paths):
    if not paths or (prefix != "latest" and not TAG.fullmatch(prefix)):
        raise SystemExit("usage: scripts/upload-r2.sh <v<version>|latest> <file>...")
    files = {f"{prefix}/{path.name}": path for path in map(Path, paths)}
    for file in files.values():
        if not file.is_file():
            raise SystemExit(f"Not a file: {file}")
    with bucket_lock():
        publish(prefix, files)


if __name__ == "__main__":
    main(*sys.argv[1:])
