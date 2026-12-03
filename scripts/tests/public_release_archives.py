"""Fetch public release originals and produce verified local writer plans.

This is an explicit network acceptance helper, not a regular unit test. It uses
the public GitHub Release and Actions APIs, never credentials or a signing key.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys
from urllib.parse import urlencode, urlparse
from urllib.request import Request, urlopen


SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
import release_producer as producer

API = "https://api.github.com/repos/PlutoKeating/Project.Quetzal"
ALLOWED_DOWNLOAD_HOSTS = {"github.com", "release-assets.githubusercontent.com"}


def request(url):
    req = Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "gleanit-release-acceptance"})
    return urlopen(req, timeout=180)


def get_json(url):
    with request(url) as response:
        return json.load(response)


def select_handoff(tag, commit, runs, artifacts):
    matches = [r for r in runs.get("workflow_runs", []) if
               r.get("path") == ".github/workflows/release.yml" and r.get("head_branch") == tag and
               r.get("head_sha") == commit and r.get("event") == "push" and r.get("run_attempt") == 1 and
               r.get("status") == "completed" and r.get("conclusion") == "success" and
               isinstance(r.get("id"), int) and r["id"] > 0]
    if len(matches) != 1:
        raise ValueError(f"expected one successful original release run for {tag}")
    bundles = [a for a in artifacts.get("artifacts", []) if a.get("name") == "release-bundle" and
               a.get("expired") is False and isinstance(a.get("id"), int) and a["id"] > 0]
    if len(bundles) != 1:
        raise ValueError(f"expected one unexpired release-bundle for {tag}")
    return str(matches[0]["id"]), str(bundles[0]["id"])


def expected_names(tag):
    return {f"quetzalcoatl-{tag[1:]}-{role}" for role in producer.ROLES} | {"SHA256SUMS", "SHA256SUMS.sig"}


def release_assets(release, tag):
    if (release.get("tag_name") != tag or release.get("draft") is not False or
            not isinstance(release.get("assets"), list)):
        raise ValueError(f"unexpected GitHub release identity for {tag}")
    assets = {}
    for asset in release["assets"]:
        name = asset.get("name")
        download_url = f"https://github.com/PlutoKeating/Project.Quetzal/releases/download/{tag}/{name}"
        if (name in assets or asset.get("state") != "uploaded" or
                not isinstance(asset.get("size"), int) or asset["size"] <= 0 or
                not re.fullmatch(r"sha256:[a-f0-9]{64}", asset.get("digest") or "")):
            raise ValueError(f"invalid GitHub asset metadata for {tag}: {name}")
        if asset.get("browser_download_url") != download_url:
            raise ValueError(f"unexpected GitHub asset download URL for {tag}: {name}")
        assets[name] = asset
    if set(assets) != expected_names(tag):
        raise ValueError(f"GitHub release {tag} is not the exact 15-file signed inventory")
    return assets


def download(asset, destination):
    expected = asset["digest"].removeprefix("sha256:")
    if destination.is_file() and destination.stat().st_size == asset["size"]:
        with destination.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() == expected:
                return
    part = destination.with_suffix(destination.suffix + ".part")
    part.unlink(missing_ok=True)
    digest = hashlib.sha256()
    size = 0
    with request(asset["browser_download_url"]) as response:
        final = urlparse(response.url)
        if final.scheme != "https" or final.hostname not in ALLOWED_DOWNLOAD_HOSTS:
            raise ValueError(f"unexpected asset redirect host: {response.url}")
        with part.open("wb") as output:
            while block := response.read(1 << 20):
                output.write(block)
                digest.update(block)
                size += len(block)
    if size != asset["size"] or digest.hexdigest() != expected:
        part.unlink(missing_ok=True)
        raise ValueError(f"GitHub asset bytes differ: {asset['name']}")
    part.replace(destination)


def prepare(tag, output):
    release = get_json(f"{API}/releases/tags/{tag}")
    assets = release_assets(release, tag)
    dist = output / tag
    dist.mkdir(parents=True, exist_ok=True)
    for name in sorted(assets):
        download(assets[name], dist / name)
    lines = (dist / "SHA256SUMS").read_bytes().decode("ascii").splitlines()
    commit_line = re.fullmatch(rf"commit ([a-f0-9]{{40}}) {re.escape(tag)}", lines[-1] if lines else "")
    if not commit_line or len(lines) != 14:
        raise ValueError(f"unexpected signed manifest shape for {tag}")
    commit = commit_line.group(1)
    query = urlencode({"event": "push", "head_sha": commit, "per_page": 10})
    runs = get_json(f"{API}/actions/workflows/release.yml/runs?{query}")
    matching = [r for r in runs.get("workflow_runs", []) if r.get("head_branch") == tag]
    if len(matching) != 1:
        raise ValueError(f"cannot identify original workflow run for {tag}")
    artifacts = get_json(f"{API}/actions/runs/{matching[0]['id']}/artifacts")
    run_id, artifact_id = select_handoff(tag, commit, runs, artifacts)
    plan = producer.batch(dist, tag, commit, run_id, artifact_id, producer.installer_key())
    plan_path = output / f"{tag}.json"
    plan_path.write_text(json.dumps(plan, indent=2) + "\n")
    print(json.dumps({"tag": tag, "commit": commit, "runId": run_id, "artifactId": artifact_id,
                      "files": len(plan["files"]), "manifestSha256": plan["manifestSha256"]}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("tags", nargs="*", default=["v2.1.5", "v2.1.6"])
    args = parser.parse_args()
    producer.workflow_contract(SCRIPTS.parent / ".github/workflows/release.yml")
    for tag in args.tags:
        if not re.fullmatch(r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", tag):
            parser.error(f"this migration helper accepts ordinary tags only: {tag}")
        prepare(tag, args.output)


if __name__ == "__main__":
    main()
