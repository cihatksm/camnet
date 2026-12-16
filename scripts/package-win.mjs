import {
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync
} from 'node:fs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const releaseDir = path.join(root, 'release');
const stageDir = path.join(releaseDir, 'CamNet-win64');
const zipPath = path.join(releaseDir, 'CamNet-win64.zip');
const serverBin = path.join(root, 'rust', 'target', 'release', 'camnet-server.exe');
const distDir = path.join(root, 'dist');
const nativeDir = path.join(root, 'native');
const iconFile = path.join(root, 'public', 'icons', 'icon.ico');
const pkg = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'));
const version = pkg.version;
const installerPath = path.join(releaseDir, `CamNet-Setup-${version}.exe`);

for (const required of [serverBin, distDir, nativeDir, iconFile]) {
  if (!existsSync(required)) {
    console.error(`Missing required path: ${required}. Run npm run icons and npm run build first.`);
    process.exit(1);
  }
}

rmSync(stageDir, { recursive: true, force: true });
rmSync(zipPath, { force: true });
rmSync(installerPath, { force: true });
mkdirSync(stageDir, { recursive: true });

copyFileSync(serverBin, path.join(stageDir, 'CamNet.exe'));
cpSync(distDir, path.join(stageDir, 'dist'), { recursive: true });
cpSync(nativeDir, path.join(stageDir, 'native'), { recursive: true });
copyFileSync(iconFile, path.join(stageDir, 'icon.ico'));

writeFileSync(
  path.join(stageDir, 'README.txt'),
  [
    'CamNet - Local Camera Network',
    '',
    '1. Keep this folder together (CamNet.exe, dist and native folders).',
    '2. Double-click CamNet.exe.',
    '   - CamNet starts in the system tray (bottom-right corner, near the clock).',
    '   - Click the tray icon to open the dashboard in your browser.',
    '   - Right-click the tray icon to open the dashboard, open the mobile page, or Quit CamNet.',
    '   - No administrator rights are required to start.',
    '   - Phones on the same network can open the HTTPS address shown in the dashboard.',
    '3. Data (cameras, certificates) is stored in %USERPROFILE%\\.camnet.',
    '',
    'Keyboard / server options:',
    '  CamNet.exe --open        Open the dashboard in the browser immediately',
    '  CamNet.exe --no-open     Do not open the browser automatically',
    '  CamNet.exe --firewall add|remove',
    '',
    'Windows Firewall and the Windows virtual camera ask for permission only when used.',
    ''
  ].join('\r\n'),
  'utf8'
);

if (process.platform === 'win32') {
  const ps = `Compress-Archive -Path '${stageDir.replace(/'/g, "''")}\\*' -DestinationPath '${zipPath.replace(/'/g, "''")}' -Force`;
  execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', ps], {
    stdio: 'inherit',
    windowsHide: true
  });
} else {
  execFileSync('zip', ['-r', zipPath, '.'], { cwd: stageDir, stdio: 'inherit' });
}

const hash = createHash('sha256').update(readFileSync(zipPath)).digest('hex');
writeFileSync(`${zipPath}.sha256`, `${hash}  CamNet-win64.zip\n`, 'ascii');

function findMakensis() {
  if (process.env.MAKENSIS && existsSync(process.env.MAKENSIS)) return process.env.MAKENSIS;
  const direct = [
    'C:\\Program Files (x86)\\NSIS\\makensis.exe',
    'C:\\Program Files\\NSIS\\makensis.exe'
  ];
  for (const candidate of direct) {
    if (existsSync(candidate)) return candidate;
  }
  const cacheRoot = path.join(
    process.env.LOCALAPPDATA || '',
    'electron-builder',
    'Cache',
    'nsis'
  );
  if (existsSync(cacheRoot)) {
    const stack = [cacheRoot];
    while (stack.length) {
      const dir = stack.pop();
      let entries = [];
      try {
        entries = readdirSync(dir, { withFileTypes: true });
      } catch {
        continue;
      }
      for (const entry of entries) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) stack.push(full);
        else if (entry.name.toLowerCase() === 'makensis.exe') return full;
      }
    }
  }
  return null;
}

const makensis = findMakensis();
if (!makensis) {
  console.error(
    'NSIS makensis.exe not found. Install NSIS or set MAKENSIS=C:\\path\\to\\makensis.exe.'
  );
  process.exit(1);
}

const version4 = `${version}.0`;
execFileSync(
  makensis,
  [
    '/V2',
    `/DVERSION=${version}`,
    `/DVERSION4=${version4}`,
    `/DSTAGE_DIR=${stageDir}`,
    `/DOUT_FILE=${installerPath}`,
    `/DICON_FILE=${iconFile}`,
    path.join(root, 'installer', 'CamNet.nsi')
  ],
  { cwd: root, stdio: 'inherit', windowsHide: true }
);

if (!existsSync(installerPath)) {
  console.error(`Installer was not created: ${installerPath}`);
  process.exit(1);
}
const installerHash = createHash('sha256').update(readFileSync(installerPath)).digest('hex');
writeFileSync(
  `${installerPath}.sha256`,
  `${installerHash}  CamNet-Setup-${version}.exe\n`,
  'ascii'
);

console.log(`Created ${zipPath} (${(readFileSync(zipPath).length / 1024 / 1024).toFixed(1)} MB)`);
console.log(
  `Created ${installerPath} (${(readFileSync(installerPath).length / 1024 / 1024).toFixed(1)} MB)`
);
console.log(`SHA256 installer ${installerHash}`);
