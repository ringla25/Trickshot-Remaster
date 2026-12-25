#!/usr/bin/env python3
"""Collects the licences of everything in the programs into THIRD-PARTY.txt: python3 tools/notices.py OFL_FILES..."""
import glob, os, subprocess, sys
used = set()
for t in ['x86_64-unknown-linux-gnu', 'x86_64-pc-windows-gnu']:
    out = subprocess.run(['cargo', 'tree', '--offline', '-e', 'normal', '--target', t, '--prefix', 'none', '--no-dedupe', '-f', '{p}|{l}'], capture_output=True, text=True, check=True).stdout
    used |= {(*l.split('|')[0].split()[:2], l.split('|')[1]) for l in out.splitlines() if l and '(/' not in l}
home = os.environ.get('CARGO_HOME', os.path.expanduser('~/.cargo')); texts, bare = {}, []
for name, version, licence in sorted(used):
    d = glob.glob(f'{home}/registry/src/*/{name}-{version[1:]}')[0]; label = f'{name} {version[1:]} ({licence})'
    files = sorted(f for f in glob.glob(d + '/*') if os.path.isfile(f) and os.path.basename(f).upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'UNLICENSE')))
    # Where there is a choice, MIT or its like is taken.
    pick = [f for f in files if 'MIT' in f.upper()] or [f for f in files if 'APACHE' not in f.upper()] or files
    if not pick: bare.append(label)
    for f in pick: texts.setdefault(open(f, errors='replace').read().strip().replace('\r', ''), []).append(label)
with open('THIRD-PARTY.txt', 'w') as o:
    o.write('Parts of other projects in Trickshot\n====================================\n\nLetters: Saira Condensed and Liberation Sans, both under the SIL Open Font License 1.1.\nRust libraries: see below; those without a licence file of their own:\n')
    o.writelines(f'  {b}\n' for b in bare)
    for t, who in texts.items(): o.write('\n' + '-' * 78 + '\n' + '\n'.join(who) + '\n\n' + t + '\n')
    for f in sys.argv[1:]: o.write('\n' + '-' * 78 + '\nLetters\n\n' + open(f).read().strip() + '\n')
