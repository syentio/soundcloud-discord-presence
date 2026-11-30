<div align="center">

<img src="assets/icon.svg" width="112" alt="">

# SoundCloud Discord Presence

**Show what you're listening to on SoundCloud on your Discord profile, like Spotify.**

<a href="https://github.com/syentio/soundcloud-discord-presence/releases/latest/download/SoundCloudRPC.exe"><img src="https://img.shields.io/badge/Download_for_Windows-SoundCloudRPC.exe-ff5500?style=for-the-badge" alt="Download SoundCloudRPC.exe for Windows"></a>

[![Download v1.6.0](https://img.shields.io/badge/download-v1.6.0-ff5500)](https://github.com/syentio/soundcloud-discord-presence/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/syentio/soundcloud-discord-presence/total?color=ff5500&label=downloads)](https://github.com/syentio/soundcloud-discord-presence/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-ff5500)](LICENSE)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4)
![Browsers](https://img.shields.io/badge/Chrome%20%7C%20Edge%20%7C%20Brave-supported-4285f4)

<!-- TODO: add a screenshot of the Discord card as assets/screenshot.png and show it here:
<img src="assets/screenshot.png" width="340" alt="Discord profile showing Listening to SoundCloud with cover art, title, artist and a progress bar">
-->
</div>

## What you get

- **Listening to SoundCloud** on your profile, with cover art, title, artist and a live progress bar
- A **Listen along** button: friends who also have this installed jump straight to the second
  you're at. Without it, the button just opens the track.
- A **View artist** button, and a clickable title and artist name
- Disappears when you pause or close SoundCloud
- Nothing to keep open: it runs by itself while you play music

## Install

You need **Windows**, the **Discord desktop app**, and **Chrome, Edge or Brave**.

1. **[Download `SoundCloudRPC.exe`](https://github.com/syentio/soundcloud-discord-presence/releases/latest/download/SoundCloudRPC.exe)** and open it.
2. A small window walks you through adding the browser extension. Its buttons copy everything
   you need to paste:
   - Open `chrome://extensions`
   - Turn on **Developer mode** (top right)
   - Click **Load unpacked** and paste the folder
3. Play something on [soundcloud.com](https://soundcloud.com). 🎧

That's all. You only do this once, and you can delete the downloaded file afterwards.

> [!NOTE]
> Windows may say *"Windows protected your PC"* because the app isn't code-signed.
> Click **More info → Run anyway**.

## Help

**Click the extension's icon** in your browser toolbar. It shows what's playing and whether
everything is connected:

| It says | Do this |
| --- | --- |
| Helper app: **Not installed** | Open `SoundCloudRPC.exe` again. |
| Discord: **Discord desktop app is not running** | Start the Discord desktop app. |
| Nothing is playing | Reload the soundcloud.com tab. |

Don't see the buttons on your own profile? That's normal: Discord only shows them to others.

## Update

Nothing to do: it updates itself. Once a day, while you play music, it checks this page for a
new release and installs it in the background, extension included.

## Uninstall

1. Remove the extension in `chrome://extensions`.
2. Press **Win + R**, paste this and press Enter:

   ```
   %LOCALAPPDATA%\SoundCloudRPC\SoundCloudRPC.exe --uninstall
   ```

## Privacy

Your music stays on your PC. The extension only reads the SoundCloud player and passes the
track to the Discord app on your computer. The only thing that goes online is the daily update
check, which asks GitHub for this project's latest release. No accounts, no tracking.

---

## For developers

<details>
<summary><b>How it works</b></summary>

A browser extension can't talk to Discord directly, so there are two small parts:

```
soundcloud.com ──▶ extension ──(native messaging)──▶ SoundCloudRPC.exe ──(IPC pipe)──▶ Discord
```

- **[`extension/`](extension)** reads the SoundCloud player bar once a second and sends it to the
  helper through [native messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging).
  The browser starts and stops the helper by itself.
- **[`host/`](host)** is the helper, in Rust. It sets your status through Discord's local IPC pipe
  and reports back to the popup. The extension is built into the exe; on first run the exe
  installs itself to `%LOCALAPPDATA%\SoundCloudRPC`, registers with the browsers (per user, no
  admin) and unpacks the extension there.

</details>

<details>
<summary><b>Build from source</b></summary>

Needs [Rust](https://rustup.rs) on Windows.

```powershell
cd host
cargo build --release
```

The exe is `host\target\release\SoundCloudRPC.exe`. If linking fails with `LNK1104`, the folder
path is too long: set `CARGO_TARGET_DIR` to a short folder such as `C:\t`.

- `cargo test` runs the tests.
- `python tools/simulate_browser.py` talks to the installed helper like the extension does.
- `python tools/render_icons.py` regenerates all icons from `assets/icon.svg`.

</details>

<details>
<summary><b>Making a release</b></summary>

1. Bump the version in `extension/manifest.json`, `host/Cargo.toml` and the version badge at the
   top of this README. They must match, or the release build stops.
2. Commit, then push a tag: `git tag vX.Y.Z && git push origin main vX.Y.Z`.
3. GitHub Actions tests, builds `SoundCloudRPC.exe` (which contains the extension) and publishes the release.

</details>

<details>
<summary><b>Using your own Discord application</b></summary>

The status shows the name of the Discord application whose ID is `CLIENT_ID` in
`host/src/main.rs`. To use your own:

1. Create an application named **SoundCloud** at <https://discord.com/developers/applications>.
2. Set `assets/icon-512.png` as its **App Icon**.
3. Under **Rich Presence → Art Assets**, upload `assets/icon-512.png` with the name
   `soundcloud`. It's shown when a track has no cover.
4. Put its Application ID in `CLIENT_ID`.

</details>

<details>
<summary><b>Publishing to the Chrome Web Store</b></summary>

`extension/manifest.json` has a `key`, which fixes the extension ID to
`jiedhbajhfcpfdmimbhibecchmnfbkif` so the helper accepts it. The Web Store gives the extension a
different ID: remove `key` before uploading, then add `chrome-extension://<store id>/` to
`ALLOWED_ORIGINS` in `host/src/main.rs` and release a new exe.

</details>

## Disclaimer

This is an unofficial fan project, not affiliated with, endorsed by or sponsored by SoundCloud or
Discord. SoundCloud and the SoundCloud logo are trademarks of SoundCloud Global Limited & Co. KG.
Discord is a trademark of Discord Inc.

## License

[MIT](LICENSE)
