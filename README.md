# TorBoard

A forum with no server. A community is a set of small signed text records that every member keeps a copy of. Nobody owns or moderates it, and each person decides what they see.

This is a prototype: a command-line tool that proves the risky parts, and the first version of a desktop app. **It is not ready for real use.** Its formats can still change, and other peers can see your IP address.

## Try it

You need [Rust](https://rustup.rs) 1.100 or newer.

```sh
cargo build --release
alias torboard=target/release/torboard

torboard account create
torboard community create "Linux" --description "All about Linux"
torboard main-topic <community> "Kernel" --description "What runs underneath"
torboard topic <community> --nick kevin --main Kernel --title "Hello" "The first post"
torboard run --port 4001
```

`run` prints the addresses others can use. Someone else joins with:

```sh
torboard account create
torboard community join "torboard:<community id>?peer=<address>"
torboard read <community>
torboard run --peer <address>
```

Creating a community takes about 5 minutes of computing, and so does an account's first post in one. Add `--join-minutes 0 --post-seconds 0` when creating a community just for testing. `torboard help` lists everything else.

Everything is stored in `torboard-data` as plain text, apart from `account.key`, which must stay secret. The command-line tool keeps that key in an ordinary file. The desktop app uses the operating system's password store.

## The desktop app

The `app` folder holds the start of the desktop app. It runs the same engine as the command-line tool. You can create or restore an account, create, join and invite people to communities, and read them, also without internet. A map shows the communities that members have linked to, and an activity page shows what is being copied. Settings can limit the app to a VPN, on Linux only so far. A thread can be printed or saved as PDF, and a short tutorial greets newcomers. You can add main topics, write posts and reply. Signing each one takes a few seconds of computing, and minutes for the first one in a community. It goes on after a restart. Your own posts show how many other computers are known to hold them. You can edit them or take them back. Selecting a name opens a profile with everything that account has posted in your communities, and you can block it there. You can also publish a block list or follow one by another member. Home shows what is new in the posts and main topics you follow, and system notifications do too. A search opens over any page and finds posts, replies, people, main topics and communities on your computer. A post, a thread or everything an account signed can be saved as evidence, in a folder that anyone can check without TorBoard. New accounts see how many posts they have left today.

You need Rust, [Node.js](https://nodejs.org) 22 or newer, and [what Tauri needs](https://v2.tauri.app/start/prerequisites/) on your operating system.

```sh
cd app
npm ci
npm run tauri dev     # try it
npm run tauri build   # make an installer, in target/release/bundle
```

It stays offline until you have an account and agree to go online. The account's 12 words are kept in the operating system's password store, or in a file if there is none and you allow it. Set `TORBOARD_HOME` to use another folder. If that folder has an account from the command-line tool, the app uses it.

| Shortcut (⌘ instead of Ctrl on a Mac) | |
|---|---|
| Ctrl+K | Search |
| Ctrl+T, Ctrl+W | New tab, close tab |
| Ctrl+Shift+T | Reopen the last closed tab |
| Ctrl+Tab, Ctrl+Shift+Tab (Ctrl on a Mac too) | Next tab, previous tab |
| Alt+←, Alt+→ (⌘[, ⌘] on a Mac) | Back, forward |
| Ctrl+P | Print the thread, or save it as PDF |
| Ctrl+1 to Ctrl+8, Ctrl+9 | That tab, the last tab |

Pull requests build the app on Windows, macOS and Linux and check that it opens.

## Releases

Installed apps look for a newer [release](https://github.com/kevindaus/TorBoard/releases) when they start and every 6 hours, and install it when their owner says so. They refuse anything not signed with the project's key. Whoever has that key decides what runs on everyone's computer, so it stays off GitHub.

Once, before the first release:

1. In `app`, run `npm run tauri signer generate -- -w ~/torboard.key` and choose a password. Do the same for a spare, `~/torboard-spare.key`.
2. Put the contents of `torboard.key.pub` and `torboard-spare.key.pub` on their own lines in `app/src-tauri/update-keys.txt`, and commit that. Until then, installed apps cannot update themselves.
3. Move the spare to a USB stick kept somewhere else. If both keys are lost, installed apps can never update again.

For each release:

1. Set the new version in `Cargo.toml` and commit it.
2. `git tag v0.2.0 && git push origin v0.2.0`. GitHub builds the installers and puts them in a draft release.
3. Try the installers and edit the release's notes, which the app shows.
4. In `app`, run `npm run release -- v0.2.0 ~/torboard.key`. It needs [`gh`](https://cli.github.com). It signs the installers on your computer and publishes the release.

The app never contacts GitHub while it is limited to a VPN, because that request could leave by the normal connection.

## Test between two homes

This is the one Phase 2 check that a single computer cannot do. It needs two homes on different internet connections, and a third peer that both can reach, such as a small rented server. The third peer only introduces them.

1. On the server: `torboard run --port 4001 --public /ip4/<server IP>/udp/4001/quic-v1`
2. In both homes, join the same community through the server, then: `torboard run --peer /ip4/<server IP>/udp/4001/quic-v1`
3. Wait for `direct connection made through the router`.
4. Stop the server, post from one home, and read in the other.

If step 3 never appears, that pair of routers needs a relay. Please note which routers they were.

## Tests

```sh
cargo test                             # rules, storage, sync, BitTorrent
cargo test -p torboard-app             # the app, after `npm run build` in app
(cd app && npm test)                   # the app's window
sudo tests/phase2.sh                   # real programs behind pretend home routers
sudo STRICT=1 tests/phase2.sh          # the same with stricter routers
sudo tests/vpn.sh                      # nothing leaks when a VPN drops
sudo tests/many.py 30                  # many real copies at once
cargo run --release --example puzzle -p torboard-core
cargo run --release --example large -p torboard-engine
```

The scripts in `tests` need Linux and a finished `cargo build`.

## Layout

| Crate | Purpose |
|---|---|
| `torboard-core` | The rules. No network and no disk. |
| `torboard-store` | Files on disk |
| `torboard-net` | Finding members and talking to them, with libp2p |
| `torboard-torrent` | History files over BitTorrent, with librqbit |
| `torboard-engine` | Joins the four above into a working member |
| `torboard-cli` | The `torboard` command |
| `app/src-tauri` | The app's window and its link to the engine |
| `app/src` | What the window shows, in Vue |

`vendor` holds two libraries with small changes. See [vendor/README.md](vendor/README.md).

## Known gaps

- The limits go by IP address. Someone with many addresses gets many shares, though at most 8 answers are worked out at once.
- Requests to the shared index that helps members find each other have no limit of their own.
- Posts written during a long time offline look the same as posts with a false date. Other members store them all, but pass on only 10 a day.
- History files are packed only when you run `segment seal`, and are not merged into larger ones.
- `--only-device` works on Linux only.
- With `--only-device`, a VPN's own kill switch is still needed: once TorBoard has closed, the operating system may answer late packets over the normal connection. Your account is also the same with and without the VPN, and only the network identity differs.

## Licence

GPL-3.0-or-later. See [LICENSE](LICENSE). The code in `vendor` keeps its own licences.
