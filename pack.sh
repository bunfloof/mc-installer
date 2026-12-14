#!/bin/sh
# builds dist/com_foxomy_minecraft.c7s.zip, upload it under Admin -> Extensions or drop it in the panel's build/extensions folder
set -e
cd "$(dirname "$0")"
mkdir -p dist
python3 -I - <<'PY'
import os, zipfile
out = 'dist/com_foxomy_minecraft.c7s.zip'
skip_dirs = {'node_modules', 'dist', '.git', 'target', '__pycache__'}
skip_files = {'tsconfig.tsbuildinfo'}
with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
    z.write('Metadata.toml')
    for top in ('backend', 'frontend'):
        for root, dirs, files in os.walk(top):
            dirs[:] = sorted(d for d in dirs if d not in skip_dirs)
            z.write(root, root + '/') # the panel needs the folder entries themselves
            for name in sorted(files):
                if name not in skip_files and not name.endswith('.pyc'):
                    z.write(os.path.join(root, name))
    names = z.namelist()
print(out, '-', len(names), 'entries')
PY
