import {
  copyFileSync,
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
const pkg = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'));
const version = pkg.version;
const parts = version.split('.').map((n) => parseInt(n, 10) || 0);
const versionCode = parts[0] * 10000 + parts[1] * 100 + parts[2];

function findSdk() {
  const candidates = [
    process.env.ANDROID_HOME,
    process.env.ANDROID_SDK_ROOT,
    'C:\\Android\\Sdk',
    path.join(process.env.LOCALAPPDATA || '', 'Android', 'Sdk'),
    path.join(process.env.USERPROFILE || '', 'Android', 'Sdk')
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (existsSync(path.join(candidate, 'platforms'))) return candidate;
  }
  return null;
}

function findJavaBin() {
  const javaHome = process.env.JAVA_HOME;
  if (javaHome && existsSync(path.join(javaHome, 'bin', 'javac.exe'))) {
    return path.join(javaHome, 'bin');
  }
  const jdkRoot = 'C:\\Program Files\\Java';
  if (existsSync(jdkRoot)) {
    const dirs = readdirSync(jdkRoot, { withFileTypes: true })
      .filter((d) => d.isDirectory())
      .map((d) => path.join(jdkRoot, d.name))
      .filter((dir) => existsSync(path.join(dir, 'bin', 'javac.exe')))
      .sort()
      .reverse();
    if (dirs.length) return path.join(dirs[0], 'bin');
  }
  return '';
}

function pickVersionDir(parent, predicate) {
  if (!existsSync(parent)) return null;
  const dirs = readdirSync(parent, { withFileTypes: true })
    .filter((d) => d.isDirectory() && predicate(d.name))
    .map((d) => d.name)
    .sort((a, b) => {
      const na = parseFloat(a.replace(/^android-/, '')) || 0;
      const nb = parseFloat(b.replace(/^android-/, '')) || 0;
      return nb - na;
    });
  return dirs.length ? path.join(parent, dirs[0]) : null;
}

const sdk = findSdk();
if (!sdk) {
  console.error('Android SDK not found. Set ANDROID_HOME to your Android SDK folder.');
  process.exit(1);
}
const javaBin = findJavaBin();
if (!javaBin) {
  console.error('JDK (javac) not found. Set JAVA_HOME.');
  process.exit(1);
}
const buildTools = pickVersionDir(path.join(sdk, 'build-tools'), (name) => /^\d/.test(name));
const platform = pickVersionDir(path.join(sdk, 'platforms'), (name) => name.startsWith('android-'));
if (!buildTools || !platform) {
  console.error('Android build-tools or platform not found in SDK.');
  process.exit(1);
}
const androidJar = path.join(platform, 'android.jar');
const aapt2 = path.join(buildTools, 'aapt2.exe');
const zipalign = path.join(buildTools, 'zipalign.exe');
const d8Jar = path.join(buildTools, 'lib', 'd8.jar');
const apksignerJar = path.join(buildTools, 'lib', 'apksigner.jar');
const java = path.join(javaBin, 'java.exe');
const javac = path.join(javaBin, 'javac.exe');
const jar = path.join(javaBin, 'jar.exe');
const keytool = path.join(javaBin, 'keytool.exe');

for (const tool of [androidJar, aapt2, zipalign, d8Jar, apksignerJar, javac, jar, keytool]) {
  if (!existsSync(tool)) {
    console.error(`Required Android/Java tool missing: ${tool}`);
    process.exit(1);
  }
}

const buildDir = path.join(root, 'android', 'build');
const resDir = path.join(root, 'android', 'res');
rmSync(buildDir, { recursive: true, force: true });
mkdirSync(buildDir, { recursive: true });

// Launcher icon from the shared CamNet icons.
const iconSrc = path.join(root, 'public', 'icons', 'icon-192.png');
const mipmapDir = path.join(resDir, 'mipmap-xxxhdpi');
if (!existsSync(resDir)) mkdirSync(resDir, { recursive: true });
if (!existsSync(path.join(root, 'public', 'icons', 'icon-192.png'))) {
  console.error('public/icons/icon-192.png missing. Run npm run icons first.');
  process.exit(1);
}
rmSync(resDir, { recursive: true, force: true });
mkdirSync(mipmapDir, { recursive: true });
copyFileSync(iconSrc, path.join(mipmapDir, 'ic_launcher.png'));

const resZip = path.join(buildDir, 'resources.zip');
execFileSync(aapt2, ['compile', '--dir', resDir, '-o', resZip], {
  cwd: root,
  stdio: 'inherit'
});

const genDir = path.join(buildDir, 'gen');
mkdirSync(genDir, { recursive: true });
const unsignedApk = path.join(buildDir, 'unsigned.apk');
execFileSync(
  aapt2,
  [
    'link',
    '-o',
    unsignedApk,
    '-I',
    androidJar,
    '--manifest',
    path.join(root, 'android', 'AndroidManifest.xml'),
    '--java',
    genDir,
    '--min-sdk-version',
    '24',
    '--target-sdk-version',
    '36',
    '--version-code',
    String(versionCode),
    '--version-name',
    version,
    resZip
  ],
  { cwd: root, stdio: 'inherit' }
);

function collectFiles(dir, ext, out = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) collectFiles(full, ext, out);
    else if (entry.name.endsWith(ext)) out.push(full);
  }
  return out;
}

