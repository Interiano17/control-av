// Stops a release that the installed apps would reject. Used by .github/workflows/release.yml.
//
//   node scripts/check-release.mjs config v1.2.3
//   node scripts/check-release.mjs manifest v1.2.3 latest.json

import { readFileSync } from "node:fs";

const PLATFORM = "windows-x86_64";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

function fail(message) {
  console.error(`::error::${message}`);
  process.exit(1);
}

/** Identifier shared by a key and its signatures: 8 bytes after the algorithm, in the second line. */
function keyId(encoded, name) {
  const line = Buffer.from(encoded, "base64").toString("utf8").split("\n")[1] ?? "";
  const bytes = Buffer.from(line, "base64");
  if (bytes.length < 42) fail(`${name} no tiene el formato esperado.`);
  return bytes.subarray(2, 10).toString("hex");
}

const [mode, tag, manifestPath] = process.argv.slice(2);
const version = read("src-tauri/Cargo.toml").match(/^version = "(.+)"$/m)?.[1];
const { pubkey } = JSON.parse(read("src-tauri/tauri.conf.json")).plugins.updater;

if (!version || tag !== `v${version}`) {
  fail(`El tag es ${tag}, pero la versión en src-tauri/Cargo.toml es ${version}.`);
}
if (!pubkey) fail("Falta la llave pública en src-tauri/tauri.conf.json. Revisa docs/releasing.md.");

// The published app must not control real equipment yet. Only the trial one does.
const defaults = read("src-tauri/Cargo.toml").match(/^default\s*=\s*\[([^\]]*)\]/m)?.[1] ?? "";
const builds = read(".github/workflows/release.yml") + read("src-tauri/tauri.conf.json") + read("package.json");
if (/real-equipment/.test(defaults + builds) || /--all-features/.test(builds)) {
  fail("La versión publicada activaría el control del equipo real (real-equipment). Revisa docs/releasing.md.");
}

const expected = keyId(pubkey, "La llave pública");

if (mode === "manifest") {
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  const platform = manifest.platforms?.[PLATFORM];
  if (manifest.version !== version) fail(`latest.json dice versión ${manifest.version}.`);
  if (!platform?.url || !platform.signature) fail(`latest.json no incluye ${PLATFORM}.`);
  if (keyId(platform.signature, "La firma") !== expected) {
    fail("La llave privada de los Secrets no corresponde a la llave pública de src-tauri/tauri.conf.json.");
  }
} else if (mode !== "config") {
  fail(`Modo desconocido: ${mode}.`);
}
console.log(`Todo listo para ${tag}.`);
