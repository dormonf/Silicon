"""Run Sparkle against a loopback feed with isolated app IDs and a disposable key."""
import base64
import functools
import http.server
import os
import pathlib
import plistlib
import subprocess
import sys
import tempfile
import threading
import time
import uuid

Path = pathlib.Path
run = subprocess.check_output


def wait_for(predicate, log):
    for _ in range(240):
        if predicate():
            return
        time.sleep(.25)
    raise RuntimeError(log.read_text())


def certificate(root, name):
    """Make a release-style identity in a throwaway keychain outside the search list."""
    chain = root / (name + '.keychain')
    env = dict(os.environ, SILICON_SIGN_CERTIFICATE=str(root / (name + '.crt')))
    tool = 'packaging/macos/signing.sh'
    run(['security', 'create-keychain', '-p', 'fixture', chain])
    run([tool, 'create', chain], env=env)
    run(['security', 'set-key-partition-list', '-S', 'apple-tool:,apple:', '-s', '-k', 'fixture', chain],
        stderr=subprocess.DEVNULL)
    sha = run([tool, 'identity'], env=env, text=True).strip()

    def keeps_access(app, ident):
        return subprocess.run([tool, 'verify', app, ident], env=env, capture_output=True).returncode == 0
    return ['--keychain', chain, '--sign', sha], keeps_access


def requirement(app):
    """The rule macOS stores with a Screen Recording grant."""
    text = run(['codesign', '-d', '-r-', app], stderr=subprocess.DEVNULL, text=True)
    return text.split('designated => ', 1)[1].splitlines()[0]


def satisfies(app, rule):
    return subprocess.run(['codesign', '--verify', '-R=' + rule, app], capture_output=True).returncode == 0


ADHOC = ['--sign', '-']


def test(root, url, signer, key, public, damaged, signing, stable):
    folder = root / uuid.uuid4().hex
    folder.mkdir()
    ident = 'org.silicon.fixture.' + folder.name
    log = folder / 'update.log'
    app = folder / 'Silicon.app'
    new = folder / 'next/Silicon.app'
    info = 'Contents/Info.plist'
    for build, bundle in [(3, app), (4, new)]:
        source = sys.argv[2] if len(sys.argv) > 2 and build == 3 else 'target/release/Silicon.app'
        run(['ditto', source, bundle])
        plist = plistlib.loads((bundle / info).read_bytes())
        plist.update(CFBundleIdentifier=ident, CFBundleVersion=str(build),
                     CFBundleShortVersionString='1.1.' + str(build+4),
                     SiliconReleaseTag=f'macos-v1.1.{build+4}-preview.1',
                     SUFeedURL=url + '/appcast.xml', SUPublicEDKey=public,
                     SUEnableAutomaticChecks=True, SUAutomaticallyUpdate=True)
        (bundle / info).write_bytes(plistlib.dumps(plist))
        run(['codesign', '--force', *signing[build - 3], bundle])
    granted = requirement(app)
    assert satisfies(app, granted)
    archive = root / 'web/Silicon.dmg'
    run(['hdiutil', 'create', '-quiet', '-ov', '-srcfolder', new.parent, '-format', 'UDZO', archive])
    feed = root / 'web/appcast.xml'
    if feed.exists():
        feed.unlink()
    run([signer.with_name('generate_appcast'), '--ed-key-file', key,
         '--download-url-prefix', url + '/', '--maximum-deltas', '0', root/'web'])
    run([signer, '--ed-key-file', key, '--verify', feed])
    if damaged == 'archive':
        data = bytearray(archive.read_bytes())
        data[len(data)//2] ^= 1
        archive.write_bytes(data)
    if damaged == 'feed':
        feed.write_bytes(feed.read_bytes().replace(b'<title>', b'<title>Altered '))
    run(['defaults','write',ident,'Marker','preserve'])
    # A check two hours ago must not hold back the next one until tomorrow.
    run(['defaults','write',ident,'SUHasLaunchedBefore','-bool','true'])
    run(['defaults','write',ident,'SULastCheckTime','-date',
         time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(time.time() - 7200))])
    with log.open('w') as out:
        process = subprocess.Popen([app / 'Contents/MacOS/Silicon'], stdout=out, stderr=out)
    try:
        ready = 'Silicon update ready on quit'
        wait_for(lambda: ready in log.read_text() or 'Silicon update stopped' in log.read_text(), log)
        print(log.read_text(), flush=True)
        assert (ready in log.read_text()) == (not damaged)
        assert ('Silicon update offered: 1.1.8' in log.read_text()) == (not damaged)
        run(['osascript','-l','JavaScript','-e',
             f'ObjC.import("AppKit"); $.NSRunningApplication.runningApplicationWithProcessIdentifier({process.pid}).terminate'])
        process.wait(timeout=15)
        if damaged:
            expected = '(1000)' if damaged == 'feed' else '(4005)'
            assert expected in log.read_text()
        if not damaged:
            wait_for(lambda: (app/info).exists() and plistlib.loads((app/info).read_bytes())['CFBundleVersion']=='4', log)
            assert (app/info).read_bytes() == (new/info).read_bytes()
            exe = 'Contents/MacOS/Silicon'
            assert (app/exe).read_bytes() == (new/exe).read_bytes()
            run([app/'Contents/MacOS/SiliconStudio', '--self-test'])
            # Stable signing must satisfy the old grant. Leaving ad hoc signing cannot.
            assert satisfies(app, granted) == stable
        else:
            assert plistlib.loads((app/info).read_bytes())['CFBundleVersion']=='3'
        run(['codesign','--verify','--deep','--strict',app])
        assert run(['defaults','read',ident,'Marker'],text=True).strip() == 'preserve'
        print('PASS', 'rejected modified '+damaged if damaged else 'installed 3 -> 4 on quit, '
              + ('same' if stable else 'new') + ' permission identity')
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=5)
        run(['defaults','delete',ident])


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    (root/'web').mkdir()
    key = root/'key'
    private = run(['openssl','genpkey','-algorithm','Ed25519','-outform','DER'])
    key.write_bytes(base64.b64encode(private[-32:]))
    public = base64.b64encode(run(['openssl','pkey','-inform','DER','-pubout','-outform','DER'], input=private)[-32:]).decode()
    handler = functools.partial(http.server.SimpleHTTPRequestHandler,directory=str(root/'web'))
    with http.server.ThreadingHTTPServer(('127.0.0.1',0),handler) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        url = 'http://127.0.0.1:' + str(server.server_port)
        release, keeps_access = certificate(root, 'release')
        other, _ = certificate(root, 'other')
        probe = root / 'probe/Silicon.app'
        probe.parent.mkdir()
        run(['ditto', 'target/release/Silicon.app', probe])
        for identity, expected in [(release, True), (other, False), (ADHOC, False)]:
            run(['codesign', '--force', *identity, probe])
            assert keeps_access(probe, 'com.github.gunter1235.silicon') == expected
        print('PASS release check accepts only the release certificate')
        for damage, signing, stable in [('', [ADHOC, release], False), ('', [release, release], True),
                                        ('feed', [release, release], True),
                                        ('archive', [release, release], True)]:
            test(root, url, Path(sys.argv[1]), key, public, damage, signing, stable)
