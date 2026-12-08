#!/usr/bin/env node
// salver-mcp launcher (zero dependencies).
//
// The real server is a small Rust binary published on GitHub Releases.
// This script downloads the binary for your OS on first run, caches it
// next to this file, and then runs it with your arguments and stdio —
// so MCP clients can simply use:  npx -y salver-mcp
"use strict";

const fs = require("fs");
const path = require("path");
const https = require("https");
const { spawnSync } = require("child_process");

const VERSION = process.env.SALVER_MCP_VERSION || require("../package.json").version;
const REPO = "foisalislambd/salver";

function assetName() {
  const { platform, arch } = process;
  if (platform === "linux" && arch === "x64") return `salver-mcp-v${VERSION}-linux-x86_64`;
  if (platform === "darwin") return `salver-mcp-v${VERSION}-macos`;
  if (platform === "win32" && arch === "x64") return `salver-mcp-v${VERSION}-windows-x86_64.exe`;
  return null;
}

function download(url, dest) {
  return new Promise((resolve, reject) => {
    const get = (u) =>
      https
        .get(u, { headers: { "User-Agent": "salver-mcp-launcher" } }, (res) => {
          if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
            res.resume();
            get(res.headers.location);
            return;
          }
          if (res.statusCode !== 200) {
            res.resume();
            reject(new Error(`download failed: HTTP ${res.statusCode} for ${u}`));
            return;
          }
          const file = fs.createWriteStream(dest);
          res.pipe(file);
          file.on("finish", () => file.close(resolve));
          file.on("error", reject);
        })
        .on("error", reject);
    get(url);
  });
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
    const url = `https://github.com/${REPO}/releases/download/v${VERSION}/${asset}`;
    console.error(`salver-mcp: downloading ${asset} (one time)…`);
    const tmp = binPath + ".tmp";
    await download(url, tmp);
    fs.renameSync(tmp, binPath);
    if (process.platform !== "win32") fs.chmodSync(binPath, 0o755);
  }
  const child = spawnSync(binPath, process.argv.slice(2), { stdio: "inherit" });
  if (child.error) {
    console.error(`salver-mcp: failed to start the server binary: ${child.error.message}`);
    process.exit(1);
  }
  process.exit(child.status === null ? 1 : child.status);
}

main().catch((e) => {
  console.error(`salver-mcp: ${e.message}`);
  process.exit(1);
});
