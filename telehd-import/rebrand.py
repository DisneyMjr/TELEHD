import json
import re
import shutil
import struct
import sys
from pathlib import Path


root, control = map(Path, sys.argv[1:3])
upstream_sha = sys.argv[3]


def save_json(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


config_path = root / 'src-tauri/tauri.conf.json'
config = json.loads(config_path.read_text(encoding='utf-8'))
assert config['version'] == '0.1.5' and config['productName'] == 'TeleDrive'
config.update(productName='TELEHD', mainBinaryName='TELEHD', identifier='com.disneymkt.telehd')
config['app']['windows'][0]['title'] = 'TELEHD'
bundle = config['bundle']
bundle['copyright'] = 'TeleDrive copyright © Sayan Senapati and contributors. TELEHD branding © Disney Marketing.'
bundle['shortDescription'] = 'TELEHD, armazenamento no Telegram'
bundle['longDescription'] = 'Organize seus arquivos em um canal privado do Telegram com o TELEHD.'
bundle['windows']['nsis'].pop('sidebarImage', None)
bundle['windows']['nsis'].pop('headerImage', None)
save_json(config_path, config)

rust_manifest = root / 'src-tauri/Cargo.toml'
original = rust_manifest.read_text(encoding='utf-8')
updated = original.replace('name = "TeleDrive"\npath = "src/main.rs"', 'name = "TELEHD"\npath = "src/main.rs"')
assert updated != original
rust_manifest.write_text(updated, encoding='utf-8')

rust_main = root / 'src-tauri/src/lib.rs'
rust_main.write_text(rust_main.read_text(encoding='utf-8').replace('Open TeleDrive', 'Open TELEHD')
                     .replace('Quit TeleDrive', 'Quit TELEHD'), encoding='utf-8')

for path in [root / 'index.html', *root.glob('src/**/*.tsx')]:
    source = path.read_text(encoding='utf-8')
    updated = source.replace('/teledrive.png', '/telehd.png').replace('alt="TeleDrive"', 'alt="TELEHD"')
    updated = updated.replace('<title>TeleDrive</title>', '<title>TELEHD</title>').replace('>TeleDrive<', '>TELEHD<')
    updated = re.sub(r'(?m)^(\s*)TeleDrive(\s*)$', r'\1TELEHD\2', updated)
    if updated != source:
        path.write_text(updated, encoding='utf-8')

for path in root.glob('src/i18n/locales/*/*.json'):
    source = path.read_text(encoding='utf-8')
    updated = re.sub(r'(?<![\w/.-])TeleDrive(?![\w/.-])', 'TELEHD', source)
    if path.name == 'settings.json':
        locale = json.loads(updated)
        if path.parent.name == 'en':
            locale['about'].update(developedBy='Developed by Disney Marketing',
                                   upstreamCredit='Based on TeleDrive by Sayan Senapati and contributors. GPL-3.0 or later.',
                                   telegramNotice='Independent application with no official affiliation with Telegram.')
        elif path.parent.name == 'pt-BR':
            locale['about'].update(developedBy='Desenvolvido por Disney Marketing',
                                   upstreamCredit='Baseado no TeleDrive de Sayan Senapati e colaboradores. Licença GPL-3.0 ou posterior.',
                                   telegramNotice='Aplicativo independente, sem vínculo oficial com o Telegram.')
        save_json(path, locale)
    elif updated != source:
        path.write_text(updated, encoding='utf-8')

about = root / 'src/components/settings/AboutSection.tsx'
shutil.copyfile(control / 'telehd-import/AboutSection.tsx', about)

# The stock support dialogs promote the upstream project and its releases.
app_path = root / 'src/App.tsx'
source = app_path.read_text(encoding='utf-8')
source = re.sub(r'^.*(?:const StarPromptDialog =|const WhatsNewDialog =|^import \{ useSupportStore \}|useSupportStore\.getState\(\)\.initFirstLaunch\(\);).*\n', '', source, flags=re.M)
helpers, app = source.split('function App() {', 1)
app = app.replace('  const isAuthenticated = useAuthStore((state) => state.isAuthenticated);\n', '', 1)
source = 'function App() {'.join((helpers, app))
source, removed = re.subn(r'\s*\{\/\* Support & update dialogs \*\/\}[^\n]*\n.*?(?=\n\s*<UnlockEncryptionDialog)', '', source, flags=re.S)
assert removed == 1 and not any(name in source for name in ('StarPromptDialog', 'WhatsNewDialog', 'useSupportStore'))
app_path.write_text(source, encoding='utf-8')

icon = (control / 'assets/telehd.ico').read_bytes()
_, kind, count = struct.unpack_from('<HHH', icon)
assert kind == 1
frames = {}
for index in range(count):
    width, _, _, _, _, _, size, offset = struct.unpack_from('<BBBBHHII', icon, 6 + 16 * index)
    frames[width or 256] = icon[offset:offset + size]
icons = root / 'src-tauri/icons'
(icons / 'icon.ico').write_bytes(icon)
for filename, size in [('32x32.png', 32), ('128x128.png', 128), ('128x128@2x.png', 256), ('icon.png', 256)]:
    (icons / filename).write_bytes(frames[size])
icns = b''.join(kind.encode() + struct.pack('>I', len(frames[size]) + 8) + frames[size]
                for kind, size in [('icp4', 16), ('icp5', 32), ('icp6', 64), ('ic07', 128), ('ic08', 256)])
(icons / 'icon.icns').write_bytes(b'icns' + struct.pack('>I', len(icns) + 8) + icns)
shutil.copyfile(control / 'assets/telehd-logo.png', root / 'public/telehd.png')
(root / 'public/teledrive.png').unlink()

original_readme = root / 'README.md'
shutil.copyfile(original_readme, root / 'README.upstream.md')
original_readme.write_text(f'''# TELEHD

Drive pessoal para arquivos no Telegram. Identidade visual e edição do TELEHD por Disney Marketing.

Esta versão modifica o [TeleDrive](https://github.com/senapati484/teledrive) de Sayan Senapati e colaboradores, baseado na versão v0.1.5 (`{upstream_sha}`). Esta adaptação de 8 de dezembro de 2026 altera a marca, os ícones, a tela Sobre e a identidade do pacote Windows. Os avisos e a documentação originais estão no [README original](README.upstream.md) e na [licença GPL-3.0 ou posterior](LICENSE).

Os artefatos de [Actions](../../actions) incluem o instalador Windows e o código-fonte correspondente. Para recompilar no Windows, instale Node.js 22, Rust estável e os pré-requisitos do Tauri. Execute `npm ci` e `npm run tauri -- build --bundles nsis`.

O login por QR Code ou telefone segue a implementação original. Para distribuir uma versão do TELEHD aos usuários finais, configure o ID de aplicativo próprio do Telegram conforme a documentação original.
''', encoding='utf-8')
