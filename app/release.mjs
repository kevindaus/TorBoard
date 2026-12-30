// Signs a draft release with the key on this computer and publishes it.
// Usage: npm run release -- v0.2.0 path/to/torboard.key
// Needs the GitHub command-line tool (gh), signed in.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const REPOSITORY = "kevindaus/TorBoard";
// What the updater calls each kind of installer, and how its file name ends.
const INSTALLERS = {
  "windows-x86_64": "_x64-setup.exe",
  "darwin-aarch64": "_aarch64.app.tar.gz",
  "linux-x86_64-appimage": "_amd64.AppImage",
  "linux-x86_64-deb": "_amd64.deb",
};

const [tag, key] = process.argv.slice(2);
if (!/^v\d+\.\d+\.\d+$/.test(tag ?? "") || !key) {
  console.error("Usage: npm run release -- v0.2.0 path/to/torboard.key");
  process.exit(1);
}
const version = tag.slice(1);
const gh = (...args) => execFileSync("gh", [...args, "--repo", REPOSITORY], { encoding: "utf8" });
const tauri = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");

const release = JSON.parse(gh("release", "view", tag, "--json", "isDraft,body"));
if (!release.isDraft) throw new Error(`${tag} is published already.`);
const folder = mkdtempSync(join(tmpdir(), "torboard-release-"));
console.log(`Downloading ${tag} to ${folder}`);
gh("release", "download", tag, "--dir", folder);

const files = readdirSync(folder);
const platforms = {};
for (const [platform, ending] of Object.entries(INSTALLERS)) {
  const file = `TorBoard_${version}${ending}`;
  if (!files.includes(file)) throw new Error(`The release has no ${file}.`);
  // Asks for the key's password.
  execFileSync(
    process.execPath,
    [tauri, "signer", "sign", "--private-key-path", resolve(key), "--app-version", version, join(folder, file)],
    { stdio: "inherit" },
  );
  platforms[platform] = {
    url: `https://github.com/${REPOSITORY}/releases/download/${tag}/${file}`,
    signature: readFileSync(join(folder, `${file}.sig`), "utf8").trim(),
  };
}

const manifest = join(folder, "latest.json");
const pub_date = new Date().toISOString();
writeFileSync(manifest, JSON.stringify({ version, notes: release.body, pub_date, platforms }, null, 2));
gh("release", "upload", tag, manifest, "--clobber");
gh("release", "edit", tag, "--draft=false", "--latest");
console.log(`Published ${tag}. Installed apps will offer it within a few hours.`);
