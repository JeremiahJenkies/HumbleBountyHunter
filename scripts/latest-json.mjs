// Writes the update manifest (latest.json) that installed copies read from the newest GitHub
// release: `node scripts/latest-json.mjs <version> <path to the NSIS setup .exe>`.
// The .exe must already have its .sig next to it (tauri signer sign --app-version <version>).
import { readFileSync } from "node:fs";
import { basename } from "node:path";

const [version, exe] = process.argv.slice(2);
if (!version || !exe) {
  console.error("usage: latest-json.mjs <version> <setup.exe>");
  process.exit(2);
}
const repo = process.env.GITHUB_REPOSITORY || "JeremiahJenkies/HumbleBountyHunter";
const signature = readFileSync(`${exe}.sig`, "utf8").trim();
const signed = Buffer.from(signature, "base64").toString("utf8");
if (!signed.includes(`version:${version}`)) {
  console.error(`the signature of ${basename(exe)} is not bound to version ${version}`);
  process.exit(1);
}
let notes = "";
try {
  notes = readFileSync(`docs/release-notes/${version}.md`, "utf8").trim();
} catch {
  // No notes file: the update still installs, the app just shows no "what's new".
}
const url = `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(basename(exe))}`;
const platform = { signature, url };
const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": platform, "windows-x86_64-nsis": platform },
};
process.stdout.write(JSON.stringify(manifest, null, 2) + "\n");
