"""Offline producer/consumer tests: no GitHub token, bucket or production key."""
import base64
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'scripts'))
import release_producer as producer

TAG = 'v2.1.0'
SHA = 'ab' * 20


class ProducerTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dist = Path(tmp.name) / 'dist'
        self.dist.mkdir()
        # The actual packaging steps make these 13 payloads. Only their bytes are synthetic.
        for role in ('linux-x64.tar.gz linux-arm64.tar.gz hub-linux-x64 hub-linux-arm64 '
                     'linux-desktop-x64.tar.gz web.tar.gz windows-x64-Setup.exe windows-x64.zip '
                     'windows-x64-full.nupkg windows-arm64-Setup.exe windows-arm64.zip '
                     'windows-arm64-full.nupkg dsh-bundle.tgz').split():
            (self.dist / ('quetzalcoatl-2.1.0-' + role)).write_bytes(role.encode())
        key = Path(tmp.name) / 'test.pem'
        subprocess.run(['openssl', 'genpkey', '-algorithm', 'ed25519', '-out', key], check=True)
        self.der = subprocess.check_output(['openssl', 'pkey', '-in', key, '-pubout', '-outform', 'DER'])
        subprocess.run(['bash', ROOT/'scripts/gen-sums.sh', self.dist, '--key', key, '--tag', TAG,
                        '--commit', SHA], check=True, stdout=subprocess.DEVNULL)

    def batch(self, commit=SHA):
        return producer.batch(self.dist, TAG, commit, '123', '456', self.der)

    def test_writer_handoff(self):
        intent = self.batch()
        self.assertEqual((intent['product'], intent['artifactId'], intent['runId']), ('gleanit', '456', '123'))
        self.assertEqual(intent['manifestSha256'], hashlib.sha256((self.dist/'SHA256SUMS').read_bytes()).hexdigest())
        self.assertEqual(len(intent['files']), 15)
        for f in intent['files']:
            data = (self.dist/f['name']).read_bytes()
            self.assertEqual((f['key'], f['size'], f['sha256']),
                             (f'files/{TAG}/{f["name"]}', len(data), hashlib.sha256(data).hexdigest()))

    def test_adapter_cli_only_trusts_adjacent_installers_public_key(self):
        script = self.dist.parent/'release_producer.py'
        args = ['python3', '-B', script, 'r2-plan', self.dist, '--tag', TAG, '--commit', SHA,
                '--run-id', '123', '--artifact-id', '456']
        shutil.copyfile(ROOT/'scripts/release_producer.py', script)
        installer = script.with_name('install.sh')
        shutil.copyfile(ROOT/'scripts/install.sh', installer)
        refused = subprocess.run(args, capture_output=True, text=True)
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn('invalid manifest signature', refused.stderr)
        test_pub = base64.urlsafe_b64encode(self.der[-32:]).decode().rstrip('=')
        installer.write_text(f'RELEASE_PUBKEY="{test_pub}"\n')
        self.assertEqual(json.loads(subprocess.check_output(args)), self.batch())

    def test_unsigned_build_inventory_rejects_missing_asset(self):
        (self.dist/'SHA256SUMS').unlink()
        (self.dist/'SHA256SUMS.sig').unlink()
        args = ['python3', '-B', ROOT/'scripts/release_producer.py', 'inventory', self.dist, '--tag', TAG]
        subprocess.run(args, check=True)
        next(self.dist.glob('*.zip')).unlink()
        self.assertNotEqual(subprocess.run(args, capture_output=True).returncode, 0)

    def test_wrong_commit_extra_file_tampered_asset_and_signature(self):
        with self.assertRaises(ValueError): self.batch('1' * 40)
        extra = self.dist/'.unexpected'
        extra.touch()
        with self.assertRaises(ValueError): self.batch()
        extra.unlink()
        asset = next(self.dist.glob('*.zip'))
        old = asset.read_bytes()
        asset.write_bytes(b'changed')
        with self.assertRaises(ValueError): self.batch()
        asset.write_bytes(old)
        (self.dist/'SHA256SUMS.sig').write_bytes(base64.b64encode(bytes(64)))
        with self.assertRaises(ValueError): self.batch()

    def test_resume_github_without_replacing_any_asset(self):
        intent = self.batch()
        assets = []
        draft = True
        exists = False
        mutations = []
        def gh(*args):
            nonlocal draft, exists
            if args[:2] == ('release', 'view'):
                if not exists: raise subprocess.CalledProcessError(1, args, stderr='release not found\n')
                return '{"apiUrl":"https://api.github.com/repos/example/test/releases/1","tagName":"v2.1.0"}'
            if args[0] == 'api':
                return json.dumps(dict(id=1, tag_name=TAG, draft=draft, assets=assets))
            mutations.append(args)
            if args[:2] == ('release', 'create'):
                self.assertIn('--draft', args)
                self.assertIn('--verify-tag', args)
                exists = True
            elif args[:2] == ('release', 'upload'):
                self.assertEqual(len(args), 4)  # no replacement flags
                path = Path(args[3])
                self.assertNotIn(path.name, [a['name'] for a in assets])
                assets.append(dict(name=path.name, digest='sha256:'+hashlib.sha256(path.read_bytes()).hexdigest(),
                                   size=path.stat().st_size, state='uploaded'))
                if len(assets) == 2: raise OSError('lost reply after upload')
            elif args == ('release', 'edit', TAG, '--draft=false'): draft = False
            else: self.fail(f'unexpected mutation: {args}')
        with self.assertRaises(OSError): producer.archive(gh, self.dist, intent)
        assets[0]['state'] = 'starter'
        with self.assertRaises(ValueError): producer.archive(gh, self.dist, intent)
        self.assertEqual(len(mutations), 3)
        assets[0]['state'] = 'uploaded'
        producer.archive(gh, self.dist, intent)
        self.assertEqual(len(assets), 15)
        self.assertFalse(draft)
        mutations.clear()
        producer.archive(gh, self.dist, intent)
        self.assertFalse(mutations)
        assets[-1]['digest'] = 'sha256:' + '0'*64
        with self.assertRaises(ValueError): producer.archive(gh, self.dist, intent)
        self.assertFalse(mutations)


if __name__ == '__main__': unittest.main()
