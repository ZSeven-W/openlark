"""Split the linked wasm-bindgen module at the editor's top-level render functions.

Keep shared callees and all indirect targets in the primary so the input handlers,
callbacks and model stay available between frames. Each extra module fills its own
table slots when it is instantiated with the primary module's exports.
"""
import collections
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

# Keep this routing table together with the split manifest. Drive can render
# Wiki directly and the three document-list pages share the same Home view.
VIEWS = {
    'library': (['home'], ['home', 'recent', 'favorites']),
    'browse': (['drive', 'wiki'], ['drive', 'wiki']),
    'manage': (['org', 'trash'], ['org', 'trash']),
    'writer': (['doc'], ['doc']),
    'sheet': (['sheet'], ['sheet']),
    'base': (['base'], ['base']),
    'slides': (['slides'], ['slides']),
    'board': (['whiteboard'], ['whiteboard']),
    'studio': (['openpencil_studio'], ['design']),
    'projects': (['project'], ['projects']),
}

def manifest(module):
    links = collections.defaultdict(set)
    callers = collections.defaultdict(set)
    direct, permanent = set(), set()
    graph = subprocess.Popen(['wasm-opt', str(module), '--print-call-graph', '-o', '/dev/null'],
                             stdout=subprocess.PIPE, text=True)
    for line in graph.stdout:
        if ' -> ' in line and '// call' in line:
            _, caller, _, callee, *_ = line.split('"')
            links[caller].add(callee)
            callers[callee].add(caller)
        elif line.startswith('  "') and '[style=' in line:
            name = line.split('"')[1]
            if 'rounded' in line or 'fillcolor="gray"' in line or 'fillcolor="turquoise"' in line:
                permanent.add(name)
            elif 'fillcolor="white"' in line:
                direct.add(name)
    if graph.wait() or not permanent:
        raise RuntimeError('Could not read the Binaryen call graph')

    entries = {}
    for name, (roots, _) in VIEWS.items():
        for root in roots:
            found = [f for f in direct if f.startswith('openlark_ui') and
                     f.endswith('::render_' + root + '_view') and f not in permanent]
            if len(found) != 1:
                raise RuntimeError(f'Expected one render boundary for {root}, got {found}')
            entries[found[0]] = name
    for func, group in entries.items():
        for caller in callers[func]:
            if not (caller.endswith('::views::render_active_module') or
                    ('::app_view::OpenLarkAppView' in caller and caller.endswith('>::render')) or
                    entries.get(caller) == group):
                raise RuntimeError(f'Unexpected entry point for {func}: {caller}')

    # A helper moves only after every nonrecursive caller has moved into
    # the same feature. Ambiguous and mutually recursive groups stay in core.
    owner = dict(entries)
    queue = collections.deque(entries)
    while queue:
        caller = queue.popleft()
        part = owner[caller]
        for callee in links[caller]:
            if callee in owner or callee in permanent or callee not in direct:
                continue
            if all(p == callee or owner.get(p) == part for p in callers[callee]):
                owner[callee] = part
                queue.append(callee)

    def raw(symbol):
        # Binaryen prints WAT hex escapes, but multi-split reads raw names.
        return re.sub(rb'\\([0-9A-Fa-f]{2})', lambda m: bytes([int(m[1],16)]),
                      symbol.encode()).decode()

    sections = []
    for part in VIEWS:
        members = sorted(raw(f) for f, name in owner.items() if name == part)
        print(f'{part}: {len(members)} functions')
        sections.append('\n'.join([part, *members]))
    return '\n\n'.join(sections) + '\n'

def split(source, out):
    out.mkdir(parents=True, exist_ok=True)
    core = out / 'core.wasm'
    with tempfile.TemporaryDirectory() as tmp:
        spec = Path(tmp) / 'manifest'
        spec.write_text(manifest(source))
        run = subprocess.run(['wasm-split', '--multi-split', '--manifest', str(spec),
            '--out-prefix', str(out) + '/', '--no-placeholders', '--import-namespace',
            'primary', '-o', str(core), str(source)], capture_output=True, text=True)
        if run.returncode or 'does not exist' in run.stderr:
            raise RuntimeError(run.stderr[:600])
    routes = {slug:part for part, (_, slugs) in VIEWS.items() for slug in slugs}
    # Preserve cross-module exports and table offsets; optimize only after
    # extracting the entry groups, when the symbol names are no longer needed.
    for binary in out.glob('*.wasm'):
        optimized = binary.with_suffix('.opt')
        subprocess.run(['wasm-opt', str(binary), '-Oz', '--strip-debug',
                        '--enable-bulk-memory', '--enable-nontrapping-float-to-int',
                        '--enable-sign-ext', '--enable-reference-types', '--enable-multivalue',
                        '--enable-mutable-globals', '-o', str(optimized)], check=True)
        if optimized.stat().st_size < binary.stat().st_size:
            optimized.replace(binary)
        else:
            optimized.unlink()
    sizes = {part:(out / (part+'.wasm')).stat().st_size for part in ['core', *VIEWS]}
    if min(sizes.values()) < 1024:
        raise RuntimeError('Empty module in Web bundle')
    (out / 'modules.js').write_text('export const routes = ' + json.dumps(routes) +
        ';\nexport const sizes = ' + json.dumps(sizes) + ';\n')

if __name__=='__main__':
    split(Path(sys.argv[1]), Path(sys.argv[2]))
