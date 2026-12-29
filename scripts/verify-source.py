#!/usr/bin/env python3
"""Verify the selected function mappings in docs/SOURCE-MAP.tsv.

    python3 scripts/verify-source.py
    python3 scripts/verify-source.py /path/to/WIN31.7z --show-lines

Requires Python 3.9+ and bsdtar. The archive stays local. Each digest covers
the raw bytes of one original archive member, including its line endings.
Original line numbers identify the first line of a definition. Rust line
numbers are resolved on demand to allow rustfmt and adjacent edits.

The map is a curated index of ported paths and native substitutions. This
audit checks file identity and definition locations. It cannot establish
semantic equivalence, buildability, or a percentage of Windows implemented.
Use cargo test --lib for behavior checks.
"""

import argparse
import csv
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / 'docs' / 'SOURCE-MAP.tsv'
DEFAULT = Path.home() / 'Downloads' / 'Win31-source' / 'WIN31.7z'
FIELDS = ('area', 'rust_file', 'rust_symbol', 'original_file', 'original_symbol',
          'original_line', 'coverage', 'original_sha256')


def load_map():
    with MANIFEST.open(encoding='utf-8', newline='') as source:
        reader = csv.DictReader(source, delimiter='\t', strict=True)
        if tuple(reader.fieldnames or []) != FIELDS:
            raise ValueError('Unexpected source map columns')
        rows = list(reader)
    if not rows:
        raise ValueError('No source mappings')
    identities = set()
    for line, row in enumerate(rows, 2):
        if None in row or not all(row.values()):
            raise ValueError(f'Incomplete source mapping on row {line}')
        for prefix, allowed in (('rust', ('.rs',)), ('original', ('.ASM', '.C'))):
            path = Path(row[prefix + '_file'])
            symbol = row[prefix + '_symbol']
            if path.is_absolute() or '..' in path.parts or path.suffix not in allowed:
                raise ValueError(f'Invalid {prefix} file on row {line}')
            if not re.fullmatch(r'[A-Za-z_]\w*', symbol):
                raise ValueError(f'Invalid {prefix} symbol on row {line}')
        key = tuple(row[k] for k in FIELDS[1:5])
        if key in identities:
            raise ValueError(f'Duplicate source mapping on row {line}')
        identities.add(key)
        if not re.fullmatch('[0-9a-f]{64}', row['original_sha256']):
            raise ValueError(f'Invalid member digest on row {line}')
    return rows


def read_archive(path, wanted):
    """Repack to an in-memory pipe. Never extract archive paths to disk."""
    tar = shutil.which('bsdtar')
    if not tar:
        raise ValueError('Install bsdtar or make it available on PATH')
    if not path.is_file():
        raise ValueError('Supply the local WIN31.7z archive as the first argument')
    files = {}
    with subprocess.Popen([tar, '-cf', '-', '@' + str(path.resolve())],
                          stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode='r|') as stream:
            for member in stream:
                if member.name not in wanted:
                    continue
                if not member.isfile() or member.name in files:
                    raise ValueError(f'Invalid or repeated archive member {member.name}')
                files[member.name] = stream.extractfile(member).read()
        # bsdtar may pad the final record beyond the tar end marker.
        while proc.stdout.read(65536):
            pass
        if proc.wait():
            raise ValueError('bsdtar could not read the archive completely')
    missing = wanted - files.keys()
    if missing:
        raise ValueError('Missing archive members: ' + ', '.join(sorted(missing)))
    return files


def strip_comments(text):
    # Preserve line numbers for diagnostics, including K&R definitions whose
    # parameter declarations come between the closing parenthesis and the body.
    def blank(m):
        return '\n' * m[0].count('\n') + ' '
    return re.sub(r'''(?s:/\*.*?\*/)|//[^\n]*|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|^[ \t]*\#[^\n]*''', blank, text, flags=re.M)


def locations(text, symbol, kind):
    name = re.escape(symbol)
    if kind == ".ASM":
        pattern = rf'^[ \t]*(?:cProc(?:VDO)?[ \t]+{name}\b|{name}:|{name}[ \t]+(?i:proc)\b)'
    elif kind == ".C":
        # K&R array parameters may use parenthesized indirection, for
        # example struct PLD (**hrgpld)[] in WRITE/PRINT2.C.
        pattern = (rf'^[ \t]*(?:\w+[ \t*]+)*\**{name}[ \t\n]*'
                   r'\([^();{}]*\)\s*(?:[A-Za-z_]\w*(?:[\w, \t*\[\]]|\(\*+[A-Za-z_]\w*\))*;\s*)*\{')
    else:
        pattern = rf'^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+{name}\b'
    return [text.count('\n', 0, m.start())+1 for m in re.finditer(pattern, text, re.M)]


def verify(path, show_lines):
    rows = load_map()
    files = read_archive(path, {r['original_file'] for r in rows})
    original = {}
    rust = {}
    errors = []
    for name, data in files.items():
        text = data.decode('latin-1').replace('\r\n', '\n')
        if name.endswith('.C'):
            text = strip_comments(text)
        original[name] = hashlib.sha256(data).hexdigest(), text
    for row in rows:
        src = row['original_file']
        dst = row['rust_file']
        if dst not in rust:
            rust[dst] = strip_comments((ROOT / dst).read_text(encoding='utf-8'))
        digest, text = original[src]
        line = int(row['original_line'])
        old = row['original_symbol']
        new = row['rust_symbol']
        if digest != row['original_sha256']:
            errors.append(f'{src} member digest has changed')
        found = locations(text, old, Path(src).suffix)
        if found != [line]:
            errors.append(f'{src}:{line} expected {old} definition, found {found}')
        current = locations(rust[dst], new, '.rs')
        if len(current) != 1:
            errors.append(f'{dst} expected one fn {new}, found {current}')
        elif show_lines:
            print(f'{src}:{line} {old} -> {dst}:{current[0]} {new}')
    if errors:
        raise ValueError('\n'.join(dict.fromkeys(errors)))
    areas = {row['area'] for row in rows}
    print(f'Checked {len(rows)} mappings across {len(areas)} areas, '
          f'{len(files)} original files and {len(rust)} Rust files.')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('archive', type=Path, nargs='?', default=DEFAULT,
                        help='default: ~/Downloads/Win31-source/WIN31.7z')
    parser.add_argument('--show-lines', action='store_true', help='print symbol locations')
    args = parser.parse_args()
    try:
        verify(args.archive.expanduser(), args.show_lines)
    except (OSError, ValueError, tarfile.TarError, csv.Error) as exc:
        print(f'Source verification failed: {exc}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
