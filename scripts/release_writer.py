"""Transport release_producer.py r2-plan output to the same GleanIt API. No rebuild/sign/archive."""
import argparse
import base64
import http.client
import json
import os
from pathlib import Path
import re
from urllib.parse import urlsplit


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='op', required=True)
    publish = commands.add_parser('publish')
    publish.add_argument('plan', type=Path)
    publish.add_argument('dist', type=Path)
    for op in ('withdraw', 'gc'):
        commands.add_parser(op).add_argument('tag')
    args = parser.parse_args()
    origin = urlsplit(os.environ['GLEANIT_WRITER_ORIGIN'])
    if origin.geturl() == 'https://gleanit.plutokeating.beer':
        conn = http.client.HTTPSConnection(origin.hostname, timeout=180)
    elif (origin.scheme == 'http' and origin.hostname == '127.0.0.1' and origin.port and
          origin.geturl() == f'http://127.0.0.1:{origin.port}'):
        conn = http.client.HTTPConnection(origin.hostname, origin.port, timeout=180)
    else:
        parser.error('expected official HTTPS origin or explicit local test port')
    token = os.environ['GLEANIT_' + args.op.upper() + '_TOKEN']
    if not re.fullmatch(r'[A-Za-z0-9_-]{43}', token):
        parser.error('expected dedicated 32-byte base64url capability')
    if args.op == 'publish':
        raw = args.plan.read_bytes()
        plan = json.loads(raw)
        version = plan['version']
    else:
        version = args.tag
    if not re.fullmatch(r'v[0-9A-Za-z.\-]{1,127}', version):
        parser.error('invalid tag path')

    def request(method, op, body=None, extra=None, suffix=''):
        path = '/api/distribution/v1/writer/' + op + '/' + version + suffix
        conn.request(method, path, body=body, headers={'Authorization': 'Bearer ' + token, **(extra or {})})
        res = conn.getresponse()  # no redirects, no proxy environment, no credential forwarding
        data = res.read(8192)
        if res.status != 200:
            raise SystemExit(f'{method} {path}: HTTP {res.status}; no release success acknowledged')
        return json.loads(data)

    if args.op != 'publish':
        print(json.dumps(request('POST', args.op)))
        return
    state = request('POST', 'begin', raw, {
        'Content-Type': 'application/json',
        'X-Release-Sums': base64.b64encode((args.dist/'SHA256SUMS').read_bytes()).decode(),
        'X-Release-Signature': (args.dist/'SHA256SUMS.sig').read_bytes().decode('ascii'),
    })
    if state['active'] is False:
        for file in plan['files']:
            name = file['name']
            if name in ('SHA256SUMS', 'SHA256SUMS.sig'):
                continue
            if not re.fullmatch(r'quetzalcoatl-[A-Za-z0-9.\-]+', name):
                parser.error('invalid asset path')
            path = args.dist/name
            if path.is_symlink() or not path.is_file() or path.stat().st_size != file['size']:
                parser.error('artifact changed: ' + name)
            with path.open('rb') as stream:
                request('PUT', 'file', stream, {'Content-Length': str(file['size'])}, '/' + name)
    result = request('POST', 'commit')
    if not (result.get('active') is True or (result.get('preview') or {}).get('version') == version):
        raise SystemExit('missing commit acknowledgement')
    print(json.dumps({'version': version, 'artifactId': plan['artifactId'], 'generation': result['generation']}), flush=True)
    print(json.dumps(request('POST', 'clean')))  # separate acknowledgement; failure does not roll back channels


if __name__ == '__main__':
    main()
