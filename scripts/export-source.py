"""Package only the Git snapshot reviewed by check-public.mjs."""
from pathlib import Path
import hashlib
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parent.parent

def export():
    def git(*args):
        return subprocess.check_output(['git', *args], cwd=ROOT)
    if Path(git('rev-parse', '--show-toplevel').decode().strip()).resolve() != ROOT:
        raise RuntimeError('Run this script in the project repository.')
    tree = git('write-tree').decode().strip()
    subprocess.run(['node', 'scripts/check-public.mjs'], cwd=ROOT, check=True)
    if git('write-tree').decode().strip() != tree:
        raise RuntimeError('Index changed during verification.')
    dest = ROOT / 'artifacts' / 'nexus-echo-source.zip'
    dest.parent.mkdir(exist_ok=True)
    subprocess.run(['git', 'archive', '--format=zip', '--prefix=nexus-echo/',
                    '--output='+str(dest), tree], cwd=ROOT, check=True)
    with zipfile.ZipFile(dest) as archive:
        if archive.testzip() is not None:
            raise RuntimeError('ZIP verification failed')
    print(dest, hashlib.sha256(dest.read_bytes()).hexdigest())

if __name__ == '__main__':
    export()
