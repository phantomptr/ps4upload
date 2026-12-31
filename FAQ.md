# PS4Upload FAQ

## What is PS4Upload?

An app that sends games, apps and homebrew to a jailbroken PS4 over your home network. Uploads are fast and pick up where they stopped if something goes wrong. It has two parts:

- **The app**, on your Mac, Windows or Linux computer, on an Android phone or iPhone, or in a web
  browser from a server or NAS (Docker).
- **The helper**, a small program the app sends to your PS4. It runs until the PS4 restarts.

PS4Upload is free and open source (GPLv3).

## What do I need on the PS4?

- A **jailbroken PS4** with **GoldHEN** or **nexHEN**. PS4Upload is tested on firmware 9.00.
  The helper starts on the firmwares its toolkit knows, up to 14.04. Users report that it also works on
  5.05, 12.50, 13.52 and 14.02.
- The **ELF loader** (`elfldr`) running on the PS4, on **port 9021**. The helper is sent to it.
  nexHEN starts it by itself; with GoldHEN you start it once, then it can start by itself too.
- The PS4 and the computer or phone on the **same network**.

[Getting it working with GoldHEN or nexHEN](#how-do-i-get-it-working-with-goldhen-or-nexhen) has
every step.

PS4Upload does not jailbreak your PS4 and cannot help with setting a jailbreak up.

## Which file do I download?

From the [releases page](https://github.com/phantomptr/ps4upload/releases):

| Device | File |
|---|---|
| Windows | `PS4Upload-<version>-win-x64-setup.exe` (or the `.zip` to run it without installing; ARM PCs: `win-arm64`) |
| Mac with Apple silicon (M1 and newer) | `PS4Upload-<version>-mac-arm64.dmg` |
| Mac with Intel | `PS4Upload-<version>-mac-x64.dmg` |
| Linux | `PS4Upload-<version>-linux-x64.AppImage`, `.deb` (Debian, Ubuntu) or `.rpm` (Fedora, Bazzite), or the `.zip` to run it without installing (ARM: `linux-arm64`) |
| Android phone | `PS4Upload-<version>-android.apk` (older 32-bit phones: `-android-armv7.apk`) |
| iPhone | `PS4Upload-<version>-ios-unsigned.ipa`, sideloaded with your Apple ID (the README says how) |

You can check a download against `SHA256SUMS` on the same page.

## How do I connect the first time?

1. Jailbreak the PS4 and get the **ELF loader running on port 9021**: see
   [GoldHEN or nexHEN](#how-do-i-get-it-working-with-goldhen-or-nexhen).
2. Connect the computer or phone and the PS4 to the **same router**. A guest Wi-Fi or a VPN often
   keeps them apart.
3. Open PS4Upload. On the **Connection** screen, press **Add a PS4 > Find PS4s**, or type the PS4's IP address
   (on the PS4: Settings > Network > View Connection Status).
4. Press **Send helper** once. After a few seconds the app shows **Helper running**.
5. Your first game: open **Upload & Install**, choose its package and install it.
6. Turn on save backups: open **Save Data** and tick **Back up this PS4's saves by themselves**. The
   copies are kept on the computer PS4Upload runs on.

Nothing found, or the PS4 doesn't answer? Is it on, and not in rest mode? Compare the address with
the one the PS4 shows: it can change after a restart.

Send the helper only once per PS4 start. If it does not answer, wait about two minutes before
trying again. Sending it again and again while it is starting can make the PS4 stop answering.

## How do I get it working with GoldHEN or nexHEN?

PS4Upload's helper goes to an **ELF loader on port 9021**. That is the one thing that has to run on
the PS4 first. Use GoldHEN or nexHEN, not both at once.

**First, look up your firmware** (on the PS4: Settings > System > System Information):

| Firmware | With GoldHEN | With nexHEN |
|---|---|---|
| 6.50 to 13.50 | The ELF loader's newest release (**v0.7**) | Works by itself |
| 5.05, 5.50, 5.55, 5.56, 6.00, 6.20 | The ELF loader **v0.4**: newer ones are reported not to start there | Works by itself |
| 4.00 to 5.03, 5.07, 5.53, 6.02 | The ELF loader that comes with PS4Upload; the app sends it for you. Not tried on these yet | From 4.74: works by itself |
| 13.52, 14.00, 14.02, 14.04 | The ELF loader that comes with PS4Upload; the app sends it for you. Users report that it works on 13.52 and 14.02 | Works by itself |

nexHEN's page lists firmware 4.74 to 14.04. This table is made from the projects' own pages and
source code; we test PS4Upload itself on 9.00.

### With nexHEN

1. Run your jailbreak and load nexHEN. It starts the ELF loader on port 9021 by itself.
2. Wait until its notifications stop, then press **Send helper** in PS4Upload.
3. Once the helper runs, turn on **Start PS4Upload's helper with nexHEN** in the PS4's settings in
   the app. From then on nexHEN starts it each time, and you no longer send it.

Port 9021 closed? On the PS4, open Settings > ★ nexHEN Toolbox > Configuration > Services and turn
on **ELF Loader**.

### With GoldHEN

1. Run your jailbreak and load GoldHEN. Use **2.4b18.10 or newer**: a user's 2.4b18.7 took the
   ELF loader and never started it, and with 2.4b18.10 it worked.
2. In GoldHEN's settings, under **Server Settings**, turn on the **BinLoader** server (newer
   versions call it the payload loader). It listens on port 9090 and is only used to start the ELF
   loader.
3. In PS4Upload, press **Send helper**. If nothing answers on port 9021, the app offers **Start the
   ELF loader with GoldHEN**: it downloads the ELF loader, sends it to port 9090, waits a few
   seconds, then sends the helper to port 9021. If port 9021 is still closed then, the app sends
   the same ELF loader once more as a `.bin` file, which GoldHEN's loader was first made for, and
   remembers which way worked for this PS4.

You do this again after each PS4 restart, unless GoldHEN starts the helper for you:

1. Once the helper runs, open **Connection**, the PS4's card, **After a restart**, and press **Put the
   helper in /data/payloads**. That puts `ps4upload-helper.bin` there: one file that starts the ELF loader
   and the helper.
2. On the PS4, open GoldHEN > **LaunchPad**, highlight `ps4upload-helper.bin`, press **Square** and choose
   **Add to AutoRun queue**. This needs a recent GoldHEN (2.4b18.10 or newer).

From then on the helper starts together with GoldHEN, and the app keeps that file up to date. Not tested
on a PS4 yet. If it doesn't work for you, let GoldHEN start only the ELF loader:

1. Download `elfldr.elf` from the [ELF loader's releases](https://github.com/ps4-payload-dev/elfldr/releases)
   (the version for your firmware, from the table above). For the one that comes with PS4Upload, once
   the helper runs, the setup steps in the app put it on the PS4 for you.
2. Copy it to `/data/payloads/` on the PS4, with **Files** in PS4Upload or over FTP. A `payloads`
   folder on a USB drive works too.
3. On the PS4, open GoldHEN > **LaunchPad**, highlight `elfldr.elf`, press **Square** and choose
   **Add to AutoRun queue**. This needs a recent GoldHEN (2.4b18.10 or newer).

### Without the app: the helper as one file

`ps4upload-helper.bin` starts the ELF loader on port 9021 and then the helper, all by itself. You don't need
another file. It works on the same firmware as the ELF loader that comes with PS4Upload (4.00 to 14.04).
Not tested on a PS4 yet.

**Where to get it:** in the app under **Payloads > Send**, "The helper as a file", or from
[the latest release](https://github.com/phantomptr/ps4upload/releases/latest/download/ps4upload-helper.bin).
The app's own file lets that app in right away. The one from the release lets in the devices of your home
network, unless you turned on asking for new ones.

**How to start it:**

- **A payload sender** on a computer or phone: send it to GoldHEN's port 9090.
- **A jailbreak page (host)**: offer it like any other `.bin` payload. The link above always gives the
  latest version.
- **A USB stick**: put it in a folder named `payloads`, plug the stick into the PS4 and start it in
  GoldHEN > **LaunchPad**.
- **At every boot**: see the AutoRun steps above.

An ELF loader already runs on port 9021? Then send `ps4upload-<version>.elf` there instead: it is only the
helper.

### Good to know

- **Don't send the `.elf` helper to port 9090.** Every payload there shares one process, so one that
  crashes takes the others with it. Use port 9021.
- **Don't test ports 9021 and 9090 with a port scanner.** The loader takes any connection for a
  payload and may stop listening until the PS4 restarts.
- **Restarted the PS4?** The jailbreak, the ELF loader and the helper are all gone and have to start
  again, in that order. After rest mode they usually keep running.

## The helper won't send or won't start

**"Nothing answered on port 9021"**: no ELF loader runs on the PS4.

- **GoldHEN**: press **Start the ELF loader with GoldHEN** in the message.
- **nexHEN**: wait until it has finished starting, then send the helper again. Still closed? Turn on
  **ELF Loader** in ★ nexHEN Toolbox > Configuration > Services.

**"Nothing answered on port 9090 either"**: GoldHEN's BinLoader server is off, or it stopped
listening. Turn it off and on again in GoldHEN's Server Settings, or restart the PS4 and run the
jailbreak again.

**The ELF loader was sent, but port 9021 stays closed**: the app has sent it as an `.elf` and as a
`.bin` file by then. Two things are known to cause this:

- **GoldHEN is older than 2.4b18.10.** A user's 2.4b18.7 took the ELF loader and never started it;
  after updating to 2.4b18.10 it worked. Update GoldHEN, or use nexHEN.
- **That version of the ELF loader does not know your firmware.**
  [The table above](#how-do-i-get-it-working-with-goldhen-or-nexhen) says which one to use, or
  whether you need nexHEN.

Otherwise wait a moment and send the helper again. Still closed? Restart the PS4, load GoldHEN
again, and send the helper once more.

**Port 9090 took the ELF loader and then stopped answering**: GoldHEN's loader stopped after the
file it was sent. Restart the PS4, load GoldHEN again, and send the helper again: the app then
sends the ELF loader in its other form first.

**Still stuck? Send us a report.** In GoldHEN's Server Settings, turn on **Klog Server**. Press
**Send helper** once more, then open **Bug Report** in the app and create a report right away. It
holds what the PS4 itself said while the ELF loader and the helper started, which is the only way
for us to see why they stop on a PS4 we don't have. Please also tell us your GoldHEN version.

**The helper was sent but never answers**: on a firmware its toolkit does not know, it stops at
once (the PS4 may say "Unsupported firmware"). It knows firmware up to 14.04.

Still nothing? Check that the PS4 and this computer are on the same network and that the IP address
is right. Restart the PS4, start everything once in order, and send the helper once. If it still
fails, make a report on the **Bug Report** page.

## The app asks for a code from the TV. What is that?

That is **pairing**. When the helper on the PS4 was started by another computer, it shows a code
on the TV. Type that code in the app to let this computer use it. You only do this once per
computer.

## macOS says "Apple could not verify" the app or the .dmg, or that it "is damaged"

PS4Upload is not signed with a paid Apple certificate or checked by Apple, so macOS warns about it
the first time, already when you open the downloaded `.dmg` ("Not Opened"). Nothing is wrong with
the file: `SHA256SUMS` on the release lists every file's checksum if you want to check it.

- **macOS 15 and newer:** press **Done** on the warning, then go to **System Settings > Privacy &
  Security**, scroll down and press **Open Anyway** next to the `.dmg` (or the app). Open it again
  and confirm. You do this once for the `.dmg` and once for the app.
- **Older macOS:** right-click (or Control-click) the `.dmg` or PS4Upload in Applications, choose
  **Open**, then **Open** again.
- **Or in Terminal**, once, before opening the `.dmg`:
  `xattr -dr com.apple.quarantine ~/Downloads/PS4Upload-*.dmg`

Updates installed from inside the app don't ask again.

If macOS says the app **is damaged**, open Terminal and run this once, then open the app again:

```bash
xattr -dr com.apple.quarantine /Applications/PS4Upload.app
```

## Windows: the setup says "Failed to install WebView2"

Windows doesn't have WebView2 yet, and the setup couldn't download or install it from Microsoft. The
usual reasons are no internet, a firewall, VPN or proxy that blocks Microsoft's download, or a Windows
that is too old.

1. Open <https://developer.microsoft.com/microsoft-edge/webview2/>, and under **Evergreen Standalone
   Installer** download the file for your PC (**x64** for most). It needs no internet while it installs,
   so you can also bring it over on a USB stick.
2. Run it, restart Windows, then start the PS4Upload setup again.

Windows 7, 8 and 8.1 can't run the current WebView2. Use Windows 10 or 11, or run PS4Upload in Docker on
another computer and open its web page in a browser.

## Windows says "Windows protected your PC"

That is SmartScreen: it warns about apps it does not know yet, such as ones not signed with a
paid certificate. Press **More info**, then **Run anyway**. Some antivirus programs also warn about new unsigned apps; you can check your
download against `SHA256SUMS` on the releases page.

## Linux: the AppImage does not start

Make it runnable first: `chmod +x PS4Upload-*.AppImage`. Some systems also need FUSE 2 (on
Ubuntu: `sudo apt install libfuse2`). Or take the Linux `.zip`, unpack it and start
`PS4Upload.sh`: it runs the AppImage without FUSE. Or use the `.deb` or `.rpm`.

If the window opens white or blank, start the app with `PS4Upload.sh` from the `.zip`. Still
blank: `WEBKIT_DISABLE_COMPOSITING_MODE=1 ./PS4Upload.sh`.

## Linux: Play decodes the picture without the graphics card

PS4Upload uses the graphics card to decode Play's picture when your system has its video driver.
Without it the processor does the work, and 1080p at 60 fps may stutter. Install the driver, then
restart the app:

- Arch, CachyOS, Manjaro: `sudo pacman -S libva gst-plugins-bad` (AMD: `mesa`, Intel:
  `intel-media-driver`)
- Debian, Ubuntu, Mint: `sudo apt install gstreamer1.0-plugins-bad` (AMD: `mesa-va-drivers`,
  Intel: `intel-media-va-driver`)
- Fedora: `sudo dnf install gstreamer1-plugins-bad-free` (AMD: `mesa-va-drivers-freeworld` from
  RPM Fusion, Intel: `intel-media-driver`)

Check that this is on: Settings › Window › Graphics › Hardware video decoding. Until
then, 720p plays smoothly.

## Where are the logs? How do I report a bug?

The easiest way: open **Bug Report** in the app, describe what happened and press **Create
report**. The file has the app's and the PS4's logs, with IP addresses and user names hidden.
Check it, then attach it to a [GitHub issue](https://github.com/phantomptr/ps4upload/issues) or
post it in **#ps4upload-bugs** on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM).

You can also read the logs yourself in the app, under **Activity & Logs › Logs**: the app engine's
log, and the PS4 helper's start-up log, messages and transfer history.

The app's own files and logs are in:

- Mac: `~/Library/Application Support/PS4Upload`
- Windows: `%APPDATA%\PS4Upload`
- Linux: `~/.local/share/PS4Upload`

On the PS4, the helper keeps its files in `/data/ps4upload` (`startup.log`, `stderr.log`,
`ava1_events.log`).

## I found a security problem. Where do I report it?

Please don't write details in public: no issue, no Discord message. Report it privately on GitHub with
[Report a vulnerability](https://github.com/phantomptr/ps4upload/security/advisories/new). Only you and the
maintainer can see it.

No GitHub account? Write in **#ps4upload-bugs** on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM)
only that you have a security problem to report, without any details.

## Can PS4Upload run next to PS5Upload?

Yes. They use different ports, so both apps can be open at the same time:

| | PS4Upload | PS5Upload |
|---|---|---|
| App engine (this computer) | 19310 | 19113 |
| Package server for Stream & install (this computer) | 19311 | — |
| Helper on the console | 9130, 9131 | 9120, 9121 |

## How do I install a game, an update or an add-on?

To install a `.pkg`, open **Upload & Install** and drop the file in (or pick it). **Stream & install** sends nothing
ahead: the PS4 downloads the package straight from your computer and installs it, so there is no
copy to clean up afterwards. Keep the app open until the install finishes. A 5 GB game took about
a minute and a half on a wired PS4 Pro.

Your computer has to let the PS4 reach it on port **19311**: if your firewall asks, allow
PS4Upload. Only the packages you chose are served there, each under its own random address.

**"Already installed"**: the PS4 already has this exact game. Uninstall it first (Games, then the
game, then **Uninstall**) if you want to install it again.

Updates need their game installed first. Not every firmware has been tried: this was tested on a
PS4 Pro with firmware 9.00.

## An install failed. What does the code mean?

**Upload & Install** shows the PS4's reason under the package, with buttons that can help: **Try again**,
**Free up space**, **Find the game**, **Check the network**.

- `0x80990039`, `0x80a30002`, `0x80990085`: not enough free space on the PS4. Delete games or apps
  you don't need, or look at Clean Up and Files › What takes space?, then try again.
- `0x80990088`: already installed. Uninstall it first to install it again.
- `0x80a30004`, `0x80a3000a`, `0x80020002`: the game this update or add-on belongs to isn't
  installed. Install the game first.
- `0x80990086`, `0x80990015`: an earlier download of this is stuck in the PS4's notifications. Delete it under
  Notifications > Downloads.
- `0x80990036`, `0x80990038`: the package was made for another account or region.
- `0x80a30008`, `0x80a30009`: the package is damaged or isn't a kind the PS4 takes. Copy it again.
- `0x80a3000d`: the package needs newer PS4 system software.
- `0x80a3000c`: a game is running. Close it, then try again.
- `0x80F00100` in a store on the PS4, after a download of only a few bytes: the page you opened is for the
  PS5. On a PS4, install **PS4Upload Play PS4**.

If the install stays at 0% or the PS4 stops answering, the PS4 may not reach this computer: allow
PS4Upload through your firewall (port 19311) and check that both are on the same network.
If the install still fails, use Bug Report to save the logs for your report.

## Can PS4Upload download from links by itself?

Yes. On **Upload & Install**, paste direct links under **Download links**, one per line, with every part of a split
archive. The computer needs room for the downloads and for what is unpacked. The files are deleted once the PS4 has
everything installed, unless you choose to keep them. Links to devices in your own network are not opened there; use
**Install from a link** for those. Not tested on a PS4 yet.

## Can PS4Upload remember archive passwords?

Yes, for .rar files. Tick **Remember this password** when it asks, or add one in **Settings › Uploads**. They are kept
encrypted on the computer PS4Upload runs on and are never shown again. A .zip or .7z with a password can't be opened:
extract it first.

## Can I use Google Drive, OneDrive or Baidu Netdisk as a source?

Yes, to read from: add the drive under **Shared Folders** and install or upload from it as from a NAS. PS4Upload
never writes, renames or deletes anything there. You make a small "app" (a key) of your own at the service once.
Tested with stand-ins only, not with real accounts yet: tell us if a step looks different.

**Google Drive**

1. Open <https://console.cloud.google.com/auth/overview/personal>, choose **Desktop app**, and copy the client ID
   and client secret. The secret is shown only once.
2. Turn on the Google Drive API for that project:
   <https://console.cloud.google.com/apis/library/drive.googleapis.com>
3. Enter both in PS4Upload and sign in. If PS4Upload runs in Docker or on another computer, the last page can't
   open: copy its address and paste it.

Google Docs and Sheets have no file to download and aren't shown. For a folder somebody shared with you, make a
shortcut to it in My Drive. Signing out also ends the sign-in wherever else the same Google project is used with
that account.

**OneDrive**

1. You need a Microsoft Azure account (a free one will do). In <https://entra.microsoft.com> open **App
   registrations › New registration** and choose **Any Entra ID Tenant + Personal Microsoft accounts**.
2. Under **Authentication**, set **Allow public client flows** to **Yes**.
3. Copy the **Application (client) ID** into PS4Upload and type the code it shows on Microsoft's page. There is no
   secret.

**Baidu Netdisk**

1. Baidu checks your real name first: <https://pan.baidu.com/union>. Create an app of the type software, for
   personal use (个人使用).
2. Copy its AppKey, SecretKey and exact name into PS4Upload.
3. Scan the QR code, and leave the permission for your drive (网盘) ticked.

Only the app's own folder, 我的应用数据/<app name>, can be opened: move your files there. Baidu may allow only 10
requests an hour, and every folder opened is one. PS4Upload keeps a folder's list for 10 minutes; press Refresh to
see new files. The file itself may come from Baidu's servers unencrypted; your sign-in never does.

## Uploads are slow. What can I do?

First see what your speed means. The app counts in MB/s: a gigabit network gives up to about 110 MB/s,
and Wi-Fi about 30 MB/s at best. About 11 MB/s means a 100 Mbit port or cable somewhere in between.

1. **Use a network cable for the PS4**, and for the computer if you can. This helps most.
2. Open **Connection › Health Check**. It measures the real speed both ways and says what holds it back.
3. Look at the drive. A USB drive, a nearly full drive or thousands of small files are slower than one
   big file on the PS4's own drive.
4. Is a speed limit set, or is another upload or download running?

If an upload stops with "progress stalled", update the app to 14.0.8 or newer and send the helper again.
It waits longer for slow servers and links now.

## Remote Play shows a black picture

Try these in order:

1. **Look at the TV.** The PS4 blocks its picture in some apps and scenes, such as video apps. Open a game
   and look again.
2. **End the stream and press Start again.** Close Remote Play on any other device first: a PS4 streams
   to one at a time.
3. **Lower the picture** to 720p in Play's settings.
4. **On a computer,** turn **Settings › Window › Graphics › Hardware video decoding** off, if it is there,
   and restart the app. On Linux a video driver may be missing: see
   [Play decodes the picture without the graphics card](#linux-play-decodes-the-picture-without-the-graphics-card).
5. **In a browser,** use a current Chrome, Edge, Firefox or Safari.

Still black? Open **Bug Report** right after it happened and send us the report.

## The app doesn't find my PS4

- Are the PS4 and this device on the **same network**? A guest Wi-Fi and some VPNs keep them apart.
- Is the PS4 on, not in rest mode?
- Type its address yourself: on the PS4, Settings > Network > View Connection Status shows it.
- The app finds the PS4 but the helper doesn't answer? Press **Send helper** once, after the jailbreak. The
  helper runs until the PS4 restarts.

## My devices no longer have the same settings

Since 14.0.8 your devices share settings and the console list only if you turn that on. On each device,
open **Settings › This PS4** and turn on **Keep my set-up on this PS4**. Do it only for a PS4 that
nobody else uses: anyone who can connect to that PS4 can read what is kept there.

## Can I send other payloads to the PS4?

Yes: open **Payloads**. It has three tabs:

- **Library**: payloads made by other people. Download one, keep it up to date, go back to an
  older version, and send it.
- **On the PS4**: the payloads that are running now.
- **Send payload**: a `.elf` or `.bin` file of your own. The files you send stay in a list, so
  after each PS4 start you can send them again in one click.

Send one payload at a time, and wait for it to start before you send the next one. Port 9021 runs
each payload in its own process. On port 9090 (GoldHEN's own loader) all payloads share one
process.

Sending your own payloads has not been tested on a PS4 yet.

## How do I set up Remote Play?

A PS4 on firmware below **8.00** speaks an older Remote Play. PS4Upload can use that too. It works
on a PS4 with 5.05; the versions between have not been tested yet. Below 7.00 the PS4 also wants your online ID: if it does not say it by itself, the
pairing form asks you for it.

**Play › Set up** lists the steps and ticks each one it can read from the PS4. Home shows how far you are.

- The helper is running: send it from Home after the jailbreak.
- A user is using the PS4.
- That user is activated: Accounts › Activate (offline), or use a real PSN account.
- That user is signed in: **Accounts › Sign in to PlayStation Network (offline)**, then restart the PS4.
- Remote Play is on: on the PS4, Settings › Remote Play Connection Settings › Enable Remote Play. The app cannot read this one, so tick it yourself.
- This app is paired: press **Pair**, and the PS4 makes the number by itself. If that doesn't work: on the PS4, Settings › Remote Play Connection Settings › Add Device shows a PIN. Enter it on the Play screen.

Pairing with one press is tested on a PS4 Pro with firmware 9.00.

## Play's picture: Sharpest, or As it comes?

Both are at the top of **Play › Settings › Picture**:

- **Sharpest (recommended)**: your graphics card brings the picture up to your screen's own size, up to 4K, with a small neural network. The first time, while the PS4 starts the stream, PS4Upload times how long your graphics card needs, and picks the best way that is quick enough: one of two networks (ArtCNN, Anime4K), or the lighter AMD FSR 1. If a picture takes too long later, it goes one step down and stays there. A late picture is dropped, never shown late. What was found is kept for this device; press **Sharpest** again to have it timed anew. When the picture is shown no larger than it comes, there is nothing to do.
- **As it comes**: the picture as the PS4 sends it.

A new install on a computer starts with Sharpest where the graphics card is quick enough; a phone starts with As it comes. What you had set before stays as it was. While you play, turn on **Compare** there: left of the line is what the PS4 sent.

**Set it up yourself** has the rest: how the picture is enlarged and sharpened, Brightness, Contrast, Colour, Smooth dark backgrounds, Crop to 21:9 and Sharp pixels, applied at once. **Smooth dark backgrounds** takes the visible steps out of a night sky or fog; very faint texture can go with them, so it is off until you turn it on.

A PS4 Pro sends at most 1080p, every other PS4 720p. The app for Linux has no upscaling while its safe graphics are on. Not tested on a PS4 yet.

## Can I use my PS4 away from home?

Yes, with Tailscale, which joins your own devices into one private network. No Tailscale app is
needed (a free account works).

1. At home, open Connection, press **Tailscale for this PS4** on the PS4's card, then **Put this
   PS4 on Tailscale**, and sign in.
2. On each phone or computer you use, open **Settings › Tailscale** and sign in to the same account.
3. Open PS4Upload once at home on each of them, so the PS4 lets that device in.

Away from home the app then reaches the PS4 by itself, and says so in the status bar. Remote Play,
files and games work this way. Sending payloads, installing from your device and waking the PS4
work only at home. It is off until you turn it on, and not tested on a PS4 yet.

## How do I play my PS4 in my car, on a laptop or away from home?

1. At home, set up Play once (**Play › Set up**), then open **Play › Another device** and press
   **Get a code**. It works once, for 10 minutes.
2. On the other device, open **ps4upload.phantomptr.com/me** (in a car, **/car**) and type the code.
   If that device has the PS4Upload app, use **Play on this device** under Play › Another device.
3. Choose **Remember** there, and next time you only press Play.

PS4Upload at home wakes the PS4, starts the stream and ends it about a minute after you left.
Nobody has to be at home, but the computer (or server) with PS4Upload must be on and online, and
the PS4 on or in rest mode. Whoever has the code plays as you, so use it only on your own devices;
**Forget** takes a device off at any time. If the PS4 asks for your login passcode, you type it on
the other device; it goes to the PS4 and isn't kept. One device plays at a time. Needs **Invites
work: Anywhere** (Settings › App › Play Room). Not tested on a PS4 or in a car yet.

## How do I get full screen in a Tesla?

Park the car and press **Full screen** on ps4upload.phantomptr.com/car. Most cars keep their
address bar, so the page then offers the way through YouTube: tap **Full screen**, then **Go to
Site** on YouTube's page, and you come back without the bar. That view may have a memory of its
own and need your code once more. The car's browser decides all this, so it can change with an
update; if it doesn't work, open **Having trouble?** there and send us a photo of the line it shows.
Not tested in a car yet.

## What does the offline sign-in change, and how do I undo it?

**Accounts › Sign in to PlayStation Network (offline)** makes the PS4 treat the user using it now as signed in, without a real sign-in. The user must be activated first. It uses a separate payload by earthonion. The app downloads its newest PS4 build when you start, keeps it under Payloads, and shows its version, size and SHA-256 before anything is sent. You can also pick a file yourself: in the desktop and phone apps at any time, in a web browser when the download gave no file to use.

Before it is sent, the PS4 saves everything the sign-in changes: its account settings for that user and for the first user's slot (the sign-in writes there too), and four files in the user's folders. The app keeps a copy of that backup on this computer.

Afterwards: restart the PS4, run the jailbreak again, send the helper again, then press Check again on Accounts.

Undo sign-in puts the saved settings and files back. Settings that could not be read before the sign-in are left as it wrote them; the app says how many. You can also sign out on the PS4: Settings › Account Management › Sign Out.

Its 1.4 build was made with a PS4 toolkit that knows firmware up to 13.50, so on 13.52 and newer it does not start until its author makes a new build. Its site may give the file to web browsers only: then download the PS4 file on its release page and pick it in the sign-in window (in the desktop and phone apps with Use a file instead…). Not tested on a PS4 yet.

## How do I know a newer version is out?

Open **What's new**: the app asks GitHub whether a newer release is out. On a computer, press
**Install the update**: the app downloads it, checks that PS4Upload signed it, installs it and
restarts. On an Android phone, press **Install the update** too: the app downloads it and Android
asks you to confirm. On an iPhone, get the new `.ipa` from the release page and install it over
this one. With Docker, pull the new image.

In some networks github.com doesn't answer. After 8 seconds the app then asks GitHub's other address,
api.github.com, and a download that breaks off goes on from there. If that doesn't answer either, the
app goes on to SourceForge. Only full releases are there, not pre-releases.

You can also choose it yourself: **Settings › Updates › Update from**: Automatic, GitHub or
SourceForge. The one you choose is asked first. From SourceForge the app only takes updates that carry
our signature, and it checks every file before it installs it. If GitHub has a newer version than
SourceForge, you get that one. To download by hand:
https://sourceforge.net/projects/phantomptr/files/PS4Upload/ (the same files as on GitHub).

On an iPhone the app can still tell you about a new version this way, but its download link goes to
GitHub.

## Can I arrange the sidebar?

Yes. Hover a screen in the sidebar and press the pin to keep it in **Pinned**, near the top, or the
crossed-out eye to hide it, **Play** and **Rooms** too. **More** has the same buttons for every
screen, and brings a hidden one back. To change the order of the pins, press **Edit** beside
**Pinned** (in the sidebar or in More) and use the arrows. **Settings › Sidebar** has it all in one
list, with a button that puts everything back.

## Can I start a game from the app?

Launching and closing games is turned off. It can crash the PS4; turn it on in **Settings ›
Experimental** if you accept that.

## How do cheats work?

GoldHEN applies cheats and patches from its own menu while a game runs. **Cheats** shows which of
your games have cheat files on the PS4, adds cheat files you pick, and downloads them from cheat
repositories you add. GoldHEN has to be running, and it needs its folder `/data/GoldHEN` (GoldHEN
makes it the first time it starts). Turn a cheat on in GoldHEN's menu on the PS4.

## How do I share saves, captures and cheats with a friend?

Press **Share** in **Save Data**, **Cheats**, **Screenshots & Clips** or on a game's page, pick what to
send, and send your friend the link. They open it in PS4Upload on the **Share** screen and ask for
what they want. Nothing goes until you press **Allow**; a friend who asks after you closed the
panel is on your own **Share** screen.

Files go straight from your computer to theirs, encrypted. The link stops working after 1 hour,
24 hours or 7 days, as you choose, and you can cancel it any time. Games and packages can't be
shared.

What a friend sends goes into a new folder on your computer. It goes to the PS4 only when you say
so, and your own saves are backed up first. The PS4 ties a save to the account that made it, so a
friend's save may not load for you. Not tried on a PS4 yet.

## What is Mesh Drive?

A folder kept the same on your computers, phones and Docker, with its home in a folder on the PS4.
Open **Shared Folders**, make a **New Mesh Drive** (a name, its home on the PS4, a folder on this
device), and on your other devices press **Keep on this device**. Not tested on a PS4 yet.

- Every device looks at the home folder every half minute while the PS4's helper runs. While the PS4
  is off, what you change is kept and copied when it is back.
- Any device on your network can join. To keep others out, give the drive a password.
- A file changed in two places at once is kept twice, one renamed "(conflict from ...)". **Settle
  conflicts** on the drive lets you choose.
- Deleted files go to the drive's `.ps4upload-trash` folder for 30 days. When more than half of a
  drive would be deleted at once, it waits for you to confirm.
- A folder without its `.ps4upload-mesh` file (an unplugged drive) counts as offline, never as
  deleted.

## How do I back up and restore saves?

**Save Data** copies a game's saves from the PS4 to this computer as they are, and puts a backup
back. A backup goes back to the same PS4 and the same user it came from. With the PS4 off, the screen
still lists the backups on this computer. The app can also back up
saves on a schedule: **[Settings › Automations](#can-ps4upload-do-things-by-itself-at-night)**. Close
the game before you put its saves back.

A disc and the digital edition of a game (or two regions) keep separate saves. **Copy to another
version of the game** puts your save of one into your save of the other. Start the other version once
as the same user and save, in every slot the save uses. Your save there is backed up first. We
tested the copy on a PS4 Pro, but not a game loading it yet: if the save doesn't load, put the old one
back from **Versions**.

## Can PS4Upload do things by itself at night?

Yes: **Settings › Automations › Add an automation**. Pick a PS4, a time and what to do, in this
order: wake the PS4, install new packages from a folder, run what waits in the queue, back up its
saves, look for leftovers, then rest mode. It works with the window closed, as long as PS4Upload
runs on that computer or NAS and the computer is on.

- **Rest mode** comes only when nobody uses the PS4: no open game, no Remote Play or Play Room, and
  nothing being uploaded, installed or backed up, also from another device. Work under way is waited
  for, up to 3 hours.
- **Waking** needs Remote Play paired with that PS4 in PS4Upload.
- **Installing** takes each package once, and never goes over a game that is on the PS4. A package
  still being copied into the folder waits for the next run.
- A run missed because PS4Upload was not running is not done late. The app shows it, and you can run
  it then.

Tasks you had under Scheduled tasks are there too, and do what they did. Not tested on a PS4 yet.

## What does activating a user offline do?

**Accounts › Activate offline** gives a local user an account ID without PlayStation Network. The
PS4 needs one for Remote Play and for the offline sign-in. A backup of what was there is saved on
this computer first, and Undo puts it back. Restart the PS4 if Remote Play does not see the user
yet. Not tested on a PS4 yet.

## Can I make the PS4's fan speed up sooner?

Yes: **Console › Fan** sets the temperature at which the fan speeds up. A lower number makes the
fan louder and the PS4 cooler; the PS4 still protects itself from overheating. The PS4 forgets the
setting when it loses power, so the app sets it again each time the helper starts. "Back to the
PS4's own" undoes it. Not tested on a PS4 yet.

## Can I get a message on my phone when an install is done?

Yes: **Settings › Notifications › Alerts on your phone › Add alerts**. PS4Upload then sends a
message through ntfy, Discord, Telegram or an address of your own when an install finishes or
fails, an upload fails, a save backup fails or a PS4 runs hot, also when you are not at home. You
pick what it tells you, and quiet hours in which only a hot PS4 is reported. **Send a test** shows
at once whether it arrives.

PS4Upload has to be running for it: the app on your computer, or the Docker image on a NAS. A
message holds the game's name and the PS4's name, never an address or a file path. The addresses
and tokens you enter are kept encrypted on the computer PS4Upload runs on and are never shown
again. Not tested on a PS4 yet.

## Can Home Assistant show my PS4?

Yes, through an MQTT broker, such as the Mosquitto app of Home Assistant. Turn on the MQTT
integration there, then enter the broker's address in **Settings › Home Assistant** and press
**Connect**. Each PS4 saved in PS4Upload appears by itself: on, resting or off, the game that runs,
and its temperatures while the helper runs.

If you turn on **Let Home Assistant wake a PS4 and put it in rest mode**, two buttons appear there
too. A PS4 with a game open, Remote Play or a Play Room running, or an upload, an install or a save
copy going on is left on. Waking needs Remote Play paired with that PS4 in PS4Upload.

A PS4 shows as "unknown" when its network discovery does not reach PS4Upload, as in a Docker
container without host networking, and its helper does not answer. Broker connections are not
encrypted, so use a broker on your own network. Not tested on a PS4 yet.

## Can I use PS4Upload from the PS4's own browser?

Yes, with **Minion**: pages made for the controller that you open in the PS4's Internet Browser.
The PS4Upload helper serves them on the PS4 itself, so no computer needs to be on: installs from
the PS4, USB drives, network shares and links, the queue, your game folders, games, cheats,
payloads, saves and power.

1. Start the helper on the PS4. Minion is on while it runs (turn it off in **Settings › This PS4 ›
   Minion**).
2. On the PS4, open **Library › Internet Browser**.
3. Move the pointer onto the address bar at the top with the left stick and press **✕**. Type
   `http://127.0.0.1:9133/`, then press **R2** (the keyboard's Go key).
4. Add a bookmark (**OPTIONS › Add Bookmark**), so next time Minion is one press away.

Or install the **PS4Upload Minion** app from the same Settings page: it opens Minion from the
PS4's home screen, in a window of its own. See the README for more.

## The PS4's browser opens Minion instead of my jailbreak page

The PS4's Internet Browser opens on the last page it showed. Open Minion with the **PS4Upload
Minion** app instead (0.0.22 or newer): it has its own window, so the browser keeps its page. Close
it with **Close Minion** at the top, or with ○ on Home. If the browser is on Minion now, open your
jailbreak page in it once more; it stays there from then on.

## The PS4Upload Minion app says Minion isn't running

The app opens the helper's Minion on the PS4. It shows that message when the helper isn't running
and **Minion from this computer** is off. Send the helper from the PS4Upload app (or load it when
the PS4 starts), check that Minion is on in **Settings › This PS4 › Minion**, then open the app
again. Not tested on a PS4 yet.

## Can I open Minion from my phone or computer?

Yes. Turn on **Open Minion from other devices on your network** in **Settings › This PS4 ›
Minion**, then open `http://<PS4 address>:9133/` on a phone or computer at home. Anyone on that
network can then use it, so leave it off on a network you share.

## Can Minion install packages from my computer?

Yes, with **Minion from this computer** in **Settings › This PS4 › Minion** (off by default): it
offers what only the computer has, such as packages made in the Workshop and the computer's own
folders. The PS4's Minion pages link to it while it is on; the computer must stay on with
PS4Upload running. If the PS4 can't open it, let PS4Upload through the computer's firewall. Not
tested on a PS4 yet.

## Can PS4Upload run on a server or NAS (Docker, web UI)?

Yes: each release has a Docker image with the app in your browser
(`ghcr.io/phantomptr/ps4upload-engine-webui`) and one with the engine alone. Use host networking
(Linux only), list the computers that may use it in `PS4UPLOAD_ALLOW_IP`, and keep `/data` on a
volume. The README's "Docker / web UI" part has the commands, and the next answer has every step for
a NAS. Not tested with a PS4 yet.

## How do I run PS4Upload on a NAS (Synology, QNAP, Unraid, fnOS, ZSpace, UGREEN)?

With Docker and a compose file. Any NAS that runs Docker containers for its own 64-bit Intel, AMD
or ARM processor should do. Not tested on a NAS with a PS4 yet.

**1. The compose file.** Make a folder on the NAS, and in it a file named `compose.yaml`:

```yaml
services:
  ps4upload:
    image: ghcr.io/phantomptr/ps4upload-engine-webui:latest
    container_name: ps4upload
    restart: unless-stopped
    network_mode: host
    # user: "1000:1000"                    # optional, see step 2
    environment:
      PS4UPLOAD_ALLOW_IP: "192.168.1.0/24" # your home network
      PS4UPLOAD_BROWSE_ROOTS: "/pkgs"
    volumes:
      - ps4upload-data:/data
      - ./ps4:/pkgs:ro                     # your packages

volumes:
  ps4upload-data:
```

Change `192.168.1.0/24` to your own network: if the NAS is `192.168.31.5`, write
`192.168.31.0/24`. Then create a project from this file in your NAS's Docker app (on QNAP:
**Container Station > Applications > Create**), or run `docker compose up -d` in the folder over
SSH.

**2. Folder permissions.** PS4Upload must be able to read the folder with your packages and to
write to `/data`, where it keeps the key it pairs with.

- Without a `user:` line it runs as user 65532. The `ps4upload-data` volume above fits that, and
  your package folder must be readable for everyone.
- Or set `user:` to the owner of your package folder: `ls -ln` in that folder shows both numbers.
  Decide before the first start. If you change it later, `/data` can still belong to the old user:
  the page then says that PS4Upload can't write to its data folder, and pairing fails. Run the
  command the page shows, or this one with your own two numbers, and restart the container:

```
docker run --rm --user 0 --volumes-from ps4upload alpine chown -R 1000:1000 /data
```

**3. Open the page.** In a browser on the same network: `http://<the NAS's address>:19310/`. Add
your PS4 under **Connection** and press **Send helper**.

**4. Update.** In the folder with the compose file, run
`docker compose pull && docker compose up -d`, or let your NAS's Docker app pull the newest image
and create the container again. The volume keeps your settings. Then press **Send helper** again,
so the PS4 gets the new helper too.

**There is no password.** Whoever can open the page can install, delete and read files on your PS4.
Keep it on your home network: no port forwarding on the router, and no public address through the
NAS maker's remote access.

## Can I build PS4Upload myself?

Yes, on Windows, macOS and Linux. All of the source is public. The README has the commands for each
system: [Build it yourself](https://github.com/phantomptr/ps4upload#build-it-yourself). In short:
install the tools, get the source, then `make install-sdk`, `make setup` and `make dist`. The first
build downloads a lot and takes a while; later ones are much faster.

**When it stops with an error:**

- **"PS4 Payload SDK not found"**: run `make install-sdk`.
- **`cargo`, `rustc`, `node` or `npm` isn't found**: open a new terminal window after installing
  them.
- **`make` isn't found (Windows)**: run `winget install ezwinports.make`, open a new Git Bash window
  and try again.
- **A folder under `third_party` is empty**: run `git submodule update --init --recursive`.
- **A library is missing (Linux)**: install the packages the README lists; other distributions have
  their own names for them.
- Something else: open an issue with your system and the last 30 lines of the output.

The app you built comes from the same source, but its files aren't byte for byte the same as ours.
To see that a download of ours was really built from this source, use the
[GitHub CLI](https://cli.github.com): `gh attestation verify <file> -R phantomptr/ps4upload`.

## Behind my reverse proxy the engine answers 403 "host not allowed"

The engine answers only to names a web page cannot point at it: its address, `localhost`,
one-word names and local names such as `nas.local`, `nas.lan` or a Tailscale name. Behind a
reverse proxy on your own domain, add that domain:

```
PS4UPLOAD_ALLOW_HOST=ps4.example.com
```

(comma-separated; `*.example.com` for every name below it). The proxy must pass the original
`Host` header; `X-Forwarded-Host` counts only from a proxy whose address is in
`PS4UPLOAD_ALLOW_IP` (`127.0.0.1` for a proxy on the same computer).
