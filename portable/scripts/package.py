#!/usr/bin/env python3
"""Create a portable distribution, with a checksum and optional clean-entry test."""
from __future__ import annotations
import argparse
import gzip
import hashlib
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

ROOT=Path(__file__).resolve().parents[2]
SKIP={'.DS_Store','__pycache__','.git','.build','target','tests','.pytest_cache'}

def copy_tree(src:Path,dest:Path):
    for item in sorted(src.rglob('*')):
        relative=item.relative_to(src)
        if any(part in SKIP for part in relative.parts): continue
        if item.is_symlink():
            raise RuntimeError(f"Distribution must not contain symlinks: {relative}")
        if item.is_file():
            target=dest/relative
            target.parent.mkdir(parents=True,exist_ok=True)
            shutil.copy2(item,target)

def digest(p:Path): return hashlib.sha256(p.read_bytes()).hexdigest()

def package(platform_name:str,binary:Path,output:Path,verify:bool):
    # Both named downloads are specifically x86_64 builds; refuse accidentally mislabeled ARM.
    if platform.machine().lower() not in {'x86_64','amd64'}:
        raise RuntimeError(f"Native x64 package requires an x86_64 machine (got {platform.machine()})")
    if platform_name != {'Windows':'windows','Linux':'linux'}.get(platform.system()):
        raise RuntimeError("Package on the same OS as the executable")
    executable='PlusTune.exe' if platform_name=='windows' else 'PlusTune'
    name=f'PlusTune-{"Windows" if platform_name=="windows" else "Linux"}-x64'
    archive=output/(name+('.zip' if platform_name=='windows' else '.tar.gz'))
    output.mkdir(parents=True,exist_ok=True)
    guide=ROOT/'portable/README.md'
    if not guide.is_file(): raise FileNotFoundError("portable/README.md is required")
    with tempfile.TemporaryDirectory(prefix="plustune-package-") as td:
        stage=Path(td)/name;stage.mkdir()
        shutil.copy2(binary,stage/executable)
        (stage/executable).chmod(0o755)
        shutil.copy2(guide,stage/'README.md')
        shutil.copy2(ROOT/'THIRD_PARTY_NOTICES.md',stage/'THIRD_PARTY_NOTICES.md')
        copy_tree(ROOT/'bridge',stage/'bridge')
        # If capture has a portable-specific adapter, include its entire source-only kit.
        if (ROOT/'portable/bridge').is_dir():
            copy_tree(ROOT/'portable/bridge',stage/'portable'/'bridge')
        shutil.copy2(ROOT/'bridge/synthetic-step.csv',stage/'sample-step.csv')
        if platform_name=='windows':
            with zipfile.ZipFile(archive,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
                for f in sorted(stage.rglob('*')):
                    if f.is_file(): z.write(f,f.relative_to(stage.parent).as_posix())
        else:
            with archive.open('wb') as raw, gzip.GzipFile(filename='',fileobj=raw,mode='wb',mtime=0) as gz, tarfile.open(mode='w',fileobj=gz) as tar:
                for f in [stage,*sorted(stage.rglob('*'))]:
                    info=tar.gettarinfo(str(f),arcname=f.relative_to(stage.parent).as_posix())
                    info.uid=info.gid=0;info.uname=info.gname='root';info.mtime=0
                    info.mode=0o755 if f.is_dir() or os.access(f,os.X_OK) else 0o644
                    if f.is_file():
                        with f.open('rb') as content:tar.addfile(info,content)
                    else:tar.addfile(info)
        if verify:
            fresh=Path(td)/'extract';fresh.mkdir()
            if platform_name=='windows':
                with zipfile.ZipFile(archive) as z:
                    bad=z.testzip()
                    if bad: raise RuntimeError(f"Bad ZIP member: {bad}")
                    z.extractall(fresh)
            else:
                with tarfile.open(archive,'r:gz') as tar: tar.extractall(fresh,filter='data')
            clean=fresh/name
            assert digest(clean/executable)==digest(binary)
            for required in ['README.md','THIRD_PARTY_NOTICES.md','sample-step.csv','bridge/include/plustune_logger.hpp','bridge/examples/opcontrol.cpp']:
                assert (clean/required).is_file(),required
            if platform_name=='linux':
                assert os.access(clean/executable,os.X_OK),"Executable bit not preserved"
            subprocess.run([str(clean/executable),'--self-test'],cwd=clean,check=True,timeout=60)
            subprocess.run([os.sys.executable,str(ROOT/'portable/scripts/verify_http.py'),str(clean/executable)],cwd=clean,check=True,timeout=60)
            subprocess.run([os.sys.executable,str(ROOT/'portable/scripts/verify_capture.py'),str(clean/executable)],cwd=clean,check=True,timeout=60)
    s=digest(archive); checksum=output/(name+'-SHA256SUMS.txt')
    checksum.write_text(f'{s}  {archive.name}\n',encoding='ascii')
    assert digest(archive)==s
    print(f'{archive.name}: {archive.stat().st_size} bytes, SHA256 {s}',flush=True)
    
if __name__=='__main__':
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--platform',choices=['windows','linux'],required=True)
    ap.add_argument('--binary',type=Path,required=True)
    ap.add_argument('--output',type=Path,required=True)
    ap.add_argument('--verify',action='store_true')
    args=ap.parse_args();package(args.platform,args.binary.resolve(strict=True),args.output.resolve(),args.verify)
