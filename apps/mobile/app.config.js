// Dynamic additions on top of app.json:
// - Firebase config only when present (real FCM delivery is optional; see ADR-0037);
// - Android versionCode derived from `expo.version` (X.Y.Z → X*10000 + Y*100 + Z,
//   e.g. 2.1.0 → 20100), so it grows with every release without a second number to bump;
// - release signing from a key outside the repository (plugins/withAndroidReleaseSigning.js).
const fs = require("node:fs");
const path = require("node:path");

/** `X.Y.Z[-pre]` → monotonic Android versionCode (Y, Z < 100). */
function versionCodeFor(version) {
  const m = /^(\d+)\.(\d+)\.(\d+)/.exec(String(version ?? ""));
  if (!m) throw new Error(`app.json: expo.version "${version}" is not X.Y.Z`);
  const [major, minor, patch] = m.slice(1).map(Number);
  if (minor > 99 || patch > 99) throw new Error(`app.json: minor/patch of ${version} must be < 100 for the versionCode scheme`);
  return major * 10000 + minor * 100 + patch;
}

module.exports = ({ config }) => {
  config.android = { ...config.android, versionCode: versionCodeFor(config.version) };
  const gsf = path.join(__dirname, "google-services.json");
  if (fs.existsSync(gsf)) {
    config.android = { ...config.android, googleServicesFile: "./google-services.json" };
  }
  config.plugins = [...(config.plugins ?? []), "./plugins/withAndroidReleaseSigning"];
  return config;
};

module.exports.versionCodeFor = versionCodeFor;
