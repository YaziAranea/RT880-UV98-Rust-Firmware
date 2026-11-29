"""Seal the reviewed UART observer build; no device access."""
import argparse
import hashlib
import json
from pathlib import Path
import zipfile

from export_diagnostic_image import export as export_application

ROOT = Path(__file__).resolve().parent.parent
def sha(path): return hashlib.sha256(path.read_bytes()).hexdigest()

# The legacy out-of-tree directory predates tools/boot-log. Only the known
# observer tools may be used from it; text checkouts can have CRLF or LF.
LEGACY_CAPTURE_HASHES = {
    'capture_boot_log.py': '6a57f0522f762462a3a3f019e49e68954f6f78e1a3ebe63213be8d03ea8aa62f',
    'test_capture_boot_log.py': '27617b4a624fe1d6c5c3309cc6899bbe2971e06bbb18aac6aee97c65400a25ae',
    'BOOT-LOG-CAPTURE-RU.txt': 'a1a5b1d92017ca647cd30ee30643c609b9471337a297389f02a7f618ff801768',
}


def capture_files(root):
    directory = root / 'tools/boot-log'
    legacy = not directory.exists()
    if legacy:
        directory = root.parent / 'live-hardware'
    files = {}
    for name, expected in LEGACY_CAPTURE_HASHES.items():
        data = (directory / name).read_bytes()
        if legacy and hashlib.sha256(data.replace(b'\r\n', b'\n')).hexdigest() != expected:
            raise ValueError(f'Legacy capture tool mismatch: {name}')
        files[name] = data
    return files


def package(folder, root=ROOT):
    folder = folder.resolve()
    audit=json.loads((folder/'linked-audit.json').read_text(encoding='utf-8'))
    capture=json.loads((folder/'capture-integration.json').read_text(encoding='utf-8'))
    layout=json.loads((folder/'image/image-layout.json').read_text(encoding='utf-8'))
    verification=json.loads((folder/'verification.json').read_text(encoding='utf-8-sig'))
    elf=folder/'image/UV98-uart-probe-0.1.2.elf'
    binary=folder/'image/UV98-uart-probe-0.1.2.bin'
    if not audit['passed'] or not capture['passed'] or verification['status']!='passed':
        raise ValueError('Build/audits failed')
    if not sha(elf)==layout['elf_sha256']==audit['elf_sha256']==capture['elf_sha256']:
        raise ValueError('ELF evidence mismatch')
    if sha(binary)!=layout['bin_sha256'] or sha(folder/'linked-audit.json')!=capture['source_report_sha256']:
        raise ValueError('BIN/audit evidence mismatch')
    expected_image, _ = export_application(elf.read_bytes())
    if binary.read_bytes() != expected_image:
        raise ValueError('BIN differs from the load segments of the audited ELF')
    capture_data = capture_files(root)
    private_fixture = root / 'crates/calibration/tests/fixtures/uv98-plus-stock-1.16.bin'
    sources = [p for name in ('crates','apps','firmware','firmware-diagnostic','firmware-uart-probe',
                              'tools','research','reference','.cargo')
               for p in (root/name).rglob('*')
               if p.is_file() and p != private_fixture and '__pycache__' not in p.parts and p.suffix!='.pyc']
    sources += [p for p in root.iterdir() if p.is_file() and p.suffix in ('.toml','.lock','.ps1','.txt')]
    capture_paths = {'tools/boot-log/' + name for name in capture_data}
    with zipfile.ZipFile(folder/'source.zip','x',zipfile.ZIP_DEFLATED,compresslevel=9) as z:
        for path in sorted(sources):
            member = path.relative_to(root).as_posix()
            if member not in capture_paths:
                z.write(path, member)
        for name, data in capture_data.items():
            z.writestr('tools/boot-log/'+name, data)
        source_count = len(z.infolist())
    (folder/'capture').mkdir()
    for name, data in capture_data.items():
        with (folder/'capture'/name).open('xb') as out: out.write(data)
    with (folder/'README-RU.txt').open('xb') as out: out.write((root/'firmware-uart-probe/README-RU.txt').read_bytes())
    manifest={'kind':'uart_observer_application_build','version':'0.1.2',
              'source_files':source_count,'device_accessed_during_build':False,
              'files':[{'path':p.relative_to(folder).as_posix(),'bytes':p.stat().st_size,'sha256':sha(p)}
                       for p in sorted(folder.rglob('*')) if p.is_file()]}
    with (folder/'manifest.json').open('x',encoding='utf-8') as out: json.dump(manifest,out,indent=2)
    archive=Path(str(folder)+'.zip')
    with zipfile.ZipFile(archive,'x',zipfile.ZIP_DEFLATED,compresslevel=9) as z:
        for path in sorted(folder.rglob('*')):
            if path.is_file(): z.write(path,path.relative_to(folder).as_posix())
    with zipfile.ZipFile(archive) as z:
        if z.testzip(): raise ValueError('ZIP integrity failed')
        for item in manifest['files']:
            if hashlib.sha256(z.read(item['path'])).hexdigest()!=item['sha256']: raise ValueError('ZIP file mismatch')
    with Path(str(archive)+'.sha256').open('x',encoding='ascii') as out: out.write(sha(archive)+'  '+archive.name+'\n')
    return {'archive':str(archive),'sha256':sha(archive),'source_files':source_count}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('build_directory', type=Path)
    args = parser.parse_args()
    print(json.dumps(package(args.build_directory), indent=2))


if __name__ == '__main__':
    main()
