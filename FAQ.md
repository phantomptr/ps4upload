# PS4Upload FAQ

## What is PS4Upload?

An app for your computer that sends games, apps and homebrew to a jailbroken PS4 over your home
network. Uploads are fast and pick up where they stopped if something goes wrong. It has two parts:

- **The app**, on your Mac, Windows or Linux computer.
- **The helper**, a small program the app sends to your PS4. It runs until the PS4 restarts.

PS4Upload is free and open source (GPLv3).

## What do I need on the PS4?

- A **jailbroken PS4**. It is tested on firmware 9.00; firmware up to 12.02 is the aim, but not
  every version has been tried.
- The **PS4 ELF loader** (elfldr) running on the PS4, on **port 9021**. The easiest way is to
  have GoldHEN start it after the jailbreak (send `elfldr.elf` from GoldHEN's payload loader, or
  set it to load automatically). The app sends the helper to port 9021.
- Only GoldHEN's own loader (port 9090)? The helper starts there too: pick port 9090 when sending.
- The PS4 and the computer on the **same network**.

PS4Upload does not jailbreak your PS4 and cannot help with setting a jailbreak up.

## Which file do I download?

From the [releases page](https://github.com/phantomptr/ps4upload/releases):

| Computer | File |
|---|---|
| Windows | `PS4Upload-<version>-win-x64-setup.exe` (or the `.zip` to run it without installing) |
| Mac with Apple silicon (M1 and newer) | `PS4Upload-<version>-mac-arm64.dmg` |
| Mac with Intel | `PS4Upload-<version>-mac-x64.dmg` |
| Linux | `PS4Upload-<version>-linux-x64.AppImage` or `.deb` (ARM: `linux-arm64`) |

You can check a download against `SHA256SUMS` on the same page.

## How do I connect the first time?

1. Start the jailbreak and the payload loader on the PS4.
2. Open PS4Upload. On the **Connection** screen, press **Find PS4s**, or type the PS4's IP address
   (on the PS4: Settings > Network > View Connection Status).
3. Press **Send helper** once. After a few seconds the app shows **Helper running**.

Send the helper only once per PS4 start. If it does not answer, wait a minute before trying again.
Sending it again and again while it is starting can make the PS4 stop answering.

## The app asks for a code from the TV. What is that?

That is **pairing**. When the helper on the PS4 was started by another computer, it shows a code
on the TV. Type that code in the app to let this computer use it. You only do this once per
computer.

## macOS says the app "cannot be opened" or "is damaged"

PS4Upload is not signed with a paid Apple certificate, so macOS warns about it the first time.

- **macOS 15 and newer:** open the app once, close the warning, then go to **System Settings >
  Privacy & Security**, scroll down and press **Open Anyway** next to PS4Upload.
- **Older macOS:** right-click (or Control-click) PS4Upload in Applications, choose **Open**, then
  **Open** again.

If macOS says the app **is damaged**, open Terminal and run this once, then open the app again:

```bash
xattr -dr com.apple.quarantine /Applications/PS4Upload.app
```

## Windows says "Windows protected your PC"

That is SmartScreen: the app is not signed with a paid certificate. Press **More info**, then
**Run anyway**. Some antivirus programs also warn about new unsigned apps; you can check your
download against `SHA256SUMS` on the releases page.

## Linux: the AppImage does not start

Make it runnable first: `chmod +x PS4Upload-*.AppImage`. Some systems also need FUSE 2 (on
Ubuntu: `sudo apt install libfuse2`). Or use the `.deb`.

## Where are the logs? How do I report a bug?

The easiest way: open **Bug Report** in the app, describe what happened and press **Create
report**. The file has the app's and the PS4's logs, with IP addresses and user names hidden.
Check it, then attach it to a [GitHub issue](https://github.com/phantomptr/ps4upload/issues) or
post it in **#ps4upload-bugs** on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM).

The app's own files and logs are in:

- Mac: `~/Library/Application Support/PS4Upload`
- Windows: `%APPDATA%\PS4Upload`
- Linux: `~/.local/share/PS4Upload`

On the PS4, the helper keeps its files in `/data/ps4upload`.

## Can PS4Upload run next to PS5Upload?

Yes. They use different ports on your computer, so both apps can be open at the same time.
