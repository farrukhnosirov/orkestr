#!/usr/bin/env node
// Builds a signed `.orkm` external module package (Orkestr 2.0, stage 4).
//
//   node scripts/modules/pack.mjs <module-dir> [--out <file.orkm>] [--key <key.json>] [--unsigned]
//
// <module-dir> holds `orkestr-module.json` and, optionally,
// `orkestr-module.build.json`:
//
//   {
//     "bundles": [
//       { "input": "src/backend.mjs", "output": "backend/main.mjs", "platform": "node" },
//       { "input": "src/panel.mjs", "output": "ui/panel.js", "platform": "browser" }
//     ],
//     "static": ["ui"]
//   }
//
// Bundles are built with rolldown (installed with Vite in this monorepo);
// `@orkestr/*` imports resolve to the workspace package sources. Browser
// bundles are classic IIFE scripts (a sandboxed page has an opaque origin).
//
// Signing: the package is signed with an ed25519 publisher key — the same
// scheme as `.orkp` plugins (`orkestr_plugins::signing`): sha256 over
// "orkestr-plugin-content-v1\n" + "<path>\n<sha256 hex>\n" per file (sorted,
// `signature.json` excluded), message "orkestr-package-signature-v1\n<digest>".
// Without `--key`, a development key is created once at
// `<module-dir>/.orkestr-dev-key.json` (keep it out of git). Orkestr accepts
// it when the key is trusted (`ORKESTR_PLUGINS_TRUSTED_KEYS=<public key>` or
// the trusted keys list) or in module dev mode (`ORKESTR_MODULES_DEV=1`).

import { createHash, createPrivateKey, createPublicKey, randomBytes, sign } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateRawSync } from "node:zlib";

const MANIFEST = "orkestr-module.json";
const BUILD = "orkestr-module.build.json";
const SIGNATURE = "signature.json";
const CONTENT_PREFIX = "orkestr-plugin-content-v1\n";
const SIGNATURE_PREFIX = "orkestr-package-signature-v1\n";
const PKCS8_ED25519_PREFIX = Buffer.from("302e020100300506032b657004220420", "hex");
const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");

function fail(msg) {
  console.error(`pack: ${msg}`);
  process.exit(1);
}

function parseArgs(argv) {
  const out = { dir: null, out: null, key: null, unsigned: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--out") out.out = argv[++i];
    else if (a === "--key") out.key = argv[++i];
    else if (a === "--unsigned") out.unsigned = true;
    else if (a === "--help" || a === "-h") {
      console.log("usage: node scripts/modules/pack.mjs <module-dir> [--out <file.orkm>] [--key <key.json>] [--unsigned]");
      process.exit(0);
    } else if (!out.dir) out.dir = a;
    else fail(`unexpected argument ${a}`);
  }
  if (!out.dir) fail("missing <module-dir> (see --help)");
  return out;
}

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** Same rules as `orkestr_plugins::package::normalize_entry` (subset that matters for our own files). */
function checkEntry(name) {
  if (!name || name.length > 255 || name.startsWith("/") || /[\\:\x00-\x1f]/.test(name)) fail(`unsafe file name ${name}`);
  for (const c of name.split("/")) {
    if (!c || c === "." || c === ".." || /[. ]$/.test(c)) fail(`unsafe file name ${name}`);
  }
  return name;
}

function walk(root, dir, files) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith(".")) continue;
    const full = join(dir, entry.name);
    if (entry.isSymbolicLink()) fail(`${full}: symbolic links are not allowed in a package`);
    if (entry.isDirectory()) walk(root, full, files);
    else if (entry.isFile()) files.set(checkEntry(relative(root, full).split(sep).join("/")), readFileSync(full));
  }
}

async function bundle(dir, b) {
  let rolldown;
  try {
    ({ rolldown } = await import("rolldown"));
  } catch {
    fail("bundles need `rolldown` (npm i -D rolldown), or list prebuilt files under `static`");
  }
  const src = (p) => join(REPO, "packages", p);
  const alias = {
    "@orkestr/module-sdk/ui": src("module-sdk/src/ui.ts"),
    "@orkestr/module-sdk/backend": src("module-sdk/src/backend.ts"),
    "@orkestr/module-sdk": src("module-sdk/src/index.ts"),
    "@orkestr/client": src("client/src/index.ts"),
    "@orkestr/protocol": src("protocol/src/index.ts"),
  };
  const node = b.platform === "node";
  const build = await rolldown({
    input: resolve(dir, b.input),
    platform: node ? "node" : "browser",
    resolve: { alias: existsSync(src("module-sdk")) ? alias : {}, conditionNames: ["source", "import", "default"] },
    logLevel: "warn",
  });
  const { output } = await build.generate({ format: node ? "esm" : "iife", sourcemap: false });
  await build.close();
  const chunk = output.find((o) => o.type === "chunk");
  if (!chunk) fail(`bundle ${b.input} produced no code`);
  return Buffer.from(chunk.code, "utf8");
}

