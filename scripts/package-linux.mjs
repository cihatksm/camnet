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
import { gzipSync } from 'node:zlib';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const pkg = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'));
const version = pkg.version;
const releaseDir = path.join(root, 'release');
const stageDir = path.join(releaseDir, 'CamNet-Linux-x64');
const archivePath = path.join(releaseDir, 'CamNet-Linux-x64.tar.gz');

const candidates = [
  path.join(root, 'rust', 'target', 'x86_64-unknown-linux-musl', 'release', 'camnet-server'),
  path.join(root, 'rust', 'target', 'x86_64-unknown-linux-gnu', 'release', 'camnet-server')
];
const serverBin = candidates.find((candidate) => existsSync(candidate));
if (!serverBin) {
  console.error(
    'Linux Rust binary not found. Build it first:\n' +
      '  rustup target add x86_64-unknown-linux-musl\n' +
      '  cargo zigbuild --release --target x86_64-unknown-linux-musl --manifest-path rust/Cargo.toml'
  );
  process.exit(1);
}
const distDir = path.join(root, 'dist');
if (!existsSync(distDir)) {
  console.error('dist/ missing. Run npm run build first.');
  process.exit(1);
}

rmSync(stageDir, { recursive: true, force: true });
mkdirSync(stageDir, { recursive: true });
copyFileSync(serverBin, path.join(stageDir, 'CamNet'));
cpSync(distDir, path.join(stageDir, 'dist'), { recursive: true });
writeFileSync(
  path.join(stageDir, 'CamNet.sh'),
  '#!/usr/bin/env sh\ncd "$(dirname "$0")"\nexec ./CamNet "$@"\n',
  'utf8'
);
writeFileSync(
  path.join(stageDir, 'README.txt'),
  [
    'CamNet - Local Camera Network (Linux x64)',
    '',
    '1. Extract this archive:',
    '   tar -xzf CamNet-Linux-x64.tar.gz',
    '2. Start CamNet:',
    '   cd CamNet-Linux-x64',
    '   ./CamNet          (or: sh CamNet.sh)',
    '',
    'The server starts on http://localhost:3000 and opens the dashboard in your',
    'default browser (set CAMNET_OPEN_BROWSER=0 or pass --no-open to disable).',
    'On Windows the app starts quietly in the system tray; click the tray icon',
    'to open the dashboard and right-click it to quit.',
    'HTTPS for phones runs on port 3443 using a local CamNet CA certificate.',
    'You can download/trust the CA from the dashboard Network access card.',
    '',
    'Data (cameras, config, certificates) is stored in ~/.camnet.',
    'OBS can use http://<server-ip>:3000/c/<camera-id> as a Browser Source.',
    '',
    'Options:',
    '  --no-open              Start without opening the browser',
    '  --firewall add|remove  (Windows only)',
    ''
  ].join('\n'),
  'utf8'
);

function tarHeader(name, size, mode, type) {
  const header = Buffer.alloc(512, 0);
  let prefix = '';
  let shortName = name;
  if (Buffer.byteLength(shortName) > 100) {
    const idx = shortName.lastIndexOf('/');
    prefix = shortName.slice(0, idx);
    shortName = shortName.slice(idx + 1);
  }
  header.write(shortName, 0, 100, 'utf8');
  header.write(mode.toString(8).padStart(7, '0') + '\0', 100, 8, 'ascii');
  header.write('0000000\0', 108, 8, 'ascii');
  header.write('0000000\0', 116, 8, 'ascii');
  header.write(size.toString(8).padStart(11, '0') + '\0', 124, 12, 'ascii');
  header.write('00000000000\0', 136, 12, 'ascii');
  header.fill(0x20, 148, 156);
  header.write(type, 156, 1, 'ascii');
  header.write('ustar\0', 257, 6, 'ascii');
  header.write('00', 263, 2, 'ascii');
  header.write('root', 265, 32, 'ascii');
  header.write('root', 297, 32, 'ascii');
  if (prefix) header.write(prefix, 345, 155, 'utf8');
  let sum = 0;
  for (const byte of header) sum += byte;
  header.write(sum.toString(8).padStart(6, '0') + '\0 ', 148, 8, 'ascii');
  return header;
}

function buildTar(baseDir) {
  const chunks = [];
  const top = 'CamNet-Linux-x64';
  chunks.push(tarHeader(top + '/', 0, 0o755, '5'));
  const walk = (relativeDir) => {
    const absDir = path.join(baseDir, relativeDir);
    const entries = readdirSync(absDir, { withFileTypes: true }).sort((a, b) =>
      a.name.localeCompare(b.name)
    );
    for (const entry of entries) {
      const rel = relativeDir ? `${relativeDir}/${entry.name}` : entry.name;
      const abs = path.join(baseDir, rel);
      if (entry.isDirectory()) {
        chunks.push(tarHeader(`${top}/${rel}/`, 0, 0o755, '5'));
        walk(rel);
      } else {
        const data = readFileSync(abs);
        const mode = entry.name === 'CamNet' || entry.name === 'CamNet.sh' ? 0o755 : 0o644;
        chunks.push(tarHeader(`${top}/${rel}`, data.length, mode, '0'));
        chunks.push(data);
        const pad = (512 - (data.length % 512)) % 512;
        if (pad) chunks.push(Buffer.alloc(pad, 0));
      }
    }
  };
  walk('');
  chunks.push(Buffer.alloc(1024, 0));
  return Buffer.concat(chunks);
}

const tarBuffer = buildTar(stageDir);
const gz = gzipSync(tarBuffer, { level: 9 });
writeFileSync(archivePath, gz);
const hash = createHash('sha256').update(gz).digest('hex');
writeFileSync(`${archivePath}.sha256`, `${hash}  CamNet-Linux-x64.tar.gz\n`, 'ascii');
console.log(`Created ${archivePath} (${(gz.length / 1024 / 1024).toFixed(1)} MB)`);
console.log(`SHA256 ${hash}`);
