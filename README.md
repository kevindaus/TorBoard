# TorBoard

A forum with no server. A community is a set of small signed text records that every member keeps a copy of. Nobody owns or moderates it, and each person decides what they see.

**It is not ready for real use.** This is an early version of a desktop app, with a command-line tool that proves the risky parts. Its formats can still change, and other members can see your IP address.

![The same post open on two computers. Each shows that its own message has reached the other.](docs/two-computers.png)

[Philosophy](#philosophy) · [Tutorial](#tutorial) · [Command-line tool](#the-command-line-tool) · [Build the app](#build-the-desktop-app) · [Known gaps](#known-gaps)

## Philosophy

Most forums live on somebody's server. Whoever runs it pays the bill, decides what may be said, and can switch it off. TorBoard removes the server, so that no one holds that power and no one carries that cost.

- **Nobody is in charge.** A community has no owner and no moderators. Whoever starts one gets no special powers over it.
- **No gatekeeper and no political filter.** You need no email address, phone number or permission to join. The project does not decide which opinions are acceptable.
- **You choose what you see.** You can block an account, or follow a block list kept by someone you trust. That changes what your computer shows, stores and passes on. It removes nothing for everyone else.
- **Freedom comes with accountability.** Every post is signed with its author's key. Nicknames can change, but the key behind them does not. Edits keep the original, and taking a post back does not erase other people's copies.
- **The record belongs to everyone.** Posts are plain text that a simple editor can open. If someone does harm with their words, anyone can save them as evidence and check it without TorBoard.
- **Slow is fine, tampered with is not.** A post may take a while to reach everyone. Each computer checks its signature before accepting it, so nobody can alter it or add to it on the way.
- **Honest about the limits.** TorBoard does not make you anonymous. Members connect directly and can see each other's IP addresses, unless they use a VPN. A signature proves which key wrote something, not which person.

Posts are text only for now. Sharing files comes later, once there is a sound way to block known child abuse material from the start.

One day this could also serve open science: colleagues exchanging ideas and data with no server to run and no cloud account to open. That is a hope, not a feature yet.

## Tutorial

This takes you from nothing to your first conversation. You need two people, each with TorBoard on their own computer.

### 1. Get the app

There is no release yet. You can [build the app yourself](#build-the-desktop-app), or download a test build:

1. Sign in to GitHub and open the [latest successful builds](https://github.com/kevindaus/TorBoard/actions/workflows/app.yml?query=is%3Asuccess).
2. Choose the newest one and download `TorBoard-Windows`, `TorBoard-macOS` (Apple silicon only) or `TorBoard-Linux` at the bottom of its page.
3. Unzip it and open the installer inside. Windows and macOS will warn you, because test builds are not signed.

### 2. Create your account

1. Type a nickname and select **Create account**. The account is a secret key made on your computer. There is no password.
2. Write down the 12 words on paper. They are the only way back into your account if you lose this computer, and anyone who has them can post as you.
3. Choose how to connect. Other members can see your IP address, so turn on a VPN first if you mind that. TorBoard can also refuse to connect without the VPN.
4. Select **Continue and go online**. A short tour then shows you around the window.

Next to your nickname is a tag such as `13a5-48f8-7a1f-b46c`. Anyone can copy your nickname, but not your tag.

### 3. Join or create a community

Press **+** on the left.

- **To join**, paste a link from a member. Their TorBoard has to be open at that moment.
- **To create**, give it a name and a description. Neither can ever be changed. Your computer then works for about 5 minutes, sometimes 15, which stops spammers from making thousands.

### 4. Invite someone

Open the community, select **Invite people** and send them the link. Keep TorBoard open until they have joined. The link contains your IP address, so send it only to people who may know it.

If they cannot join, your two routers may be refusing to connect directly. That is a [known weak point](#test-between-two-homes) for now.

### 5. Write your first post

1. Select **New post**, then add a title and your text. A main topic is optional, and any member can add one with **+ Add a main topic**.
2. Select **Post**. Your first post in a community takes about 5 minutes of computing, sometimes 15. Later ones take seconds. You can keep reading meanwhile, and it carries on if you restart the app.
3. Watch the line under your post. **On 1 other computer** means that somebody else now has a copy.

A new account can normally post 10 times a day in a community during its first week there, counting replies and edits.

### 6. Decide what you see

- **Block someone:** select their name, then **Block**. Only you stop seeing them, and nobody is told.
- **Follow a block list:** go to **Settings**, then **Blocked accounts and lists**.
- **Follow a post or main topic:** open it and select **Follow**. News then appears on Home.

### 7. Use a second computer

You can use one account on two computers. Posts from either one show up on both, and the latest edit counts wherever you made it.

1. Install TorBoard on the second computer, choose **I already have an account** and type your 12 words.
2. On the first computer, open **Settings** and select **Copy my community links** under **Another computer**.
3. On the second one, press **+** and paste them all at once. Keep TorBoard open on the first until this is done.

Blocks, settings and what you follow are not copied. Never send your 12 words in a message, because anyone who has them can post as you.

### 8. Keep a record

- **Read offline.** Everything in your communities is already on your computer. **Settings** shows the folder.
- **Choose where it is kept.** Under **Storage** in **Settings**, select **Change folder**, for example to use another drive. TorBoard moves everything and starts again. You can also choose before you create your account. Avoid folders that iCloud, Dropbox, OneDrive or Google Drive copy to the internet.
- **Keep it running.** When you first close the window, TorBoard asks if it should go on without it, so that you still get news and others can get posts from you. Open or quit it from its icon near the clock. You can change this in **Settings**.
- **Search** it all with Ctrl+K.
- **Print** a thread, or save it as PDF, with Ctrl+P.
- **Save as evidence** makes a folder with the signed originals and instructions for checking them. It is in every thread and profile, and **Evidence** under a message saves just that one.

### Good to know

- You can edit a post or take it back, but others can still open the first version. Do not post anything you may need to erase.
- Posts travel only while members are online. If everyone else's computer is off, yours wait.

| Shortcut (⌘ instead of Ctrl on a Mac) | |
|---|---|
| Ctrl+K | Search |
| Ctrl+T, Ctrl+W | New tab, close tab |
| Ctrl+Shift+T | Reopen the last closed tab |
| Ctrl+Tab, Ctrl+Shift+Tab (Ctrl on a Mac too) | Next tab, previous tab |
| Alt+←, Alt+→ (⌘[, ⌘] on a Mac) | Back, forward |
| Ctrl+P | Print the thread, or save it as PDF |
| Ctrl+1 to Ctrl+8, Ctrl+9 | That tab, the last tab |

## The command-line tool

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

## Build the desktop app

The `app` folder holds the desktop app. It runs the same engine as the command-line tool.

You need Rust, [Node.js](https://nodejs.org) 22 or newer, and [what Tauri needs](https://v2.tauri.app/start/prerequisites/) on your operating system.

```sh
git clone https://github.com/kevindaus/TorBoard
cd TorBoard/app
npm ci
npm run tauri dev     # try it
npm run tauri build   # make an installer, in target/release/bundle
```

It stays offline until you have an account and agree to go online. The account's 12 words are kept in the operating system's password store, or in a file if there is none and you allow it. Set `TORBOARD_HOME` to use another folder, which the app then does not offer to change. If that folder has an account from the command-line tool, the app uses it.

Pull requests build the app on Windows, macOS and Linux and check that it opens.

## Releases

Installed apps look for a newer [release](https://github.com/kevindaus/TorBoard/releases) when they start and every 6 hours, and install it when their owner says so. They also ask the members they are connected to, so updates go on if GitHub is gone. Each computer keeps the newest installer that it downloaded and passes it on. They refuse anything not signed with the project's key. Whoever has that key decides what runs on everyone's computer, so it stays off GitHub.

Once, before the first release:

1. In `app`, run `npm run tauri signer generate -- -w ~/torboard.key` and choose a password. Do the same for a spare, `~/torboard-spare.key`.
2. Put the contents of `torboard.key.pub` and `torboard-spare.key.pub` on their own lines in `app/src-tauri/update-keys.txt`, and commit that. Until then, installed apps cannot update themselves.
3. Move the spare to a USB stick kept somewhere else. If both keys are lost, installed apps can never update again.

For each release:

1. Set the new version in `Cargo.toml` and commit it.
2. `git tag v0.2.0 && git push origin v0.2.0`. GitHub builds the installers and puts them in a draft release.
3. Try the installers and edit the release's notes, which the app shows.
4. In `app`, run `npm run release -- v0.2.0 ~/torboard.key`. It needs [`gh`](https://cli.github.com). It signs the installers and the release's text on your computer, which asks for the password 5 times, and publishes the release.

### Releases without GitHub

If GitHub is gone, build the installers elsewhere, put them in one folder under their usual names, and add a `notes.txt` if you like. In `app`, run `npm run release -- v0.2.0 ~/torboard.key <that folder>`. It makes a folder called `updates`. Quit TorBoard on a computer that other members can reach, put `updates` into its data folder, and open it again. Connected members hear of the new version within minutes and can install it from there. Each one that does passes it on.

The app never contacts GitHub while it is limited to a VPN, because that request could leave by the normal connection. Then it asks only other members.

## Always-on computers

Many home routers refuse connections from outside, so two homes often need a third computer that both can reach. It introduces them, and passes their traffic on if they cannot connect directly. A few small servers that are always on can do that for everyone. They have no say in any community, need no account, and hold no posts unless they join a community. They do see the IP addresses of those who connect, like every member.

You need a server with its own public IP address and a Linux with systemd, such as Ubuntu 24.04. The smallest one that a company rents out is enough to start with.

1. Copy `always-on/setup.sh` to it. Until there is a release, also build the program with `cargo build --release -p torboard-cli` on a similar Linux and copy `target/release/torboard`.
2. Run `sudo sh setup.sh torboard`, or only `sudo sh setup.sh` once there is a release. At the end it prints the server's address.
3. Add that address as a line in `crates/torboard-engine/always-on.txt`. The next version of the app then connects to it when it starts.

Each server takes up to 1,024 connections. It also keeps the newest installers that members have, so that updates can be found at any hour. Its key is in `/var/lib/private/torboard`. Back that up, because a new key means a new address.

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
sudo tests/vpn-macos.sh                # the same on a Mac, with wireguard-go
tests/vpn-windows.ps1                  # the same on Windows, with WireGuard
sudo tests/many.py 30                  # many real copies at once
cargo run --release --example puzzle -p torboard-core
cargo run --release --example large -p torboard-engine
```

Unless noted, the scripts in `tests` need Linux and a finished `cargo build`.

## Layout

| Crate | Purpose |
|---|---|
| `torboard-core` | The rules. No network and no disk. |
| `torboard-store` | Files on disk |
| `torboard-device` | Finding VPNs, and keeping sockets to one |
| `torboard-net` | Finding members and talking to them, with libp2p |
| `torboard-torrent` | History files over BitTorrent, with librqbit |
| `torboard-engine` | Joins the five above into a working member |
| `torboard-cli` | The `torboard` command |
| `always-on` | Sets up a server that introduces members to each other |
| `app/src-tauri` | The app's window and its link to the engine |
| `app/src` | What the window shows, in Vue |

`vendor` holds two libraries with small changes. See [vendor/README.md](vendor/README.md).

## Known gaps

- The limits go by IP address. Someone with many addresses gets many shares, though at most 8 answers are worked out at once.
- Requests to the shared index that helps members find each other have no limit of their own.
- Posts written during a long time offline look the same as posts with a false date. Other members store them all, but pass on only 10 a day.
- Someone who runs one account on two computers can post twice as much before the cost rises. More copies than that are slowed down like a new account.
- Without GitHub, an installer can only come from a connected member with the same kind of computer who has downloaded it, or from an always-on computer. Everybody else still hears of the new version.
- History files are packed only when you run `segment seal`, and are not merged into larger ones.
- With `--only-device` on Windows, BitTorrent stays off, and history comes from members directly. On a Mac, a VPN may get another name (such as `utun5`) after it reconnects, and then has to be chosen again.
- With `--only-device`, a VPN's own kill switch is still needed: once TorBoard has closed, the operating system may answer late packets over the normal connection. Your account is also the same with and without the VPN, and only the network identity differs.

## Licence

GPL-3.0-or-later. See [LICENSE](LICENSE). The code in `vendor` keeps its own licences.