const sources = [
  ...collectFiles(genDir, '.java'),
  ...collectFiles(path.join(root, 'android', 'src'), '.java')
];
const classesDir = path.join(buildDir, 'classes');
mkdirSync(classesDir, { recursive: true });
execFileSync(
  javac,
  ['-encoding', 'UTF-8', '--release', '11', '-classpath', androidJar, '-d', classesDir, ...sources],
  { cwd: root, stdio: 'inherit' }
);

const classesJar = path.join(buildDir, 'classes.jar');
execFileSync(jar, ['--create', '--file', classesJar, '-C', classesDir, '.'], {
  cwd: root,
  stdio: 'inherit'
});

const dexDir = path.join(buildDir, 'dex');
mkdirSync(dexDir, { recursive: true });
execFileSync(
  java,
  [
    '-cp',
    d8Jar,
    'com.android.tools.r8.D8',
    '--release',
    '--lib',
    androidJar,
    '--min-api',
    '24',
    '--output',
    dexDir,
    classesJar
  ],
  { cwd: root, stdio: 'inherit' }
);

execFileSync(jar, ['--update', '--file', unsignedApk, '-C', dexDir, 'classes.dex'], {
  cwd: root,
  stdio: 'inherit'
});

const alignedApk = path.join(buildDir, 'aligned.apk');
execFileSync(zipalign, ['-f', '4', unsignedApk, alignedApk], {
  cwd: root,
  stdio: 'inherit'
});

const keystore = path.join(root, 'android', 'camnet.keystore');
if (!existsSync(keystore)) {
  execFileSync(
    keytool,
    [
      '-genkeypair',
      '-keystore',
      keystore,
      '-alias',
      'camnet',
      '-keyalg',
      'RSA',
      '-keysize',
      '2048',
      '-validity',
      '10000',
      '-storepass',
      'camnet123',
      '-keypass',
      'camnet123',
      '-dname',
      'CN=CamNet, O=cihatksm, C=TR'
    ],
    { cwd: root, stdio: 'inherit' }
  );
}

const releaseDir = path.join(root, 'release');
if (!existsSync(releaseDir)) mkdirSync(releaseDir, { recursive: true });
const apkPath = path.join(releaseDir, `CamNet-Android-${version}.apk`);
execFileSync(
  java,
  [
    '-jar',
    apksignerJar,
    'sign',
    '--ks',
    keystore,
    '--ks-key-alias',
    'camnet',
    '--ks-pass',
    'pass:camnet123',
    '--key-pass',
    'pass:camnet123',
    '--v1-signing-enabled',
    'true',
    '--v2-signing-enabled',
    'true',
    '--out',
    apkPath,
    alignedApk
  ],
  { cwd: root, stdio: 'inherit' }
);

// Verify the signed APK.
execFileSync(java, ['-jar', apksignerJar, 'verify', '--verbose', apkPath], {
  cwd: root,
  stdio: 'inherit'
});

const hash = createHash('sha256').update(readFileSync(apkPath)).digest('hex');
writeFileSync(`${apkPath}.sha256`, `${hash}  CamNet-Android-${version}.apk\n`, 'ascii');
rmSync(`${apkPath}.idsig`, { force: true });
console.log(`Created ${apkPath} (${(readFileSync(apkPath).length / 1024 / 1024).toFixed(2)} MB)`);
console.log(`SHA256 ${hash}`);
