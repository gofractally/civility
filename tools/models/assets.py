#!/usr/bin/env python3
"""Restore model and runtime bytes by pinned URL and SHA-256; no inference occurs here."""
from pathlib import Path
import argparse
import hashlib
import json
import os
import subprocess
import tempfile

TOOLS=Path(__file__).resolve().parent
ASSETS=json.loads((TOOLS/'assets.json').read_text())

def verified(asset,path):
    if not path.is_file() or path.stat().st_size!=asset['size']:
        return False
    digest=hashlib.sha256()
    with path.open('rb') as fd:
        for block in iter(lambda:fd.read(1<<20),b''):
            digest.update(block)
    return digest.hexdigest()==asset['sha256']

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check',action='store_true',help='Read and verify existing files, without downloading')
    parser.add_argument('--comparison',type=Path,help='Only fetch the optional guard model to this scratch folder')
    parser.add_argument('--models',default=TOOLS.parent.parent/'models',type=Path)
    options=parser.parse_args()
    root=options.comparison or options.models
    for asset in ASSETS:
        if (asset['group']=='comparison') != bool(options.comparison):
            continue
        path=root/asset['path']
        if not verified(asset,path):
            if options.check:raise SystemExit('Missing or changed asset '+asset['path'])
            if path.exists():raise SystemExit('Unexpected existing file '+asset['path'])
            path.parent.mkdir(exist_ok=True,parents=True)
            with tempfile.TemporaryDirectory(dir=path.parent) as td:
                work=Path(td)/'part'
                subprocess.run(['curl','--proto','=https','--proto-redir','=https','--fail',
                                '--show-error','--location','--retry','3','--max-time','1800',
                                '-o',str(work),asset['url']],check=True)
                if not verified(asset,work):raise SystemExit('Integrity check failed '+asset['path'])
                os.replace(work,path)
        print('Verified',asset['path'])
if __name__=='__main__':main()
