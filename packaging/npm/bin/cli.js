#!/usr/bin/env node
// Start the Logseq Todo MCP server over stdio, downloading the app once on first use.
//
// The binary is the app bundle's executable: the build the app ships, started as `--mcp-serve`
// so no window opens. Nothing here re-implements the server.

'use strict';

const { spawn, spawnSync } = require('node:child_process');
const {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} = require('node:fs');
const { homedir, tmpdir } = require('node:os');
const { join } = require('node:path');

const pkg = require('../package.json');
const REPO = 'xiaolutech/logseq-todo';

function fail(message) {
  process.stderr.write(`logseq-todo-mcp: ${message}\n`);
  process.exit(1);
}

// The release asset for this machine: its name, and where the executable sits inside it.
function release() {
  const { platform, arch } = process;
  if (platform === 'darwin' && arch === 'arm64') {
    return {
      name: `Logseq-Todo-v${pkg.version}-macos-aarch64.zip`,
      binary: (root) => join(root, 'Logseq Todo.app', 'Contents', 'MacOS', 'logseq-todo'),
    };
  }
  if (platform === 'darwin') {
    fail(
      'only Apple silicon macOS builds are published as an archive. Install the app from ' +
        `https://github.com/${REPO}/releases and point LOGSEQ_TODO_BIN at its executable.`,
    );
  }
  if (platform === 'win32') {
    fail(
      'the Windows release is an installer, not an archive. Install it from ' +
        `https://github.com/${REPO}/releases and point LOGSEQ_TODO_BIN at the installed exe.`,
    );
  }
  fail(`no build is published for ${platform}. Build from source and set LOGSEQ_TODO_BIN.`);
}

function cacheDir() {
  const base =
    process.platform === 'win32'
      ? process.env.LOCALAPPDATA || join(homedir(), 'AppData', 'Local')
      : process.env.XDG_CACHE_HOME || join(homedir(), '.cache');
  return join(base, 'logseq-todo-mcp', pkg.version);
}

async function download(url, destination) {
  if (typeof fetch !== 'function') {
    fail('this needs Node 18 or newer for fetch');
  }
  process.stderr.write(`logseq-todo-mcp: downloading ${url}\n`);
  const response = await fetch(url, { redirect: 'follow' });
  if (!response.ok) {
    fail(`cannot download ${url} (HTTP ${response.status})`);
  }
  writeFileSync(destination, Buffer.from(await response.arrayBuffer()));
}

function unzip(archive, into) {
  const { status } = spawnSync('unzip', ['-q', '-o', archive, '-d', into], { stdio: 'inherit' });
  if (status !== 0) {
    fail('cannot unpack the release archive (unzip failed)');
  }
}

// Resolve the executable once; the download is the slow part of a first run.
async function ensureBinary() {
  const explicit = process.env.LOGSEQ_TODO_BIN;
  if (explicit) {
    if (!existsSync(explicit)) {
      fail(`LOGSEQ_TODO_BIN points at ${explicit}, which does not exist`);
    }
    return explicit;
  }
  const target = join(cacheDir(), 'logseq-todo');
  if (existsSync(target)) {
    return target;
  }
  const asset = release();
  mkdirSync(cacheDir(), { recursive: true });
  const work = mkdtempSync(join(tmpdir(), 'logseq-todo-mcp-'));
  try {
    const archive = join(work, asset.name);
    const url = `https://github.com/${REPO}/releases/download/v${pkg.version}/${asset.name}`;
    await download(url, archive);
    unzip(archive, join(work, 'unpacked'));
    const binary = asset.binary(join(work, 'unpacked'));
    if (!existsSync(binary)) {
      fail(`the release archive has no executable at ${binary}`);
    }
    // A release that predates the subcommand would open a window instead of serving stdio, so
    // refuse it here rather than let the client hang on a GUI that never answers. The flag is a
    // string literal in the binary, which is why scanning for it is enough and starts nothing.
    if (!readFileSync(binary).includes(Buffer.from('--mcp-serve'))) {
      fail(
        `release v${pkg.version} predates --mcp-serve; publish this package from a release that ` +
          'has it, or set LOGSEQ_TODO_BIN to a build that does.',
      );
    }
    copyFileSync(binary, target);
    chmodSync(target, 0o755);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  return target;
}

async function main() {
  const binary = await ensureBinary();
  const child = spawn(binary, ['--mcp-serve', ...process.argv.slice(2)], { stdio: 'inherit' });
  child.on('error', (error) => fail(`cannot start ${binary}: ${error.message}`));
  for (const signal of ['SIGINT', 'SIGTERM']) {
    process.on(signal, () => child.kill(signal));
  }
  child.on('exit', (code, signal) => {
    if (signal) {
      process.kill(process.pid, signal);
      return;
    }
    process.exit(code ?? 1);
  });
}

main();
