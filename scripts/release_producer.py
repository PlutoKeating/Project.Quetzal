"""Consume the verified tag run's immutable bundle. Never build, sign or select channels."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile


ROLES = ('linux-x64.tar.gz linux-arm64.tar.gz hub-linux-x64 hub-linux-arm64 '
         'linux-desktop-x64.tar.gz web.tar.gz windows-x64-Setup.exe windows-x64.zip '
         'windows-x64-full.nupkg windows-arm64-Setup.exe windows-arm64.zip '
          'windows-arm64-full.nupkg dsh-bundle.tgz').split()


def workflow_contract(path):
    """Validate the signed-bundle handoff without depending on a YAML package."""
    text = Path(path).read_text()

    def job(name):
        found = re.search(rf'^  {re.escape(name)}:\n', text, re.M)
        if not found:
            raise ValueError(f'missing workflow job: {name}')
        end = re.search(r'^  [A-Za-z0-9_-]+:\n', text[found.end():], re.M)
        return text[found.start():found.end() + end.start()] if end else text[found.start():]

    publishers = ['publish-github', 'publish-r2']
    blocks = {name: job(name) for name in publishers}
    needs = {}
    artifact = '${{ needs.sign.outputs.artifact_id }}'
    for name, block in blocks.items():
        match = re.search(r'^    needs:\s*([^\n]+)$', block, re.M)
        if not match or match.group(1).strip() != 'sign':
            raise ValueError(f'{name} must depend only on sign')
        needs[name] = 'sign'
        if f'artifact-ids: {artifact}' not in block or 'digest-mismatch: error' not in block:
            raise ValueError(f'{name} must consume the sealed sign artifact by numeric ID')
    if 'contents: write' not in blocks['publish-github'] or 'environment:' in blocks['publish-github']:
        raise ValueError('GitHub archive permissions or independence changed')
    environment = re.search(r'^    environment:\s*([^\n]+)$', blocks['publish-r2'], re.M)
    if not environment or environment.group(1).strip() != 'gleanit-official-release':
        raise ValueError('R2 publisher must use the protected release environment')
    if 'contents: read' not in blocks['publish-r2'] or 'GLEANIT_PUBLISH_TOKEN' not in blocks['publish-r2']:
        raise ValueError('R2 publisher capability boundary changed')
    sign = job('sign')
    offline_gate = 'python3 -B scripts/tests/public_release_archives_test.py -v' in sign
    if not offline_gate:
        raise ValueError('sign job must enforce the offline release workflow contract')
    return dict(publishers=publishers, needs=needs,
                artifact_output='needs.sign.outputs.artifact_id',
                r2_environment=environment.group(1).strip(), offline_gate=offline_gate)


def installer_key():
    installer = Path(__file__).with_name('install.sh').read_text()
    raw, = re.findall(r'^RELEASE_PUBKEY="([A-Za-z0-9_-]{43})"$', installer, re.M)
    return bytes.fromhex('302a300506032b6570032100') + base64.urlsafe_b64decode(raw + '=')


def inventory(dist, tag, signed):
    number = r'(?:0|[1-9][0-9]*)'
    ident = rf'(?:{number}|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)'
    if not re.fullmatch(rf'v{number}\.{number}\.{number}(?:-{ident}(?:\.{ident})*)?', tag):
        raise ValueError('invalid release tag')
    names = {f'quetzalcoatl-{tag[1:]}-{role}' for role in ROLES}
    paths = sorted(dist.iterdir())
    if ({p.name for p in paths} != (names | {'SHA256SUMS', 'SHA256SUMS.sig'} if signed else names) or
            any(p.is_symlink() or not p.is_file() or not p.stat().st_size for p in paths)):
        raise ValueError('invalid release inventory: missing, unexpected or empty file')
    return names, paths


def batch(dist, tag, commit, run_id, artifact_id, public_der):
    """Verify the signed bytes before describing any local file to either destination."""
    if not (re.fullmatch('[0-9a-f]{40}', commit)
            and all(re.fullmatch('[1-9][0-9]*', n) for n in (run_id, artifact_id))):
        raise ValueError('invalid batch identity')
    names, paths = inventory(dist, tag, signed=True)
    with tempfile.TemporaryDirectory() as tmp:
        key, sig = Path(tmp)/'public.der', Path(tmp)/'signature'
        key.write_bytes(public_der)
        sig.write_bytes(base64.b64decode((dist/'SHA256SUMS.sig').read_bytes(), validate=True))
        verify = subprocess.run(['openssl', 'pkeyutl', '-verify', '-pubin', '-keyform', 'DER', '-inkey', key,
                                 '-rawin', '-in', dist/'SHA256SUMS', '-sigfile', sig], capture_output=True)
        if verify.returncode: raise ValueError('invalid manifest signature')
    files, expected = [], []
    for p in paths:
        with p.open('rb') as f:
            digest = hashlib.file_digest(f, 'sha256').hexdigest()
        files.append(dict(key=f'files/{tag}/{p.name}', name=p.name, size=p.stat().st_size, sha256=digest))
        if p.name in names: expected.append(f'{digest}  {p.name}')
        if p.name == 'SHA256SUMS': manifest_digest = digest
    # Manifest order is not semantic (signer's locale); duplicates, extra records and CRLF are.
    lines = (dist/'SHA256SUMS').read_bytes().decode('ascii').split('\n')
    if lines[-2:] != [f'commit {commit} {tag}', ''] or sorted(lines[:-2]) != sorted(expected):
        raise ValueError('signed inventory does not match this tag, commit and payload')
    return dict(schemaVersion=1, product='gleanit', version=tag, sourceCommit=commit, runId=run_id,
                artifactId=artifact_id, manifestSha256=manifest_digest, files=files)


def archive(gh, dist, intent):
    tag = intent['version']
    def view(): return json.loads(gh('release', 'view', tag, '--json', 'apiUrl,tagName'))
    try:
        release = view()
    except subprocess.CalledProcessError as exc:
        if exc.stderr.strip() != 'release not found': raise
        prerelease = ['--prerelease'] if '-' in tag else []
        gh('release', 'create', tag, '--verify-tag', '--draft', '--title', f'GleanIt {tag[1:]}',
           '--notes-file', 'RELEASE_NOTES.md', *prerelease)
        release = view()
    release_id = release['apiUrl'].rsplit('/', 1)[-1]
    if release['tagName'] != tag or not re.fullmatch('[1-9][0-9]*', release_id):
        raise ValueError('unexpected GitHub release identity')
    expected = {f['name']: f for f in intent['files']}

    def inventory():
        remote = json.loads(gh('api', 'repos/{owner}/{repo}/releases/' + release_id))
        if (remote['tag_name'] != tag or str(remote['id']) != release_id or type(remote['draft']) is not bool
                or not isinstance(remote['assets'], list)):
            raise ValueError('unexpected GitHub release inventory')
        missing = expected.copy()
        for asset in remote['assets']:
            f = missing.pop(asset['name'], None)
            if (not f or asset['state'] != 'uploaded' or asset['size'] != f['size']
                    or asset.get('digest') != 'sha256:' + f['sha256']):
                raise ValueError(f"release {release_id}: conflicting asset {asset['name']}; refusing replacement")
        return missing, remote['draft']

    missing, _ = inventory()
    for name in missing:
        gh('release', 'upload', tag, str(dist/name))  # default refuses to overwrite
    missing, draft = inventory()
    if missing: raise ValueError(f'release {release_id}: uploads not confirmed')
    if draft:
        gh('release', 'edit', tag, '--draft=false')
        if inventory() != ({}, False): raise ValueError('published release not confirmed')


def main():
    p = argparse.ArgumentParser(description=__doc__)
    targets = p.add_subparsers(dest='target', required=True)
    for target in ['inventory', 'github', 'r2-plan']:
        sub = targets.add_parser(target)
        sub.add_argument('dist', type=Path)
        sub.add_argument('--tag', required=True)
        if target != 'inventory':
            for name in ('commit', 'run-id', 'artifact-id'): sub.add_argument('--' + name, required=True)
    a = p.parse_args()
    if a.target == 'inventory':
        inventory(a.dist, a.tag, signed=False)
        return
    intent = batch(a.dist, a.tag, a.commit, a.run_id, a.artifact_id, installer_key())
    if a.target == 'r2-plan':
        print(json.dumps(intent, indent=2))  # local writer input, never a published receipt
    else:
        def gh(*args):
            result = subprocess.run(['gh', *args], text=True, capture_output=True)
            result.check_returncode()
            return result.stdout
        archive(gh, a.dist, intent)


if __name__ == '__main__': main()
