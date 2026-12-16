import { cpSync, existsSync, mkdirSync, rmSync, writeFileSync, copyFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const releaseDir = path.join(root, 'release');
const stageDir = path.join(releaseDir, 'CamNet-win64');
const zipPath = path.join(releaseDir, 'CamNet-win64.zip');
const serverBin = path.join(root, 'rust', 'target', 'release', 'camnet-server.exe');
const distDir = path.join(root, 'dist');
const nativeDir = path.join(root, 'native');

for (const required of [serverBin, distDir, nativeDir]) {
  if (!existsSync(required)) {
    console.error(`Missing required path: ${required}`);
    process.exit(1);
  }
}

rmSync(stageDir, { recursive: true, force: true });
rmSync(zipPath, { force: true });
mkdirSync(stageDir, { recursive: true });

copyFileSync(serverBin, path.join(stageDir, 'CamNet.exe'));
cpSync(distDir, path.join(stageDir, 'dist'), { recursive: true });
cpSync(nativeDir, path.join(stageDir, 'native'), { recursive: true });

writeFileSync(
  path.join(stageDir, 'README.txt'),
  [
    'CamNet - Local Camera Network',
    '',
    '1. Keep this folder together (CamNet.exe, dist and native folders).',
    '2. Double-click CamNet.exe.',
    '   - The server starts and your default browser opens the dashboard.',
    '   - No administrator rights are required to start.',
    '   - Phones on the same network can open the HTTPS address shown in the dashboard.',
    '3. Data (cameras, certificates) is stored in %USERPROFILE%\\.camnet.',
    '',
    'Keyboard / server options:',
    '  CamNet.exe --no-open     Start without opening the browser',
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

console.log(`Created ${zipPath} (${(readFileSync(zipPath).length / 1024 / 1024).toFixed(1)} MB)`);
console.log(`SHA256 ${hash}`);
