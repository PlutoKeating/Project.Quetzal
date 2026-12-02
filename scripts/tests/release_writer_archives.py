"""Final local-only acceptance: import the two ORIGINAL production-signed archives, then read all 30 objects."""
import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import subprocess
import sys
from urllib.parse import urlsplit


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for slot in ('stable', 'preview'):
        parser.add_argument(slot + '_plan', type=Path)
        parser.add_argument(slot + '_dist', type=Path)
    args = parser.parse_args()
    origin = urlsplit(os.environ['GLEANIT_WRITER_ORIGIN'])
    if origin.hostname != '127.0.0.1' or not origin.port or origin.geturl() != f'http://127.0.0.1:{origin.port}':
        parser.error('requires a fresh local acceptance Worker and private local R2')
    conn = http.client.HTTPConnection('127.0.0.1', origin.port, timeout=180)

    def get(path):
        conn.request('GET', path)
        res = conn.getresponse()
        if res.status != 200:
            raise SystemExit(f'{path}: HTTP {res.status}')
        return res

    if json.load(get('/api/releases')) != []:
        parser.error('requires empty initialized local channels')
    for slot, version in [('stable', 'v2.1.5'), ('preview', 'v2.1.6')]:
        path = getattr(args, slot + '_plan')
        dist = getattr(args, slot + '_dist')
        plan = json.loads(path.read_text())
        if plan['version'] != version:
            parser.error(f'{slot}: expected {version}')
        subprocess.run([sys.executable, Path(__file__).resolve().parents[1]/'release_writer.py',
                        'publish', path, dist], check=True)
    slots = json.load(get('/api/releases'))
    if [(s['channel'], s['tag_name'], s['sequence']) for s in slots] != [('stable','v2.1.5',1),('preview','v2.1.6',2)]:
        raise SystemExit('unexpected first migration channel sequence')
    for slot in slots:
        chan, version = slot['channel'], slot['tag_name']
        plan = json.loads(getattr(args, chan + '_plan').read_text())
        if len(slot['assets']) != 15 or {a['name'] for a in slot['assets']} != {f['name'] for f in plan['files']}:
            raise SystemExit(f'{version}: public inventory mismatch')
        for f in plan['files']:
            h, size = hashlib.sha256(), 0
            res = get(f"/dl/{version}/{f['name']}")
            while block := res.read(1 << 20):
                size += len(block)
                h.update(block)
            if size != f['size'] or h.hexdigest() != f['sha256']:
                raise SystemExit(f"{version}/{f['name']}: public object mismatch")
        print(json.dumps(dict(version=version, channel=chan, commit=plan['sourceCommit'],
                              generation=slot['generation'], sequence=slot['sequence'], verifiedObjects=15,
                              manifestSha256=plan['manifestSha256'])))


if __name__ == '__main__':
    main()
