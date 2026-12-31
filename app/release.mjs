// Signs a release with the key on this computer and publishes it.
//
//   npm run release -- v0.2.0 path/to/torboard.key
//     Takes the draft release from GitHub. Needs the GitHub command-line tool
//     (gh), signed in.
//
//   npm run release -- v0.2.0 path/to/torboard.key path/to/installers
//     Works without GitHub. Makes a folder called "updates" there, from which
//     TorBoard passes the release on to other members. See the README.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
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
// Members check installers piece by piece. The app uses the same size.
const PIECE = 1024 * 1024;

const [tag, key, installers] = process.argv.slice(2);
if (!/^v\d+\.\d+\.\d+$/.test(tag ?? "") || !key) {
  console.error("Usage: npm run release -- v0.2.0 path/to/torboard.key [path/to/installers]");
  process.exit(1);
}
const version = tag.slice(1);
const gh = (...args) => execFileSync("gh", [...args, "--repo", REPOSITORY], { encoding: "utf8" });
const tauri = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");

let folder = installers && resolve(installers);
let notes = "";
if (folder) {
  const file = join(folder, "notes.txt");
  if (existsSync(file)) notes = readFileSync(file, "utf8").trim();
} else {
  const release = JSON.parse(gh("release", "view", tag, "--json", "isDraft,body"));
  if (!release.isDraft) throw new Error(`${tag} is published already.`);
  notes = release.body;
  folder = mkdtempSync(join(tmpdir(), "torboard-release-"));
  console.log(`Downloading ${tag} to ${folder}`);
  gh("release", "download", tag, "--dir", folder);
}

// Asks for the key's password.
function sign(file) {
  const path = join(folder, file);
  const options = ["--private-key-path", resolve(key), "--app-version", version];
  execFileSync(process.execPath, [tauri, "signer", "sign", ...options, path], { stdio: "inherit" });
  return readFileSync(`${path}.sig`, "utf8").trim();
}

function piecesOf(bytes) {
  const count = Math.ceil(bytes.length / PIECE);
  const piece = (n) => bytes.subarray(n * PIECE, (n + 1) * PIECE);
  return Array.from({ length: count }, (_, n) => createHash("sha256").update(piece(n)).digest("hex"));
}

const platforms = {};
for (const [platform, ending] of Object.entries(INSTALLERS)) {
  const file = `TorBoard_${version}${ending}`;
  if (!existsSync(join(folder, file))) {
    if (!installers) throw new Error(`The release has no ${file}.`);
    console.warn(`There is no ${file}, so those computers get no update.`);
    continue;
  }
  const bytes = readFileSync(join(folder, file));
  platforms[platform] = {
    url: `https://github.com/${REPOSITORY}/releases/download/${tag}/${file}`,
    signature: sign(file),
    bytes: bytes.length,
    pieces: piecesOf(bytes),
  };
}
if (!Object.keys(platforms).length) throw new Error(`${folder} has no installers of version ${version}.`);

// Members pass this text on, so it is signed as well.
const about = { version, notes, pub_date: new Date().toISOString(), platforms };
const text = JSON.stringify(about);
writeFileSync(join(folder, "release.txt"), text);
const signed = { text, signature: sign("release.txt") };

if (installers) {
  // As TorBoard itself keeps them.
  const updates = join(folder, "updates");
  mkdirSync(updates, { recursive: true });
  writeFileSync(join(updates, "release.json"), JSON.stringify(signed));
  for (const platform of Object.keys(platforms)) {
    const file = `TorBoard_${version}${INSTALLERS[platform]}`;
    copyFileSync(join(folder, file), join(updates, `${version}_${platform}`));
  }
  console.log(`Quit TorBoard, put ${updates} into its data folder, and open it again.`);
} else {
  // The updater reads the first part.
  const manifest = join(folder, "latest.json");
  writeFileSync(manifest, JSON.stringify({ ...about, signed }, null, 2));
  gh("release", "upload", tag, manifest, "--clobber");
  gh("release", "edit", tag, "--draft=false", "--latest");
  console.log(`Published ${tag}. Installed apps will offer it within a few hours.`);
}