function loadKey(path, create) {
  if (!existsSync(path)) {
    if (!create) fail(`key file ${path} not found`);
    writeFileSync(path, JSON.stringify({ seed: randomBytes(32).toString("base64") }, null, 2) + "\n", { mode: 0o600 });
    console.log(`pack: created development key ${path} (keep it secret, do not commit it)`);
  }
  const seed = Buffer.from(JSON.parse(readFileSync(path, "utf8")).seed ?? "", "base64");
  if (seed.length !== 32) fail(`${path}: "seed" must be 32 bytes of base64`);
  const privateKey = createPrivateKey({ key: Buffer.concat([PKCS8_ED25519_PREFIX, seed]), format: "der", type: "pkcs8" });
  const publicRaw = createPublicKey(privateKey).export({ format: "der", type: "spki" }).subarray(-32);
  return { privateKey, publicRaw };
}

function signFiles(files, key) {
  const names = [...files.keys()].filter((n) => n !== SIGNATURE).sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
  const h = createHash("sha256").update(CONTENT_PREFIX);
  for (const n of names) h.update(`${n}\n${sha256(files.get(n))}\n`);
  const digest = h.digest("hex");
  const signature = sign(null, Buffer.from(SIGNATURE_PREFIX + digest), key.privateKey);
  const fingerprint = sha256(key.publicRaw);
  return {
    file: { keyId: fingerprint.slice(0, 16), publicKey: key.publicRaw.toString("base64"), signature: signature.toString("base64") },
    fingerprint,
  };
}

/** Minimal zip writer (deflate, UTF-8 names, fixed timestamps for reproducible packages). */
function writeZip(files) {
  const parts = [];
  const central = [];
  let offset = 0;
  const DOS_TIME = 0;
  const DOS_DATE = (0 << 9) | (1 << 5) | 1; // 1980-01-01
  const names = [...files.keys()].sort();
  for (const name of names) {
    const data = files.get(name);
    const nameBuf = Buffer.from(name, "utf8");
    const packed = deflateRawSync(data, { level: 9 });
    const crc = crc32(data) >>> 0;
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6);
    local.writeUInt16LE(8, 8);
    local.writeUInt16LE(DOS_TIME, 10);
    local.writeUInt16LE(DOS_DATE, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(packed.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    local.writeUInt16LE(0, 28);
    parts.push(local, nameBuf, packed);
    const cd = Buffer.alloc(46);
    cd.writeUInt32LE(0x02014b50, 0);
    cd.writeUInt16LE(20, 4);
    cd.writeUInt16LE(20, 6);
    cd.writeUInt16LE(0x0800, 8);
    cd.writeUInt16LE(8, 10);
    cd.writeUInt16LE(DOS_TIME, 12);
    cd.writeUInt16LE(DOS_DATE, 14);
    cd.writeUInt32LE(crc, 16);
    cd.writeUInt32LE(packed.length, 20);
    cd.writeUInt32LE(data.length, 24);
    cd.writeUInt16LE(nameBuf.length, 28);
    cd.writeUInt32LE(offset, 42);
    central.push(cd, nameBuf);
    offset += local.length + nameBuf.length + packed.length;
  }
  const cdBuf = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(names.length, 8);
  end.writeUInt16LE(names.length, 10);
  end.writeUInt32LE(cdBuf.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, cdBuf, end]);
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const dir = resolve(args.dir);
  const manifestPath = join(dir, MANIFEST);
  if (!existsSync(manifestPath)) fail(`${manifestPath} not found`);
  const manifestBytes = readFileSync(manifestPath);
  const manifest = JSON.parse(manifestBytes.toString("utf8"));
  if (typeof manifest.id !== "string" || typeof manifest.version !== "string" || manifest.abi !== 1) {
    fail(`${MANIFEST}: id, version and "abi": 1 are required (full validation happens on install)`);
  }
  const build = existsSync(join(dir, BUILD)) ? JSON.parse(readFileSync(join(dir, BUILD), "utf8")) : { static: ["ui"] };

  const files = new Map();
  for (const s of build.static ?? []) {
    const full = resolve(dir, s);
    if (!full.startsWith(dir + sep) || !existsSync(full)) fail(`static path ${s} is missing or outside the module`);
    if (statSync(full).isDirectory()) walk(dir, full, files);
    else files.set(checkEntry(relative(dir, full).split(sep).join("/")), readFileSync(full));
  }
  for (const b of build.bundles ?? []) {
    files.set(checkEntry(b.output), await bundle(dir, b));
  }
  files.set(MANIFEST, manifestBytes);
  files.delete(SIGNATURE);

  let signer = null;
  if (!args.unsigned) {
    const key = loadKey(args.key ? resolve(args.key) : join(dir, ".orkestr-dev-key.json"), !args.key);
    const { file, fingerprint } = signFiles(files, key);
    files.set(SIGNATURE, Buffer.from(JSON.stringify(file, null, 2) + "\n"));
    signer = { ...file, fingerprint };
  }

  const out = resolve(args.out ?? join(dir, "dist", `${manifest.id}-${manifest.version}.orkm`));
  mkdirSync(dirname(out), { recursive: true });
  const zip = writeZip(files);
  writeFileSync(out, zip);
  console.log(`pack: ${out} (${files.size} files, ${zip.length} bytes, sha256 ${sha256(zip)})`);
  if (signer) {
    console.log(`pack: signed by key ${signer.keyId} (fingerprint ${signer.fingerprint})`);
    console.log(`pack: public key ${signer.publicKey}`);
  } else {
    console.log("pack: unsigned — installs only with ORKESTR_MODULES_DEV=1");
  }
}

main().catch((e) => fail(e?.stack ?? String(e)));
