// Writes the update manifest (latest.json) that installed copies read from the newest GitHub
// release: `node scripts/latest-json.mjs <version> <setup.exe> [<mac .app.tar.gz>]`.
// Every file must already have its .sig next to it (tauri signer sign --app-version <version>).
import { readFileSync } from "node:fs";
import { basename } from "node:path";

const [version, exe, mac] = process.argv.slice(2);
if (!version || !exe) {
  console.error("usage: latest-json.mjs <version> <setup.exe> [<mac .app.tar.gz>]");
  process.exit(2);
}
const repo = process.env.GITHUB_REPOSITORY || "JeremiahJenkies/HumbleBountyHunter";
function platform(file) {
  const signature = readFileSync(`${file}.sig`, "utf8").trim();
  if (!Buffer.from(signature, "base64").toString("utf8").includes(`version:${version}`)) {
    console.error(`the signature of ${basename(file)} is not bound to version ${version}`);
    process.exit(1);
  }
  return { signature, url: `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(basename(file))}` };
}
let notes = "";
try {
  notes = readFileSync(`docs/release-notes/${version}.md`, "utf8").trim();
} catch {
  // No notes file: the update still installs, the app just shows no "what's new".
}
const win = platform(exe);
const platforms = { "windows-x86_64": win, "windows-x86_64-nsis": win };
// One Mac app holds both kinds of processor.
if (mac) platforms["darwin-aarch64"] = platforms["darwin-x86_64"] = platform(mac);
process.stdout.write(JSON.stringify({ version, notes, pub_date: new Date().toISOString(), platforms }, null, 2) + "\n");
