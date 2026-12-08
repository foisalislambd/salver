#!/usr/bin/env node
// salver-mcp launcher (zero dependencies).
//
// The real server is a small Rust binary published on GitHub Releases.
// This script downloads the binary for your OS on first run, checks it
// against the release's sha256 manifest, caches it next to this file,
// and then runs it with your arguments and stdio —
// so MCP clients can simply use:  npx -y salver-mcp
"use strict";

const crypto = require("crypto");
const fs = require("fs");
const path = require("path");
const https = require("https");
const { spawn } = require("child_process");

const VERSION = process.env.SALVER_MCP_VERSION || require("../package.json").version;
const REPO = "foisalislambd/salver";

function assetName() {
  const { platform, arch } = process;
  if (platform === "linux" && arch === "x64") return `salver-mcp-v${VERSION}-linux-x86_64`;
  if (platform === "linux" && arch === "arm64") return `salver-mcp-v${VERSION}-linux-aarch64`;
  if (platform === "darwin" && arch === "arm64") return `salver-mcp-v${VERSION}-macos-aarch64`;
  if (platform === "darwin" && arch === "x64") return `salver-mcp-v${VERSION}-macos-x86_64`;
  if (platform === "win32" && arch === "x64") return `salver-mcp-v${VERSION}-windows-x86_64.exe`;
  return null;
}

function download(url, dest, redirects) {
  const hops = redirects || 0;
  return new Promise((resolve, reject) => {
    if (!url.startsWith("https://")) {
      reject(new Error(`refusing non-https URL: ${url}`));
      return;
    }
    if (hops > 5) {
      reject(new Error(`too many redirects for ${url}`));
      return;
    }
    const req = https.get(url, { headers: { "User-Agent": "salver-mcp-launcher" } }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        res.resume();
        const next = new URL(res.headers.location, url).toString();
        download(next, dest, hops + 1).then(resolve, reject);
        return;
      }
      if (res.statusCode !== 200) {
        res.resume();
        reject(new Error(`download failed: HTTP ${res.statusCode} for ${url}`));
        return;
      }
      const file = fs.createWriteStream(dest);
      res.pipe(file);
      file.on("finish", () => file.close(resolve));
      file.on("error", (err) => {
        file.close();
        reject(err);
      });
    });
    req.on("error", reject);
  });
}

function downloadText(url) {
  return new Promise((resolve, reject) => {
    const tmp = path.join(require("os").tmpdir(), `salver-mcp-sum-${process.pid}.txt`);
    download(url, tmp)
      .then(() => {
        const text = fs.readFileSync(tmp, "utf8");
        fs.unlinkSync(tmp);
        resolve(text);
      })
      .catch(reject);
  });
}

function sha256(file) {
  const hash = crypto.createHash("sha256");
  hash.update(fs.readFileSync(file));
  return hash.digest("hex");
}

async function main() {
  const asset = assetName();
  if (!asset) {
    console.error(
      `salver-mcp: no prebuilt binary for ${process.platform}/${process.arch}.\n` +
        `Build from source instead: cargo build --release -p salver-mcp  (https://github.com/${REPO})`
    );
    process.exit(1);
  }
  const vendorDir = path.join(__dirname, "..", "vendor");
  const binPath = path.join(vendorDir, asset);
  if (!fs.existsSync(binPath)) {
    fs.mkdirSync(vendorDir, { recursive: true });
    const base = `https://github.com/${REPO}/releases/download/v${VERSION}`;
    const sumName = `salver-mcp-v${VERSION}-sha256.txt`;
    console.error(`salver-mcp: downloading ${asset} (one time)…`);
    const sums = await downloadText(`${base}/${sumName}`);
    let expected = null;
    for (const line of sums.split(/\r?\n/)) {
      const match = line.match(/^([a-f0-9]{64})\s+\*?(\S+)\s*$/i);
      if (match && match[2] === asset) expected = match[1].toLowerCase();
    }
    if (!expected) {
      throw new Error(`no checksum published for ${asset} in ${sumName}`);
    }
    const tmp = binPath + ".tmp";
    try {
      await download(`${base}/${asset}`, tmp);
      const got = sha256(tmp);
      if (got !== expected) {
        throw new Error(`checksum mismatch for ${asset}: expected ${expected}, got ${got}`);
      }
      fs.renameSync(tmp, binPath);
      if (process.platform !== "win32") fs.chmodSync(binPath, 0o755);
    } catch (err) {
      if (fs.existsSync(tmp)) fs.unlinkSync(tmp);
      throw err;
    }
  }
  const child = spawn(binPath, process.argv.slice(2), { stdio: "inherit" });
  const forward = (sig) => {
    if (!child.killed) child.kill(sig);
  };
  process.on("SIGINT", () => forward("SIGINT"));
  process.on("SIGTERM", () => forward("SIGTERM"));
  if (process.platform !== "win32") {
    process.on("SIGHUP", () => forward("SIGHUP"));
  }
  child.on("error", (err) => {
    console.error(`salver-mcp: failed to start the server binary: ${err.message}`);
    process.exit(1);
  });
  child.on("exit", (code, signal) => {
    if (signal) {
      process.kill(process.pid, signal);
      return;
    }
    process.exit(code === null ? 1 : code);
  });
}

main().catch((e) => {
  console.error(`salver-mcp: ${e.message}`);
  process.exit(1);
});
