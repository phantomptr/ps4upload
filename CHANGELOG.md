# Changelog

What's new in PS4Upload, written for humans.

---

## Unreleased

### Minion

- **A download that broke off is never kept as a whole file**, also when its server doesn't say how long the file is.

### Files

- **What can't be read is never left out silently.** With a failing or pulled-out drive, copies and backups could miss
  files and still look complete. Now they stop or name what is missing. Not tested on a PS4 yet.
- **A folder downloaded as a zip names everything it is missing**, also files the PS4 can't even look at.
- **What is in use can't be deleted, moved or ejected under it.** While an unzip, copy, upload, backup or install uses a
  file, folder or drive, the PS4 says it is busy. Not tested on a PS4 yet.
- **A copy, move or backup on the PS4 no longer fills its drive.** One that doesn't fit, with a little space kept free, is
  refused before it starts. Not tested on a PS4 yet.

### This PS4

- **Keep the PS4 awake goes on without the app.** If the app is closed while a copy, move, unzip, backup or Minion install
  runs, the PS4 now stays awake until that is done. Only with that setting on. Not tested on a PS4 yet.

### Links

- **A list of links no longer takes an old file for the new one.** After a restart, a file of the same name and size
  counted as downloaded. It is compared now, and the list says so when it is another one.
- **An upload or download from a link that goes on later never mixes two files.** When another file of the same size had
  taken the link's place and the server gave no date, the old start could stay. It starts again then; so does, once, an
  upload from such a link that was stopped before this update. Not tested on a PS4 yet.

### Shared Folders

- **A folder from an FTP server that lists no dates goes on with the right files.** When a large file had been replaced by
  another of the same size meanwhile, the two could be mixed. Such an upload that was stopped before this update starts
  its large files again once.

### Transfers

- **A long upload or install that just ended no longer vanishes from the list.** After hundreds of shorter ones it could
  go at once, and the queue said it was interrupted.

### Installs

- **Windows: an install goes on after the computer slept.** The time asleep counted as the PS4's silence, so after hours
  the package was no longer offered to it, and the install was given up. Not tested on a PS4 yet.

### Automations

- **Rest mode waits for an install that another computer has just started.** For its first seconds, an automation or Home
  Assistant could still put the PS4 to rest. Not tested on a PS4 yet.
- **Rest mode also waits for packages in Minion's own queue.** Before, only the one being installed from a share counted.
  Needs the new helper. Not tested on a PS4 yet.

### Cleanup and Health

- **An unfinished upload that the PS4 cannot list right now is left alone.** It may be another computer's upload that
  still runs, and could be offered for deletion. Not tested on a PS4 yet.

### Settings

- **More of what you set up survives a power cut.** Paired devices, friends, stream destinations, the PS4s this computer
  trusts and the Tailscale setting could come back empty. They are on the disk now before they count as saved.

### Messages

- **A full or locked disk of your computer or NAS is no longer blamed on the PS4.** The message names the right place, so
  you free up space where it is needed.
- **Messages use the names the pages have now.** Some sent you to a Transfers page that is called Activity & Logs today.
- **A button that did not work says so.** A failed Undo, Restore or Delete looked as if the list could not be read, or was
  not shown at all.
- **Auto-delete after an install says when it failed.** The package then stayed on the PS4 without a word.
- **Play my year says that its file was saved.** The message was hidden behind the slides.
- **Activity, shared folders and received shares explain errors in your language.** The technical line stays below it.

### Screenshots & Clips

- **In a browser, all the captures you pick are downloaded.** With more than ten at once, some were left out.

### Phones

- **Accounts fits on a small screen.** The form to pair for Remote Play squeezed its text into a column of single letters.

---

## 14.0.26

### API and AI agents

- **A payload can wait for an install to finish.** With `wait_for_install`, the API and the `payloads_send` tool send it
  once, when no install runs or waits on that PS4 any more. You can cancel it, limit the wait, and tie it to the running
  game. Without the option nothing changes. Not tested on a PS4 yet.

### Speed test

- **The upload speed is measured right on fast networks.** Since 14.0.25 it could be too high, or missing, when the test
  was over in a moment.

### Play

- **The controller's own gyro works on devices without motion sensors.** On a PlayStation Portal, for example, empty
  readings of the device could hold it still. Not tried on a Portal by us.

---

## 14.0.25

### Activity & Logs

- **Play my year.** A new button under your year in **Activity & Logs › Stats** opens full-screen slides: your five most
  played games with their own art, your biggest month and day, most days in a row and the time you usually play. **Save
  as HTML** keeps it all in one file that opens in any browser. It shows what PS4Upload counted, so time played while
  the app was closed is missing. Not tested on a PS4 yet.
- Game pictures now stay when the PS4 is off or a game was deleted.

### Transfers

- **Safer after interruptions.** A new version of our transfer code (AVA1 1.0.37) fixes many rare cases found by breaking
  transfers thousands of times: connections that drop, drives that are pulled out or get full, power cuts. Some of them
  could leave an old or a mixed file and call it done. Send the new helper to your PS4 as well for the full effect;
  unfinished transfers go on. Not tested on a real PS4 yet.
- **Small files are faster.** Downloading folders with many small files is two to seven times as fast, depending on your
  drive, and a single small file no longer waits at the end.
- **Moving on the PS4 never deletes too much.** A move now only removes what is surely in the new place.
- **Cancel cleans up.** After you cancel a copy or move on the PS4, its unfinished files are gone.

### Links

- **One archive's downloads are no longer deleted with another's.** With `Game.rar` and `Game.part1.rar` in one list,
  installing the first also deleted the parts of the second, which then had to be downloaded again.
- **A damaged unpacked package is unpacked again.** After a power cut it could come out empty, and **Retry** never
  helped although the archive was fine.
- A package that has the same name as one inside an archive of the same list is now installed too.

### Shared Folders

- **An SMB address is only tried as SMB.** `smb://pc/Games` could be tried as SFTP first, with your password.
- **A cloud drive whose sign-in has ended offers Sign in right away.** Before, you had to press Refresh.
- **Cancel really cancels.** A place that was just being saved was kept all the same.
- A full disk no longer costs you the sign-in to Baidu, and a Google Drive folder with many shortcuts opens faster.

### iPhone and iPad

- **You can pick payload files in Safari.** In the web UI, files such as .elf and .bin were greyed out on an iPhone or
  iPad. Not tried on one yet.

### Play

- The Cheats tab no longer shows the last game's cheats when the game changes while a cheat is being switched.

---

## 14.0.23

- **A deleted add-on is gone from the list at once.** Right after deleting one on a game's page, a refresh could still
  show it for a moment. Not tested on a PS4 yet.
- **Wake & sign in says when Remote Play is off.** It now tells you that, and where to turn it on, instead of a system
  error such as "os error 10061". If the PS4's Remote Play is still starting after the wake, the app tries again for a few
  seconds first, also when you start a stream. Not tested on a PS4 yet.
- **Linux: a security fix in a library the desktop app uses.** A hang there could stop the app from answering other
  programs (RUSTSEC-2026-0752).

---

## 14.0.22

- **The app works on a freshly installed Windows.** It showed "Engine: Not answering", and Windows said that
  VCRUNTIME140.dll was not found. The files it needs from Microsoft are now part of the app. If you have this problem,
  **Install and restart** in Settings brings you the new version: press OK on Windows' message, then **Update anyway**.
- **A sharper picture in Play, up to 4K.** **Play › Settings › Picture** starts with two choices now. **Sharpest**
  brings the picture up to your screen's own size with a small neural network on your graphics card; **As it comes**
  leaves it alone. PS4Upload times your graphics card first, takes the best way it has time for, and drops a late
  picture instead of showing it late. New installs on a computer start with Sharpest where the card is quick enough;
  what you had set stays, under **Set it up yourself**. Not tested on a PS4 yet.
- **Compare what the picture tools do.** Turn on **Compare** in **Play › Settings › Picture** while you play: left of
  the line is what the PS4 sent, right of it is your picture. Move the line where you like. Not tested on a PS4 yet.
- **Smooth dark backgrounds.** A new switch in the picture tools takes the visible steps out of a night sky or fog.
  Text and film grain stay; very faint texture can go with it, so it is off until you turn it on. Not tested on a PS4
  yet.
- **Play's stats show what arrives beside what the PS4 aims for,** and, with upscaling on, the size the picture is
  drawn at and how long your graphics card takes for it. Not tested on a PS4 yet.
- **Add your NAS, computer or phone without knowing its protocol.** Under **Shared Folders › Add a place**, pick what
  you have and type its address: PS4Upload finds out how to connect, or says what to turn on there. A wrong password
  is tried only once, so your NAS doesn't lock you out. Not tested with real devices yet.
- **Paste a list of download links.** Upload & Install takes links to archives, to all parts of a split one, or to
  packages. PS4Upload downloads them, unpacks them and installs everything, also after a restart. Not tested on a
  PS4 yet.
- **A new Thank you page.** Everyone who supports PhantomPtr's projects is a star, and together they make a heart.
  Their names light up in it one after the other, and all of them are listed below: point at a name to find its
  star. The same people are thanked on the website and in the README, because a gift supports every project.
- **Save archive passwords.** PS4Upload tries them first when a .rar needs one, for uploads and for lists of
  download links, and asks only when none fits. Add and remove them in Settings › Uploads. Not tested on a PS4 yet.
- **Google Drive, OneDrive and Baidu Netdisk as sources.** Add your drive under **Shared Folders**, sign in on the
  service's own page, and install or upload from it as from a NAS. PS4Upload only reads there. You need a free key
  of your own from the service; the FAQ says how to get one. Tested with stand-ins only, not with real accounts yet.
- **A game's page says where the game is stored:** the drive and full path of the game, its update and its add-ons,
  to copy or to open in Files. When the app can't find the place, it says so. Not tested on a PS4 yet.
- **Clean Up for one game.** A game's page can look for that game's leftover package files, unfinished uploads and
  empty folders, and delete the ones you pick. Clean Up can also list everything by game, and the question before
  deleting now names every file. Not tested on a PS4 yet.
- **Back up asks when the game is open.** It may be saving at that moment, so closing it first is safer. "Back up
  all" does the other games first and then asks. Not tested on a PS4 yet.
- **A web page that did not arrive says that.** When the network changed while the page was loading, it said your
  browser is too old. Now it loads itself once more, and otherwise says what to check.
- **"This computer blocked the connection to the PS4."** When a VPN or a firewall on your computer is the reason, the
  app says so, instead of telling you to look at the PS4.
- **Rooms and codes for friends wait for a network.** One started while the computer was offline gave up for good;
  now it goes on by itself once there is a network.
- **A .rar with a part missing says which part**, now also for sets named `.r00`, `.r01` and so on. A complete set
  that is damaged is no longer blamed on a part that never existed.
- **Quieter around rest mode.** The helper keeps its log lines, and when it last saw which device, in memory while the
  PS4 falls asleep and for half a minute after it wakes, instead of writing to the drive then. A precaution: a report
  about our PS5 app links such writes to a console that sometimes didn't wake up. Not tested on a PS4 yet.
- **Updates on Windows wait for the app to close.** The setup now gives the app time to end before it goes on, also
  when an older version starts it. A precaution: our PS5 app's update sometimes failed there, PS4Upload's did not.
- **Remote Play on Windows names the firewall.** When the PS4 doesn't answer, the app now also says to choose Allow
  if Windows asks whether PS4Upload may use the network.
- **Long answers from the engine are no longer cut off now and then**, which could make a list fail to load.
- **A second way past "port 9021 stays closed" (#227).** On one PS4 with 14.02 the ELF loader crashes while the PS4
  loads a library the loader never uses. The app's second try now sends a loader without that step. Not tested on a
  PS4 yet.
- **The picture can follow a 120 Hz screen in the Mac and Linux apps.** They drew at most 60 times a second, also on a
  faster screen, so each Remote Play picture waited longer than it had to. Not tried on a Mac or on a faster Linux
  screen yet.
- **Rooms: somebody you block on this computer is listed once,** not twice.
- **An answer without its list no longer takes the window down.** Share, Go live, Tailscale and alerts now show an
  empty list or an error when an older engine, or something in between, answers with something else.
- **Remove one cheat file and keep the others.** Cheats now stand under the file they came from, each file with its own
  **Remove**. The switches of your other files stay as they are. If cheats of that file are on in the running game,
  switch them off first. Minion has a Remove for each cheat file too; on the PS4 itself, close the game first. Send the
  helper again after updating. Not tested on a PS4 yet.
- **Minion's pages fit a phone.** On Cheats and other pages, names and buttons ran past the edge of a small screen.

## 14.0.21

- **The helper as one file, `ps4upload-helper.bin`.** It starts the ELF loader and the helper by itself: from a
  jailbreak page, any payload sender, or a USB stick. Get it in **Payloads > Send** or from the release. Not tested
  on a PS4 yet.
- **GoldHEN can start the helper at every boot.** On Connection, under **After a restart**, one button puts the file on
  the PS4 and the steps for GoldHEN's AutoRun are beside it. The app keeps it up to date. Not tested on a PS4 yet.
- **Hide or pin Play and Rooms** in the sidebar, like every other screen. **Edit** beside **Pinned** shows arrows to
  change the order.
- **New here?** While no PS4 is added, Home and Add a PS4 link to the first steps: from the network to your first
  game and save backups.
- **A short break when a job starts no longer fails it.** If the PS4 answered a moment ago, the app waits up to 10
  seconds for it. Not tested on a PS4 yet.
- **A PS4 that was reset can be connected again.** Its helper then has a new key, and the app only said that a
  different PS4 answers there, with no way on. Connection now has **It's my PS4** for that.
- **A slow install says why, where that is certain:** reading the package on this computer holds it back, or the
  connection runs at the limit of 100 Mbit, which is most often the cable. Not tested on a PS4 yet.
- **Help pages:** PS4Upload on a NAS, step by step, and how to build it yourself on Windows, macOS and Linux.
- **GoldHEN: "The ELF loader was sent, but port 9021 stays closed".** Two people reported this on firmware the
  ELF loader knows: GoldHEN took the file and never started it. One of them found the cause: with GoldHEN
  2.4b18.7 it never started, and after updating to 2.4b18.10 it did. The message now says so. And when port 9021
  is still closed after the `.elf`, the app sends the same ELF loader once more as a `.bin` file by itself, which
  GoldHEN's loader was first made for, and uses the way that worked first from then on. The `.bin` way is not
  tested on a PS4 yet.
- **Bug reports show why the ELF loader or the helper doesn't start.** For 40 seconds after it sends one of them,
  the app listens to what the PS4 itself says (the Klog Server of GoldHEN and nexHEN), and a bug report made
  afterwards has it, also when the helper never answered. It only listens, and nothing is sent anywhere unless you
  share the report. If you are stuck at "port 9021 stays closed": turn on Klog Server in GoldHEN's Server
  Settings, press Send helper once more, then create a bug report. Not tested on a PS4 yet.
- **Bug reports can be taken off a phone, and say which app made them.** A report made in the Android app stayed
  in a folder that only developer tools reach: there is a **Share** button now, and in a browser a **Download**
  button (the report lies on the computer the engine runs on). Every report said "App: unknown": it now names
  the app's version, and the device the app runs on (which kind of app, its screen, the controllers it sees).
  Reported from a real PlayStation Portal. Share is not tested on a phone yet.
- **Save backups are safer.** A backup that was cut short is never restored as "the newest" any more. Automatic
  backups that fail because the disk is full or a file can't be read now tell you; before, they failed silently.
  An emptied folder, a computer clock that was wrong, or a USB drive shared by two PS4s no longer pushes out good
  backups. Not tested on a PS4 yet.
- **USB saves say when they are really copied**, not when the copy has only started. Copies, moves, unzips and PS4
  backups end in Activity even after you leave their page.
- **Remote Play on Windows:** no more "play in full screen" card after leaving full screen, and the menu bar stays
  away while the mouse comes back.
- **Uploads and the queue:** "Send now" no longer brings a cancelled or paused upload back. Resuming a mostly sent
  archive is no longer refused for space it already used. After a restart the queue never follows an old install.
  An upload that changed while it was sent says so in the queue.
- **Automations:** "Rest mode" waits until the whole queue is done, and only says "resting" when the PS4 really
  went quiet. A package whose install has an unknown end is not installed a second time.
- **Servers and links, security:** a server you added, a payload's download page or a link can no longer send the
  app to addresses inside your home or to this computer. A password typed into the Server field is moved to its own
  protected field. Keys in download links no longer show up in logs or bug reports.
- **Servers and links:** errors now say what really failed, with a hint that fits. Testing a server you edit accepts
  the key you already trusted, and slow payload downloads can finish. A payload source that keeps its files at a
  different home address is refused now; add it with that address.
- **Helper on the PS4, security:** the pairing code is shown on the TV only and can no longer be read from the
  notification list. Saved network share passwords moved to a protected folder that file access can't reach. A
  download can't be redirected into your home network.
- **Helper on the PS4:** if an old helper hangs, the TV now says to restart the PS4 instead of "already running".
  Minion: an install that got lost is no longer shown as installed, and one slow cheat list no longer blocks every
  page. When the PS4 doesn't say whether a game runs, saves are left alone. Logs no longer grow without limit.
  Not tested on a PS4 yet.
- **Docker, on a NAS above all:** when the engine can't write to its data folder, the app says so on every screen:
  whose folder it is, who the engine runs as, and the command that repairs it. Before, every PS4 just failed with
  "the engine has no data folder".
- **Clean Up:** the later parts of a package in parts are left alone while it installs. More than about 30
  leftovers are now deleted in one go instead of being reported as "not deleted". A file being uploaded from
  another device is recognised even when the PS4's clock is wrong.
- **Updating Play or Minion on the PS4** checks first that the PS4 can reach this computer. Before, the old
  version was removed and then the new one could not be fetched.
- **A list the PS4 did not send is an error now**, not "nothing is missing" or "no captures". Health also says
  why a repair did not work.
- **A damaged or tampered .7z file** is refused when it is opened. A crafted one could make the app run out of
  memory, stop, or never finish.
- **Remote Play on a PlayStation Portal, a phone or a TV:** "Ctrl+Alt to release" no longer sits on the picture
  where there is no mouse, and the white layer that lay over the whole app after pressing a direction button first
  is gone. Reported from a real PlayStation Portal; the fix was measured on an Android 13 emulator, not on a Portal.

## 14.0.20

- **Web page: drop files and whole folders anywhere on Upload & Install.** Drop files, folders or a mix, or choose
  a folder; subfolders are kept. If the computer running the engine doesn't have enough space, you are told before
  anything is copied. If a file fails or you press Cancel, what arrived whole stays on the list and a half-copied
  folder is removed. Empty folders are left out. Tried in Chromium; not in Firefox, Safari or on a phone yet.
- **PlayStation Portal: the on-screen controller also goes away after an update.** Older versions could save it as
  on, and that setting stayed. It is now dropped once on a Portal. If you switch it on again, it stays on. A
  PS5Upload user found this on a real Portal. We haven't tried the fix on one.
- **PlayStation Portal: no more "Connect a controller" in a friend's room.** The Portal has its own.
- **Cancelling a copy or move on the PS4 says "stopped" again.** The app said that the helper was restarted and that
  nobody knows how it ended. AI agents now get "cancelled" too. A cancelled delete is no longer called failed.
- **A copy or move cancelled in its last moment says how it really ended.** It could count as cancelled although
  everything was already in its place. Needs the new helper. Not tested on a real PS4 yet.
- **Play Together: no more leftover "wants to join" notice on the TV when you answer in the app.** It can't be taken
  back there, so it now comes only when nobody has answered for 5 seconds.
- **Play Together: the page's PS button goes away once your controller's own PS button works there.** Many devices
  keep that button for themselves, so the page finds out when you press it.
- **Playing nearby says what to do on a guest Wi-Fi:** devices often can't find each other there, but the room code
  and the link work.
- **Payload downloads work where github.com can't be reached.** When it doesn't answer for 8 seconds, the file comes
  from GitHub's other address. This also helps the offline sign-in, which fetches its tool this way.
- **Remote Play with keyboard and mouse: the computer's cursor stays away after Esc in full screen.** It came up over
  the game's own menu. The next key or click gives the game the mouse again. Not tried on a real Windows PC yet.
- **Remote Play: the "press Ctrl+Alt" card no longer comes up in the middle of a game.** Quick camera turns looked like
  someone who wants the mouse back. Now it comes twice at most, and never again once you know the shortcut.
- **Bug reports now show why a cheat could not be switched,** and how much of the game a switched one changed.
- **Save backups survive a short break of the connection.** One dropped connection ended the whole automatic backup,
  and the other games then said "a game is open" when none was. Now each file is tried again for up to 30 seconds,
  and the reason shown is the right one. The backup of the whole PS4 does the same.
- **A download from the PS4 no longer stops at its very end** when the connection breaks just then.
- **After a reconnect the PS4 no longer reads a large unfinished file again from the start.** Needs the new helper. Not
  tested on a real PS4 yet.
- **Speed and time left are steadier** when progress comes in steps, and right again quickly after a pause.
- **A finished game folder backup or whole-PS4 backup is really on the drive.** Before, a power cut right after
  "done" could still damage it.
- **Bug Report: "Where reports go" is easy to read on small wide screens.** The buttons go below the text when there
  isn't enough room.

## 14.0.18

- **A running automatic save backup shows among the running tasks,** with its progress and a Stop. Before, the
  app said nothing about it until it was over, so with Docker you could restart in the middle of one.
- **Esc in full screen reaches the game, and the mouse stays with it.** With the mouse captured, the first Esc
  only took the mouse away. Now a quick Esc is Circle, and holding it leaves full screen. If the mouse pointer
  shows after Esc, press any key or click the picture. Not tried on a real Windows PC yet.
- **PlayStation Portal: a friend's game shows its picture too.** It uses the device's video chip, like your own
  Remote Play does since 14.0.16. Tried in a browser that pretends to be a Portal, not on a real one yet.
- **Updates also work where GitHub can't be reached.** When github.com doesn't answer for 8 seconds, the app asks
  GitHub's other address, and after that SourceForge. A download that breaks off goes on from the next place.
  This works on computers and on Android, from the update after this one. Nothing changes while GitHub answers.
- **You can choose where updates come from:** **Settings > Updates > Update from**: Automatic, GitHub or
  SourceForge. From SourceForge the app only takes updates with our signature, and it checks every file before
  it installs it. Pre-releases still come from GitHub only.
- **Update messages open the update settings directly,** no longer the top of Settings.
- **A new upload can't end up in the unfinished folder of another one** that is just being closed. This was seen
  only on a pretend console, never on a real PS4. Needs the new helper. Not tested on a real PS4 yet.
- **Linux app: another program on the same computer can't disturb its notifications any more.** A security update of
  a library.
- **The Android app is about half as big to download.** Its main part wasn't compressed. Android unpacks it when it
  installs the app, so the installed app takes more room than before. PS5Upload tried the same as an update on a
  phone emulator.
- **A finished download is really on the drive.** Before, a power cut or a USB drive pulled out right after "done"
  could still damage the file. The app now makes the drive keep the data while it arrives. The
  same goes for saves and packages that a friend shares with you.

## 14.0.16

- **Remote Play shows its picture on a PlayStation Portal,** and on other Android devices whose own web
  view can't decode it. The app uses the device's video chip there. Screenshots, clips and picture filters
  aren't available in that case. You install the normal Android app, which needs an unlocked Portal. In
  a friend's game the picture may still be missing there. A PS5Upload user confirmed that the same way works
  on a real Portal. We haven't tried it on one ourselves, or with a PS4.
- **PlayStation Portal: the on-screen controller stays away,** because the Portal has its own controls. You
  can still switch it on in **Play**. In a friend's game, a button offers it if the Portal's controls aren't
  found.
- **Bug Report no longer opens the keyboard by itself on a touch screen.** It opens when you tap a text
  field.

## 14.0.15

- **Folders with many small files copy faster from a server to the PS4.** In our tests with a slow network, a
  Windows share (SMB) gave about 4 times as many files a second, NFS 5 times, SFTP twice and WebDAV 1.5
  times. Some FTP servers answer sooner too. Not tested on a real PS4 yet.
- **SFTP: uploads from a slow server no longer end with "Timeout".** Below about 400 KB/s they often failed.
  Now only 30 seconds without anything from the server end them, and nothing is sent twice. Tested with a
  real SFTP server at 150 KB/s. Not tested on a real PS4 yet.
- **RAR archives with a password that has letters like ä or é open now.** The right password was called wrong.
  A wrong password for an older RAR with hidden file names is now called that, not a damaged archive, and
  an archive that needs a dictionary over 4 GB gets a clear message.
- **WebDAV: no more "redirected to another server" for a server's own address.** It came up with some servers on
  the standard ports 80 and 443, such as Apache on a NAS.
- **Share a screenshot or clip straight from the Android app.** Open it in **Screenshots & Clips** and press
  **Share** to send it to another app on your phone. Not tried on a phone or with a real PS4 yet.
- **A clip that can't be played now says so.** You see a message that tells you to download it, instead of a
  black box.
- **Save Data tells you when a save goes to a user who isn't activated.** The save may show as damaged on the
  PS4 until you activate that user in **Accounts**. We have this from one report about a PS5 and didn't check
  it on a real PS4.
- **Saves take less room on a phone.** The buttons of a save share one line, so more games fit on the screen.
  Long game names are also cut at the right end in Arabic and Persian.
- **Minion on the PS4: Saves shows all backups of a game.** Only the newest 8 were listed, and older ones
  could not be put back or deleted there. Each game now has its own page with every backup and the drive it
  is on, and it fits a phone screen. Naming a backup is on that page too. Needs the new helper. Not tested on
  a real PS4 yet.
- **Minion on the PS4: the game you backed up last comes first in Saves, and you can pin games to the top.**
  You can still sort by name, title ID or size. Your browser remembers the order and up to 20 pinned games.
  Needs the new helper. Not tested on a real PS4 yet.
- **The app no longer sends anything to the PS4's file server by mistake.** Somebody had set the loader
  port to 2121, which is FTP, and the helper send ended with "Broken pipe". The app now says why that port
  can't work, and a PS4 saved with it goes back to port 9021.
- **"The PS4 stopped answering" no longer appears because of one missed answer.** Right after a helper
  send, nothing on the PS4 may answer for 20 seconds before the app says so. Not tested on a real PS4 yet.
- **Replacing a user's account ID now also says that games and videos bought with the old ID can stop
  working.** PS4Upload never changes an account by itself.
- **Cheats from newer cheat files find the right place in the game.** Such a file describes a place in a
  new way, and PS4Upload took a part of it for something else, so the cheat could not be turned on. Today
  that is one file, for Blasphemous 2 (CUSA44317) version 01.05. Not tested on a real PS4 yet.
- **iPhone and iPad: the app keeps asking for the controller while you play.** It asked only when Remote
  Play opened or the stream started, which can be too early after the app was started again. The log now
  says which controllers it sees. Not tested on a real iPad yet.

## 14.0.14

- **You can set a game's play time yourself.** PS4Upload only counts what it sees running, so hours from
  before were missing. Press **Edit** next to the play time on the game's page and type the total. New
  play is added to it, and one press goes back to what was counted. Nothing changes on the PS4. Not
  tested on a real PS4 yet.
- **Play time is the same on every device that uses the same PS4Upload,** for example two browsers with
  the Docker version. Each one only showed what it had seen itself.
- **A computer you rename shows its new name on the PS4 within seconds.** The PS4 often kept the old name
  until the app had something else to tell it. Not tested on a real PS4 yet.
- **Properties of a folder in Files shows its size at once if it was measured before.** You had to press
  **Measure** again.
- **Save backups work into a network share on a Mac.** They could fail with "Operation not supported",
  although every byte was written. The same is fixed for packages you make and files copied into a share.
  Not tested with a real Mac share.
- **Health Check keeps its last result.** With the PS4 off, or after a crash, you still see what needed
  attention and when it was checked.
- **Files on a phone shows more at once.** The rows are one flat list with larger icons and the date on
  the right, and the bottom bar is lower on every page.
- **The PS4Upload logo can't turn into a question mark on a Mac.** It's part of the app now instead of a
  file that has to load.
- **The log says where the signal to wake a PS4 went,** also without detailed logs. That helps to find
  out why a PS4 stays asleep.

## 14.0.12

- **A download from the PS4 goes on after the PS4 went silent.** The app keeps the part it has, waits
  up to half an hour for the PS4 to answer again, and then gets only the rest. Before, it gave up
  after two minutes and threw the part away. A folder, which comes as a zip, still starts over.
- **A download no longer mixes an old and a new file.** If a file is replaced on the PS4 while it is
  downloaded, the app starts again with the new one. In a folder's zip, such a file is named in
  "NOT DOWNLOADED.txt". A file replaced within the same second by one of the same size is not noticed.
- **A backup never holds half of an old save and half of a new one.** If a game saves while its save is
  copied, the app copies it again. If it keeps changing, the backup says so instead of keeping a
  mix. This goes for save backups and for the backup of the whole PS4.
- **"Back up before a reset" names the games whose saves it could not copy.** It only gave a number, and
  the names were in a file of the backup. The restore checklist names them too.
- **"Keep my set-up on this PS4" never touches somebody else's PS4.** If you switched it off while your
  PS4 was off, and another person's PS4 then got its address, the app could delete what that person
  kept there. It now takes off only what is yours.
- **Removing PS4Upload from a PS4 leaves no log behind.** The helper wrote a small new one as it stopped.
- **A cancelled copy on the PS4 leaves nothing behind.** If you copied a folder and cancelled, or the
  drive filled up, the part that was already copied stayed there, often gigabytes, and the same copy
  was then refused. Both the folder you copy from and files that were there before stay as they are.
- **Old, half-finished files no longer get into a new upload to the same place.** That could happen when
  an unfinished upload's empty folder was deleted on the PS4, and the new one was called done. If the old
  upload can still go on, the app says so and tells you how to continue or delete it.
- **Waking the PS4 works more often on a weak network.** The call to wake up went out only once. If it
  got lost, on Wi-Fi for example, the PS4 stayed in rest mode although the app had sent it. It now goes
  out four times within two seconds, and on a computer with several network adapters also through the
  one that is in the PS4's network. Not tested on a real PS4 yet.
- **Minion on the PS4 installs all add-ons of a game.** **Install next** took the game and the first few,
  and never offered the rest once the game was there. It now adds every one the PS4 doesn't have yet,
  also when each is in a folder of its own, and the queue holds 512 packages instead of 64. Not tested
  on a real PS4 yet.
- **An upload no longer stands still for good after a bad connection.** If parts of the connection broke,
  for example on weak Wi-Fi, an upload could stay at "running" without ever going on. It now pauses for
  about 20 seconds and continues.
- **An upload no longer says "done" when one of its files was deleted on the PS4 meanwhile.** It ends
  with an error, and trying again sends what is missing.
- **Updating a payload keeps the build you picked.** Some projects publish several files, one for each
  range of firmwares. **Update** took the first one, even if you had chosen another. The list of
  versions now also says which of the files is on this computer.
- **A cheat that no longer fits your game can be switched off.** With another build of the game, or
  after a cheat file was updated, the app could refuse both on and off, and tried the cheat again at
  every start of the game. Not tested on a real PS4 yet.
- **A PS4 package made with PS4Upload no longer carries damaged add-on IDs of the game.** Some games
  have them. A PS4 doesn't mind, but users report that a PS5 with such a package installed freezes a
  few minutes after every start. This goes for packages you build from now on.
- **Games no longer vanish from the library without a word when a folder can't be read.** If a network
  drive went away during the scan, or a folder may not be opened, its games were just missing. The
  list under your games now names the folder and why.
- **Linux: a security fix in a library we use.** Another program on the same computer could cut the app
  off from the desktop's notifications (RUSTSEC-2026-0724). Your files and accounts were not affected.
- **PlayStation Portal: lists such as Picture and Frame rate no longer close the Android app,** and the
  app no longer shrinks into a small window when you leave it, because the Portal never came back from
  that. Not tried on a real Portal yet.
- **The app and the website now name the firmwares users play on.** Users told us that PS4Upload also
  works on 5.05, 12.50, 13.52 and 14.02. The texts still said that nobody had tried newer firmware.
- **Removing a PS4 from the list says what happens on the PS4.** Its games and saves stay, and settings
  the app keeps on it are taken off. The question still said that nothing changes there.

## 14.0.10

- **Restoring from your computer finds the saves of a PS4 backup.** The restore now takes the folder
  that the backup's own instructions name. Before, it said there were no saves in it.
- **"Uninstall it first" is no longer said when an earlier download is in the way.** With code
  0x80990015 the PS4 still has a download of that package on its list. The app now says to delete it
  under **Notifications › Downloads**. Not seen on a real PS4 yet.
- **A slow upload names a 100 Mbit cable or port** when the speed is just what such a link can do.
- **Mesh Drive: two devices that sync at the same moment** no longer wait a whole round for each other.
- **Saves come back after a PS4 reset, too.** After a reset, the PS4 may give its users other numbers. The
  restore from a PS4 backup now finds each user by the account ID, and never puts saves into the folder
  of another account. Activate the user with the same ID first, then start the game once and save. Not
  tested on a real PS4 yet.
- **Your settings leave a PS4 completely** when you turn off **Keep my set-up on this PS4** or remove the
  PS4 from the list. Before, what your other devices had put there could stay, and removing the PS4 left
  everything. If the PS4 doesn't answer at that moment, the app tells you. Giving a PS4 away? Remove it
  from the list while it is on.
- **Remote Play with a PS4 added by a name instead of its address:** on some phone hotspots, the app chose
  an address that can't work, and pairing and playing failed. It now takes the right one.
- **A file server that stopped answering** no longer makes the files wait for each other's sign-in, and one
  that shut you out for wrong passwords isn't asked again and again.
- **Can't find your PS4? Look for it names the reason** when it is on this device's side: a VPN in the
  way, or an address on another network than yours.
- **Home shows every running job** on its own line, with its PS4 and how far it is, instead of only "2 more".
- **Two packages have new names among the downloads:** PS4Upload Play for the PS5 is
  `Play-for-PS5-FAKE99265-….pkg`, and Minion for the PS4 is `Minion-FAKE99266-….pkg`. The apps in them
  are the same.
- **Security problems have their own private way:** **Bug Report › Security problem** opens a page on
  GitHub that only the maintainers can read.

## 14.0.8

- **Your devices no longer share settings and the console list through a PS4 by themselves.** Turn on
  **Keep my set-up on this PS4** (**Settings › This PS4**) on each device, for a PS4 only you use. The
  settings backups kept on a PS4 follow the same switch. For every other PS4, the app takes out what it
  kept there before.
- **Downloads from a link:** when the web server sent nothing for more than three minutes, the download
  ended with "progress stalled". The app now keeps trying and goes on from where it stopped. It
  gives up when nothing has come for a long time (about 20 minutes in our test). Not tested on a real
  PS4.

## 14.0.7

- **FTP servers that allow only a few connections:** when a connection broke off during a copy, the app
  signed in again while its old connections were still open. The server then refused it with "Too many
  connections", and the copy failed. The app now closes the old ones first. Files that
  wait behind a big one are no longer given up after a minute, and the app no longer opens extra
  connections after a file that takes longer than two minutes.
- **Very slow file servers:** an upload from a server that sends less than about 0.1 MB a second ended with
  "progress stalled". The PS4 now waits up to three minutes for the next piece. Needs the new helper. Not
  tested on a real PS4.
- **SFTP servers:** the app now also checks the server's key when a long connection renews its
  encryption, and stops if the key has changed.

## 14.0.6

- **Packages that aren't complete yet:** a package on the PS4 that is still downloading, or whose copy
  broke off, is now refused before anything starts. Until now the install began and failed partway, and
  with **Reinstall** the game was already removed by then. Needs the new helper. Not tested on a real
  PS4.
- **FTP servers that allow only a few connections:** the app now gives the server a moment to notice
  that a connection was closed before it asks for a new one. Copying could still stop there with "Too
  many connections".

---

## 14.0.5

- **Copying a folder from an FTP server:** when the server can't read one of the folders inside, the
  copy now stops and names that folder. Some servers list such a folder as empty, so its files were
  missing and the copy still said it was complete.
- **FTP servers that allow only a few connections:** copying from them uses at most four at a time for
  the files, and makes do with fewer when the server takes no more.
- **np-fake-signin:** its links now go to the author's page on GitHub, for its latest release. What
  the app downloads by itself is the same as before.
- **Bug reports are easier to read:** the helper no longer fills its log with a line for every file
  that isn't there. Needs the new helper; not tested on a PS4 yet.
- **Copy for an AI app** no longer sticks out of the error message on a phone.
- **Docker:** the image with the web page is about 17 MB smaller.
- **Building the image yourself:** there is one `engine/Dockerfile` now, for both images
  ([SELF_HOSTING.md](SELF_HOSTING.md) has the two commands).
- **Newer parts inside:** the libraries the app is built with are up to date.

---

## 14.0.4

**Fixed**

- **A crash through Tailscale.** When a relay connection closed while data from it was being handled, the app,
  the helper on the PS4 or PS4Upload Play could crash. This needs the new helper on the PS4 too. Not tested on
  a PS4 yet.
- **Big files to an FTP or SFTP server** no longer fail at the very end because the server had closed the
  waiting connection meanwhile.
- **Testing an NFS share without an export** now says when the server lets this computer into none of its
  folders. It said "Connected" until now.
- **Watching over the phone link:** the picture comes back by itself after the host stops Remote Play and starts
  it again.
- **Unpacking an archive:** if you look at another page while the window is open, it no longer asks for the
  password again when you come back.
- **Choosing a folder:** a folder window you left open by going to another page came back, but the folder you
  picked there was ignored. It now closes when you leave the page.
- **On phones, the "Duplicate" mark** no longer lies over the other marks on a game's picture.
- **"PS4Upload cannot start in this web view"** no longer covers an app that works, and goes away by itself.

---

## 14.0.3

**New**

- **A large upload no longer starts over because of one damaged block.** When the network or the computer's
  memory damaged data on the way, the whole file was sent again from its start, without a word and sometimes
  again and again. Now only the damaged part is sent again, and Activity & Logs says how much and what to
  check. If it keeps happening at the same place, the upload stops and tells you why. In a .zip that holds a
  compressed file over 2 GB, the damaged file is still sent again as a whole. This needs the new helper on
  the PS4 too. Not tested on a PS4 yet.
- **A warning when a file changes while it is being sent.** If a game or package was still downloading, or
  something else wrote to it during the upload, the PS4 could get a mix of old and new, and nothing said so.
  Activity & Logs now names those files and has a **Send again** button. It covers files and folders on this
  computer and plain .tar archives, not files on a network share, a link or another PS4. Not tested on a PS4
  yet.
- **Remote Play works on firmware 5.05.** A user paired and played there with 14.0.2. The other versions below
  8.00 have not been tested yet, and the app now says exactly that.

**Fixed**

- **The right hint when a network folder can't be reached.** With some port numbers (those that begin with
  522), PS4Upload showed a hint about FTP that had nothing to do with it.
- **A helper update waits for work on files.** Sending a new helper, also by itself, could cut off a copy,
  move, delete or snapshot that was running on the PS4. Now it waits, and an automatic update tries again
  later.
- **Copying saves to another PS4** (Backup & Restore › Match another PS4) goes on when you open another page.
  It stopped after the save it was at, and the comparison was gone when you came back.
- **Workshop keeps what you ticked** to leave out of a package when you open another page and come back. The
  shared folders list and the game panel in Play no longer start empty again either.
- **Snapshots on the PS4** (Files › Snapshots): one that is missing files is now marked "Incomplete" in the
  list. Folders too deep to be copied count as missing too. This needs the new helper.
- **Home Assistant settings** no longer keep showing an old error after the connection is back.
- **Your list of PS4s** no longer changes its order after a mouse press that slipped off the list.
- **Linux (.zip):** each start left a folder in the temporary files, and a big one if the app was killed. Old
  ones are now cleaned up at the next start.

## 14.0.2

PS4Upload and PS5Upload now share one design and one version number, so this version is 14.0.2. It also
holds everything planned for 0.0.38. **Send the helper again after updating.**

**New**

- **Say what you want.** Press Ctrl+K (Cmd+K on a Mac) and type it: "how much space is left", "wake the
  living room", "install Neon Drift". A card says what will happen, with one button to do it. It needs no
  AI and understands all 21 languages.
- **Share your screen with a friend.** Press it on Home or in Play, choose **Just watch** or **Play
  together**, and you get a link to send. Your friend opens it in any browser: nothing to install, for them
  or on your PS4. With Just watch the controller stays with you unless you hand it over. Rooms have had
  little testing on real PS4s so far, and Just watch none yet.
- **Automations.** Under **Settings › Automations**, PS4Upload does things by itself at a set time: wake the
  PS4, install new packages from a folder, back up its saves, then rest mode. It works with the window
  closed. Your scheduled tasks are there too. Backups and rest mode were tested on a PS4 Pro (FW 9.00);
  waking and installing were not yet.
- **Alerts on your phone.** Get a message when an install finishes, an upload fails, saves are backed up or
  a PS4 runs hot: over ntfy, Discord, Telegram or your own webhook, with quiet hours. Set it up under
  **Settings › Notifications**.
- **Save backups show the moment they were made:** a picture, what the game says about the save and how long
  you had played. Tested on a PS4 Pro (FW 9.00).
- **Your play time as a picture.** **Activity & Logs › Stats** shows how long you played each game, as a card
  to save and share. PS4Upload counts it while it runs.
- **Match another PS4.** **Backup & Restore › Match another PS4** copies over the games and saves your other
  PS4 doesn't have. Nothing there is replaced or deleted. Not tested between two PS4s yet.
- **Install a package from its parts, right on the PS4.** Choose **Install** on the first part in Files or
  Minion (`Game.pkg.0`, `Game_0.pkg` or `Game.pkg.001` and so on). If a part is missing, PS4Upload says
  which. Not tested on a PS4 yet.
- **Home Assistant.** See your PS4s there: on, resting or off, the game that runs and the temperatures. If
  you allow it, it can wake them and put them in rest mode. It needs an MQTT broker. Not tested with a PS4 yet.
- **Remote Play on PS4s below firmware 8.00.** They speak an older language, which PS4Upload now knows too.
  Not tested on such a PS4 yet. Thanks to SzDredd for the reports.
- **Android: progress on the lock screen, and a widget** that shows whether your PS4s are on and what they
  play. Not tested on a phone yet.

**Easier**

- **One place to switch PS4s.** A list with a colour, the name and what each PS4 is doing. One click
  switches, and you stay on the page you are on.
- **Send helper says each step and how it ended.** With GoldHEN, one press starts the ELF loader and sends
  the helper. Not tested on a PS4 yet.
- **Pair for Remote Play with one press.** The PS4 makes the number by itself. If that doesn't work on
  yours, the form for the PS4's PIN is still there. Tested on a PS4 Pro (FW 9.00) only.
- **A PS4 that doesn't answer** has buttons to look for it, wake it or send the helper. If its address
  changed, one press switches to the new one.
- **If your PS4 can't download from this computer,** you hear it before the install starts, and can copy the
  package to the PS4 first instead. An update waits for its game instead of failing with it.
- **Connection has one card for each PS4:** how it is doing, every way to reach it and what happens after a
  restart. **Add a PS4** finds one, or takes an invite or a typed address. You can also change a PS4's
  address on its card, and its name and settings stay. Not tested on a PS4 yet.
- **Files shows your files first.** Adding files and folders and the search are in the toolbar. In a browser
  you can now drop files and folders on the page to upload them. When an upload ends, its file appears in the
  list by itself: it used to take a press on Refresh. Several uploads that end together are one message
  with a number.
- **A new look for Home:** what is running comes first, with the game's picture, and the card for Play takes
  its colours from the game you played last.
- **Pages open at once.** The first visit to each page used to take a third of a second longer than needed.
- **Better translations.** About 3,600 texts were corrected, some of which said the wrong thing. French,
  Turkish and Indonesian now address you in one way.

**Fixed**

- **Screenshots know their game.** On a PS4, every picture was listed under the same wrong name, so the
  filter and the link from a game's page didn't work.
- **Nothing starts on a PS4 that is falling asleep.** It says it is in rest mode at once, but still answers
  for some 20 seconds. In a test, work that began in that time was followed by a PS4 that needed its power
  button. The app now waits, and the helper on the PS4 takes on nothing new until the PS4 is on again,
  whichever app or device asks. The same goes for a restart or power-off. What already runs may finish.
  Not tested on a PS4 yet.
- **Scheduled rest mode is more careful:** the PS4 stays on while a game is open or someone uses Remote Play
  or a room, and running work is waited for, also from another device.
- **Downloading a very large folder from the PS4 starts.** When the PS4 needed more than 10 minutes to read
  the folder, the download ended with "the job could not be attached". Not tested on a PS4 yet.
- **If the app can't start, you see why.** The message for that was there, but below the edge of the window,
  so the window just stayed empty.
- **A room opens only when you press the button,** and its link works for as long as the room is open.
- **"Uninstall and install again" checks the package first,** so a missing part no longer costs you the game.
  If the PS4 goes away in the middle of it, PS4Upload waits, looks again and goes on, instead of saying
  that the uninstall failed when it had worked.
- **An install that fails always says why.** Now and then the queue said that the PS4 stopped answering, when
  the PS4 had given a reason, for example a full drive.
- **Two helpers sent at the same moment no longer get in each other's way.** The one that came second could
  wait for a minute and a half before it gave up. The same goes for pressing **Send helper** several times in
  a row.
- **"Helper could not start" can fix itself.** When the helper's folder on the PS4 (`/data/ps4upload`) is
  damaged, or a file sits in its place, the helper now moves it aside to `/data/ps4upload.broken-<time>` and
  makes a new one. Nothing is deleted, but the helper then starts fresh, and its settings and backups are in
  the moved folder. Not tested on a PS4 yet.
- **A friend who leaves a room is gone at once.** The message could get lost on the way, and you saw them as
  reconnecting while their place stayed taken.
- **A VPN is no longer taken for your PS4.** Some VPNs answer on every port, and the search listed such an
  address as a PS4 with the helper. If you type one in, Send helper now tells you to use your PS4's own address.
- **Windows: the app opens on the newest Windows 11 builds.** On build 26300 it could stop with "PS4Upload
  could not open its window". It shows its window first there now, and tries a second time on any Windows if
  the first try fails. Not tested on such a PC yet.
- **Search (Ctrl+K): Enter opens the first result,** also when your mouse pointer rests on another one.
- **A link to watch, on your own network, opens the picture at once,** without asking about the app first.
- **The fan card shows the PS4's real setting** instead of assuming 79 °C.
- **Play setup no longer gets stuck at the offline sign-in.** On some PS4s (seen on firmware 5.05) the
  sign-in works, but the PS4 leaves the online ID empty, and step 4 never got its tick. It now goes by
  the sign-in's files. Not tested on 5.05 yet.
- **Safer uploads: AVA1 1.0.24.** Many fixes in the part that moves your files. A file that changed while
  an upload was stopped can't end up half old and half new, files you removed meanwhile are not sent, and
  some uploads and downloads no longer hang. A folder sent again after a full drive or a power cut no longer
  gets stuck. Tested on a PS4 Pro (FW 9.00) with the version just before: 950 MB and 3,000 small files,
  stopped, changed and resumed.
- **PS4Upload's own ELF loader can't be stopped by a broken payload.** It refuses such a file and goes on.
  Tested on a PS4 Pro (FW 9.00); still not tested on 13.52 to 14.04.
- **Uninstall says it is done only when the game's files are gone.** Before, the space could still be
  taken. If they are still there after 15 seconds, PS4Upload tells you.
- **Nothing is sent to a PS4 by itself while a game is open on it.** If you turned on automatic bring-up,
  reconnecting or helper updates, they wait until you close the game. Buttons you press work as before.
- **Android: a mouse belongs to the game in Remote Play.** With a mouse or a keyboard cover's touchpad, the
  tablet's own pointer no longer moves over the picture, and a double click no longer leaves full screen.
  The release shortcut gives the mouse back. Not tested on a tablet yet.
- **AI agents: Accept works at once.** When PS4Upload asks you before something risky, "Allow it once" is
  already ticked, so Accept is your yes and Decline your no. Before, Accept stayed blocked until you
  ticked it. The question is shorter too, so nothing of it is cut off. Tried in Claude Code.
  An AI app that answers by itself, faster than anyone can read, approves nothing, and the message names the
  usual reason. In Codex that is **Full Access**, which never shows you the question.
- **AI agents: you are asked in more cases:** before a game is uninstalled to install it again from the
  queue, before copying, moving or unpacking replaces files, and before fewer save backups are kept. And if the file that keeps "agents
  can only look" is damaged, agents can only look; before, they could change things.
- **"Make room" suggests uninstalling a game only when your Collection has its complete package.** A cut-off
  file, a missing part or a game folder no longer counts as a copy.
- **Your PS4 got a new address:** when you switch to it, failed and stopped items in the queue go there too.
  The queue moves only when PS4Upload is sure it is the same PS4.
- **Restoring a folder backup** no longer replaces a file on the PS4 that could not be backed up first.
- **Less left on your computer:** removing an upload from the queue also removes the copy fetched from a
  server for it, and a folder copy from a server that fails removes what it had written. A copy that two
  uploads share stays until both are done.

---

## 0.0.37

- **GoldHEN works on firmware 13.52 to 14.04 (#188, #190).** No release of the ELF loader starts there,
  so PS4Upload now brings its own build of it. Press "Start the ELF loader with GoldHEN" and the app
  sends it for you; nothing is downloaded. It is also used on some old firmwares that no release
  covers. Every other firmware keeps the release it had. It starts and works on a PS4 Pro with
  firmware 9.00, but it is not tested on these firmwares yet: please tell us if it works for you.
- **Many installs in a row take less time (#191).** Every add-on took about four seconds, whatever its
  size. PS4Upload now sees sooner that a package is done, and add-ons follow each other at once. After
  a game or an update there is still a short pause, because the PS4 needs a moment to put it in place.
  Packages are also read ahead while they are sent, which should help most when they are on a hard
  disk or a server. Installs tested on a PS4 Pro (FW 9.00).

Another check of the whole app found the problems below.

**Saves**

- **Restoring a save can no longer leave it half old and half new.** Opening a game at the wrong
  moment stopped the second half, and nothing repaired it until PS4Upload started again. Now it is
  finished or undone by itself as soon as it can be, and you are told when neither works.
- **A restore that got stuck no longer stops that game's automatic backups,** and it follows a PS4 that
  got a new address.
- **A save backup that fails now shows a message,** once, not after every try.

**Play Together**

- **Push to talk on a phone can't leave your microphone on.** A quick tap on the button could.
- **PS4Upload Play gets back into a room after the connection drops.** Friends who were let in before
  come back without you being asked again, in the browser too.
- **Switching invites to "Wi-Fi only" takes an open room off the internet at once.**
- **Internet rooms keep working after the computer changes network,** without starting PS4Upload again.
- **More routers open the port by themselves** (those with NAT-PMP or PCP but without UPnP).
- **The port a room opened on your router is closed even when the room ends in a crash.**
- **A room takes as many players and viewers over the internet as it says.** It stopped at eight.
- **With two PS4s streaming, friends on the first one keep their picture when they come back.**
- **On an iPhone, the others are heard without turning your own microphone on.** Not tested on an
  iPhone yet.
- **Room chat in PS4Upload Play:** a message you sent in the first moment after joining no longer
  disappears from your own screen. Not tested on a PS4 yet.
- **PS4Upload Play's room chat** shows how often a line was repeated after you reconnect. Not tested on a
  PS4 yet.
- **On a phone, the room says to keep the app open** while friends play.

**Files, servers and packages**

- **A game folder sent to your server goes on after a lost connection,** and files that could not be
  removed after a failure are named.
- **A damaged package is refused when you build or merge from it.** Before, the damage was copied.
- **Packages on a server are read again after a network problem.** One failure showed them as
  unreadable until PS4Upload started again.
- **NFS: a file replaced on the server is the new one at once,** and links to files work.
- **FTP and WebDAV: a list that can't be read in full is an error.** Files could be missing from a copy
  that said it was done.
- **Reading from SFTP and other servers should be faster.** Not measured yet.
- **Mesh Drive: a big file that was cut off goes on where it stopped** instead of starting over, as long
  as PS4Upload stays open.
- **A copy from one PS4 to another goes on by itself when both are back.** It gave up when the one it
  reads from was off for a while.
- **Health and Cleanup leave uploads from your other computers alone** while they run.

- **FTP and WebDAV: a folder that could not be read no longer blocks a copy after you delete it.**

**The rest**

- **On Linux, the app no longer uses a Docker copy of PS4Upload on the same computer as its own.** That
  one can't see your files, so uploads failed. The two now run side by side.
- **On Linux, starting PS4Upload a second time no longer breaks the one that runs** (the zip version).
- **The Linux AppImage's window has its minimise and maximise buttons on Ubuntu,** as your desktop has them.
- **On Linux without tray icons (GNOME with that extension off), closing the window no longer hides the
  app** where you can't get it back.
- **"Rest mode after uploads" still comes when a download or a copy was running** as the upload ended.
- **The ELF loader's firmware list has the old firmwares too** (4.00 to 5.03, 5.07, 5.53 and 6.02), for when
  the app can't tell which one your PS4 has. Not tested on them yet.
- **A payload the ELF loader can't read is refused before it is sent.** It could stop the loader.
- **When a PS4 gets a new address, its fan setting, cheats, storage name and waiting queue go with it.**
- **"Rest mode after uploads" waits until nobody has played for five minutes.** It could come between
  two games.
- **Typing a port saves it when you are done,** not digit by digit: 9090 was kept as 909.
- **Android 9 and 10: updating inside the app** no longer says the update is signed by someone else. Not
  tested on such a phone yet.
- **An update that was cut off on a Mac or Linux cleans up after itself,** and puts the old app back.
- **Health can remove a home screen entry whose game is gone.** The PS4 refused it, because that game is
  not installed. Not proven on a PS4 yet.
- **Cheats:** one that could not be looked up for a moment stays on, and a list that came only in part
  says so.
- **Scheduled tasks** are not run twice when a computer starts with the wrong date.
- **Mesh Drive** says when the clocks are too far apart to empty its trash.
- **AI agents: a question you never saw is no longer called your "no".** If your AI app closes the
  question or can't show it, the agent is told that nobody answered. Nothing runs without your yes, as
  before.

## 0.0.36

- **Clear steps for GoldHEN and nexHEN (#188).** Setup asks which one you use and shows the steps for
  it. The helper always goes to the ELF loader on port 9021, unless you type another port for this
  PS4 on Connection. When nothing answers there, every place that sends the helper says how to start
  the loader; before, the update banner, Home and Play only showed the error, and Connection showed
  nothing when an older helper was running. The app picks the ELF loader version that knows your
  firmware, and says when you need nexHEN. Not tested on a PS4 yet.
- **"Copy for an AI app" on errors.** It copies the error and the log around it as a ready question,
  to paste into the AI app you use. Addresses, passwords and keys are removed; nothing is sent by
  PS4Upload itself.
- **AI agents: the engine asks you before the riskiest actions.** Before deleting, restoring a save,
  uninstalling or stopping a game, sending a payload, running a command or changing the PS4's power,
  your AI app shows you what will happen and asks. A yes counts once, for that action only. This
  needs an AI app that supports the newest version of the standard (2026-07-28); others work as
  before. Two more ready-made tasks: why an install failed, and tidy my library.
- **The app and its helper programs are built with newer tools and libraries.** Nothing should look
  or work differently. If something that worked in 0.0.35 stopped working, please make a report on
  the Bug Report page.

Another check of the whole app found the problems below. The fixes pass the automated tests. Tested
on a PS4 Pro (FW 9.00): the new helper, stopping an upload and going on with it, sending an upload
again after deleting some of its files, installing a package, a save backup, and that Minion refuses
a cut-off backup. The rest is not tested on a PS4 yet.

**Play Together**

- **"Play from another device" is private again.** Someone you let into a room before could join it
  on your home network or over Tailscale without you being asked. Now nobody gets in without your
  yes. A second controller next to your own device works there too.
- **A friend who vanished while asking for shared files no longer blocks the others,** and turning
  internet invites off also ends share links over the internet.
- **Receiving a share checks that it is the sender's computer** on the home network too. A link made
  by an older version may be refused there: ask for a new one.

**Saves**

- **A restored save never goes over newer progress.** It no longer waits behind other uploads, and
  right before it is written the app checks that no game runs and that the save did not change.
- **A restore cut off by closing the app** is finished or undone the next time the PS4 answers.
- **A save backup in Minion that was cut off** (power, USB drive, helper update) is no longer listed
  as a good one and can't be put back.
- **Automatic backups:** a new backup is never deleted because the computer's clock was wrong once.
  The list of backups says which PS4 made each one.

**PS4s and the helper**

- **A PS4 with a new address keeps everything.** Switch now also takes its automatic backups,
  scheduled tasks, Remote Play pairing and Mesh Drive folders along, and says what stayed.
- **Updating the helper asks first** when Minion is backing up saves or installing from a network
  share, or when an archive is being extracted.
- **"Rest mode after uploads finish" waits** while you play over Remote Play, in a Play Room or on
  the PS4 itself.
- **Setup:** a wrong address can be changed, and adding a second PS4 goes on where you were.
- **Removing a PS4 forgets its loader port and settings.** Play time and history stay.

**Installs and files**

- **Retrying an upload sends the files that are missing.** If an upload stopped or failed, and you
  deleted some of its finished files on the PS4 before you pressed Retry, those files stayed
  missing. Now they are sent again. Needs the updated helper.
- **Installs from a network share in Minion** go on after a pause of more than five minutes.
- **Remove extra copies, Rename and Organize** leave packages alone that are being sent, installed or
  wait in the queue.
- **Retrying a copy from one PS4 to another** no longer stops at "already there".
- **More download links work:** some servers were wrongly told they can't send a file in pieces.
- **Mesh Drive:** a device with a wrong clock no longer empties the trash for everyone.
- **A drive that is full to the last byte** shows 0 free, not millions of TB.
- **Settings files that can't be read are kept.** A damaged list (your PS4s, tasks, the queue, Mesh
  Drive folders, Collection folders, fan settings and others) was replaced by an empty one. The old
  file is now kept beside the new one.

**Phones and the app**

- **Saving several captures at once works on phones,** and Restore on Saves works on iPhone.
- **A skipped update is never installed,** and a download that was cut short leaves no broken file.
- **App links from web pages** can no longer start a game, and ask before they turn your phone into a
  controller.
- **Bug reports** say more: repeated lines are folded, the PS4's logs go four times further back,
  other people's names are left out, and passwords or keys in quotes are always hidden.

## 0.0.35

- **A Play Together picture that freezes on an iPhone starts again by itself.** If the picture
  stops moving for 3 seconds while the game keeps arriving, the page starts it again, and a
  paused picture plays again at once. The host's log now gets the guest page's picture report
  (before, it always said the page never reported its picture). Not tested on an iPhone yet.
- **A lighter picture instead of a choppy one.** When a player's connection can't keep up, the
  PS4 is asked to send a lighter picture for a while, and it goes back up once the connection
  keeps up again. Before, the player's picture skipped ahead. Viewers who only watch don't lower
  it for the players. Not tested on a PS4 yet.

A check of the whole code found the problems below. The fixes pass the automated tests. Tested on a
PS4 Pro (FW 9.00): the new helper, uploads, installing a split package, and restoring a folder that
was gone. The rest is not tested on a PS4 yet.

**Copies and installs**

- **Linked files on an FTP or SFTP server arrive whole.** In a folder with many links to files, some
  could be sent cut short and still count as done. A file that changes on the server during an
  upload now ends it with a message.
- **A split package is deleted with all its parts,** and Rename and Organize leave it as it is.
  Before, only its first file was deleted or renamed.
- **A split package's install goes on after the app restarts.**
- **An unfinished copy from one PS4 to another goes on after the app restarts.** Before, it stopped
  with "already there".
- **Installs from a link download each part once.** With a fast server, the same data could be
  downloaded up to three times. An upload from a link starts over when the file at the link has
  changed.
- **Uploads that wait more than a few days keep their files on this computer.**
- **A deleted scheduled task stays deleted after a restart.**

**Saves**

- **A folder backup can be restored when the folder is gone from the PS4,** for example after a new
  drive.
- **Backups that missed the PS4 drive are copied there later,** and old folder backups on that drive
  are removed, so they no longer fill it.
- **A save is not backed up while a game you just opened may be writing it.**
- **Minion's save backup takes every save of a game,** up to 1024 files, or says that it can't. Before, it
  stopped at 256 without a word.

**Playing**

- **A guest whose phone drops off the network is noticed within seconds,** so their place can be
  taken again.
- **Someone let in from Rooms to play gets a controller of their own** when the helper has guest
  controllers. Before, they could only watch.
- **In Docker, blocking one guest no longer blocks everyone at home.**
- **With two PS4s streaming, friends stay on the one they play on.**

**App and helper**

- **"Rest mode after jobs" waits for every upload,** also ones started in another browser, from a link or
  with Retry.
- **After the PS4 went down right after a helper send, the app no longer sends the helper by itself**
  for 30 minutes, as it already said.
- **A copy or delete the PS4 lost track of is no longer called done.** One missed answer from the PS4
  no longer ends it on the screen either.
- **Screens you leave during a job are not stuck when you come back.**
- **Bug reports hide a Windows user name that has a space in it.** Before, the part after the space
  stayed.
- **Updating the helper waits for the old one** when it is busy with a slow network share or an
  uninstall. Before, the PS4 could end up with no helper running.

## 0.0.34

- **Split packages install.** A package kept as several files (`Game_0.pkg`, `Game_1.pkg`… or
  `Game.pkg`, `Game.pkg.0`…) installs with **Stream & install** as one package: pick its first
  file and the PS4 gets all the parts in order. No need to join them first. The Packages list
  shows it with its full size. Not tested on a PS4 yet.
- **Faster installs from an http:// link.** The PS4 used to download such a link by itself over
  one connection, which could be slow. Now this computer reads it over several connections and
  passes it on, as it already did for https:// links. A link whose server can't send the package
  in pieces is still downloaded by the PS4 itself. Not tested on a PS4 yet.
- **The helper writes a timed "still running" line to its startup log every 5 minutes.** When
  the PS4 stops answering in the middle of an upload, the next Bug Report zip shows when the
  helper last ran and what it was busy with.

---

## 0.0.33

- **Swiping on the on-screen touchpad no longer presses it.** Touching the touchpad used to push
  its button the moment your finger landed, so games read every swipe as a tap. Now a finger that
  slides is a swipe only, a quick tap is a short press, and a finger held still holds the press
  (for combos such as L1 + R1 + touchpad).
- **A bigger on-screen touchpad and shoulder buttons.** Sideways, the touchpad is about twice as
  deep and sits under the Controller/Touchpad switch instead of behind it. L1, L2, R1 and R2 are
  larger and easier to reach. Not tested on a phone yet.
- **Chat in a Play Together room opens on the first tap again.** On the guest page a tap on the
  room's chat button could pop the page's card over it mid-press, so the chat never opened. The
  on-screen touchpad there also starts at the top and stays clear of the room's buttons.

---

## 0.0.32

- **No more flash when the app opens.** The window now starts in the colour of the theme you last
  used, and the page puts your saved theme on before it first draws, so the Android app no longer
  flashes white and a light theme no longer flashes dark. Not tested on a phone yet.
- **Better logs for controllers whose buttons arrive wrong on Android.** When a PlayStation
  controller's buttons come in mixed up, a Bug Report now shows what the phone sends for each
  button, so we can fix the rest.

---

## 0.0.31

- **Installing or updating PS4Upload Play and Minion from the app works again.** In 0.0.30 the app
  found no console version for its own Play and Minion packages and showed them as unavailable.
  0.0.30's packages for the PS4 and PS5 are now on its release page too.

---

## 0.0.30

- **Installs work again after sending the helper to port 9090.** On port 9090 (GoldHEN's own
  loader) every payload runs in one shared process. A helper sent there after another one found the
  PS4's installer already started by the earlier helper, took that as an error, and every install
  ended at once. That happened after each update until the PS4 restarted. The new helper now uses
  the installer that is already running. Checked on a PS4 Pro by starting the installer twice in
  one helper; not tried on port 9090 itself yet. Thanks to SzDredd for the report and the logs.

---

## 0.0.29

- **Swipes on a controller's touchpad reach the game over Bluetooth.** A DualShock 4 or DualSense
  on Bluetooth sent only presses of its touchpad, never where the finger was, so a game's swipe did
  nothing. PS4Upload now asks the controller for its full report, which has the fingers, on the
  Mac, on Linux and in Chrome or Edge. On Windows a controller on Bluetooth still gives only the
  press; use a cable there for swipes. Not tested with PS4Upload on a PS4 yet.
- **Shift + drag on the picture swipes while the mouse is captured.** With the picture holding the
  mouse, the drag stayed one point on the touchpad; it now moves the finger.
- **Fewer freezes in Remote Play.** When the app's window was held up for a moment, the picture
  froze until the next full frame came, often over a second. It now waits through the moment and
  catches up, with no extra delay while it keeps up. Not tested on a PS4 yet.
- **A steady rumble lasts.** A rumble the game holds now goes on as long as the game asks, instead of
  stopping after a second. Not felt on a controller yet.

---

## 0.0.28

- **A DualSense on some Android phones reads right.** On phones without the system's PlayStation
  controller support, circle and R1 did nothing, other buttons were shifted and the right stick
  moved L2/R2. PS4Upload now spots this and reads the controller right. Not tested on a phone yet.
- **A controller on Android lets go of its buttons when you switch away.** A button or stick held while
  you switched to another app or pulled down the notifications stayed pressed when you came back. Now
  everything is let go when PS4Upload loses focus. Not tested on a phone yet.

---

## 0.0.27

- **Installs from a link download several pieces at once.** Installing or sending a file from a link
  now uses several connections together, so it is faster on slow or far-away servers. Not tested on a
  PS4 yet.
- **The phone keyboard stays away once you put it away.** On Remote Play's touchpad, after you hid the
  phone's keyboard with Back or a swipe, the keyboard button stayed lit and the keyboard came back at the
  next touch. Now putting the keyboard away lets go of typing too. Not tested on a phone yet.

---

## 0.0.26

- **Installing from an https link is faster.** PS4Upload read the link in small pieces and started a new
  download for each one, which could hold an install to about 1.5 MiB/s. Now one download runs from start
  to end. Sending a file from a link to the PS4 works the same way. Not tested on a PS4 yet.
- **Joining a room with a password says where the password comes from.** The join page showed a bare
  Password box that looked like an account sign-in, and password managers offered to fill it. Now it says
  the host set a password for the room and to ask them for it, and password managers leave the box alone.
- **Hide titles from the Games grid.** Apps that show up like games (a media player, a homebrew launcher)
  can now be left out: **Hide from Games** in a title's ⋯ menu, or **Hide** in **Select** mode for several.
  Hidden titles leave the counts and Recently played too. Once something is hidden, a **Hidden** chip lists
  it, and **Show in Games** in its ⋯ menu (or **Unhide** in **Select** mode) brings it back. Nothing changes
  on the PS4. Not tested on a PS4 yet.
- **Workshop: PS4 games whose trophy files would stop them at start.** When a merged update's trophy file is
  encrypted, the game's own is now kept, and the extra `trophy00.trp` some dumps add (a second copy of the
  game's first trophy file) is left out of the package. Before, the PS4 could refuse to start the game ("The
  data is corrupted"). The Workshop also warns before building when a trophy file can't be read or the
  trophy files don't match the trophy lists the game names. Not tested on a PS4 yet.
- **Delete an add-on from the PS4 on the game page.** In a game's Add-ons tab, an installed add-on's **⋯**
  menu has **Delete from the PS4**. After you confirm, the PS4 removes it the way Settings › Storage does,
  and its package files are not touched, so it installs again from them. Close the game first. The item
  shows only with this release's helper or newer. Not tested on a PS4 yet.
- **With one PS4 saved, the engine uses it when a call names none.** A script or an AI assistant that left
  out the PS4's address got "missing addr" even with only one PS4 in the app. Now that PS4 is used; with
  several saved, the address is still needed. Not tested on a PS4 yet.
- **More for AI assistants.** They can now press buttons on the PS4 without Remote Play, read the engine's
  recent events, read part of a file on the PS4, look at one job, and find out why an install ended (the
  PS4's code, free space, and the TV's picture when Remote Play runs). Not tested on a PS4 yet.
- **Workshop: work folder (optional).** Under **③ Options** you can set a **Work folder**, for example
  on a fast internal drive. Packages and game folders are then made and checked there, and only the
  finished result goes to your output folder. Useful when the output folder is on a slow USB drive or
  a network share. If moving the result is stopped or fails, making the same game again with the same
  settings only finishes the move. Leave it empty and everything works as before. Not tested on a PS4
  yet.

## 0.0.25

- **Minion: find saves faster.** The Saves page has a search box for a game's name or title ID, and sorts
  by name, title ID or size (#164).
- **Minion: saves of a game that isn't installed have its name.** They showed only the title ID; now they
  show the name and picture the PS4's Saved Data screen uses (#164). Not tested with a removed game on a
  PS4 yet.
- **Minion: back up several saves at once.** "Back up all shown" backs up every game the search shows, or
  tick the ones you want on "Choose saves to back up" (#164).
- **Collection: rename a copy.** On a game's page, **Rename…** in a copy's menu gives its package file (or
  game folder) a new name where it is, on this computer or on a saved server that allows renaming.
  **Suggested name** gives it the name Organize collection would give it. A name already in the folder is
  refused, and nothing is ever replaced. Not tested with a real network server yet.
- **The OpenCode card works with OpenCode 2.** With OpenCode 2, the card in **MCP & API** said "Not added"
  even when PS4Upload was set up in OpenCode, and **Add to OpenCode** saved the setting only for one folder.
  Now the card reads OpenCode 2's settings, and Add saves for your whole user account, as it does on
  OpenCode 1. OpenCode 2 is tested only against its settings format, not with OpenCode 2 itself.
- **Sending the helper is quicker.** It goes without its debug data: 3.0 MB instead of 4.6 MB.
- **A PS4 that went silent after a helper send is left alone for 30 minutes, also after the app restarts.**
  Before, closing and opening the app ended that pause, and the next automatic send could go to a PS4 that
  had just stopped answering.
- Under the hood: library updates (#163).

---

## 0.0.24

- **Minion: putting saves back works again.** Since 0.0.22 Minion keeps its own window open, and the PS4
  took that window for a running game, so it said "Close the game first" (#157).
- **Minion: the ✕ in "press ✕" shows.** The PS4's browser has no font with the controller's symbols and
  showed an empty box; they are now drawn (#156).
- **Minion's Saves (#157):** give a backup a name, delete a backup, and choose whether new backups go to
  the PS4 or a USB drive. The page says where they are kept. Backups are listed in the order they were
  made, even when the PS4's clock went back.
- **Save Data: copy a save to another version of the same game.** A disc and the digital edition (or two
  regions) keep separate saves. Your save of the other version is backed up first. Start that version
  once and save, so there is a save to copy into. The copy was tested on a PS4 Pro; a game loading it was
  not yet.
- **Save Data: see your backups with the PS4 off,** and sort the list by last changed, name or size.
- **Play: the message about missing sound can be closed.**
- **Play Rooms: clearer help when ✕ is held back.** The message now says how to get out: press left a few
  times to reach Add User, then ✕. In PS4Upload Play it was also cut off in some languages.
- **Games: a game with an update waiting still says it's installed.**
- **Delete a game folder**: a folder stays when something inside it is waiting in the queue.
- **Play Rooms**: if PS4Upload can't read the room's saved password for a moment, the room asks for one
  instead of opening without. Saved friends, blocked people, paired apps and your own devices are no
  longer lost when their file can't be read once.
- **Folder backups with your saves**: a folder nested too deep to back up whole now says so, instead of
  leaving files out.
- Under the hood: library updates, including the one the Android app uses to talk to the phone. Its
  features were checked again on a Pixel 9 Pro XL.

---

## 0.0.23

- **Uploads after a short disconnect**: when the connection to the PS4 dropped and came back quickly, an
  upload could stand still for 10 minutes and then fail. It now carries on. Send the new helper to the
  PS4 for this.
- **Copies on the PS4 and downloads of big files** can be faster. Not measured on a PS4 yet.

---

## 0.0.22

- **PS4Upload Minion opens in its own window**: the app no longer uses the PS4 Internet Browser, so the
  browser still opens on your jailbreak page after a restart. Minion fills the screen. **Close Minion**
  at the top closes it, and ○ goes back (on Home it closes Minion). Update the Minion app and send the
  new helper. Tested on a PS4 Pro with firmware 9.00 (#141).
- **Delete a game folder**: a game's page can now delete a whole game folder kept on this computer,
  from the copy's "…" menu. It goes to the Trash where there is one, after a question. A folder that
  holds another copy, or that is in use, is left alone.
- **PS button on a Mac**: macOS sometimes stops passing a controller's PS button on to apps until the
  controller is reconnected, so it did nothing in Play. The app now reads it from the controller itself.
  Not tested on a PS4 yet.
- **One place to choose the PS4**: Play › Another device and Settings › This PS4 now use the PS4 picked
  at the top, and stay open when you pick another one. They had their own list, which could name a
  different PS4.
- **Play Rooms on a phone**: the chat and mic buttons no longer cover R1 and ○ on the on-screen
  controller. Sideways they sit under the touchpad, upright above the controller.

---

## 0.0.21

- **Play your PS4 from anywhere, with nobody at home**: get a code at home under Play › Another
  device and type it on your other device: a car, a laptop, a TV or a phone. PS4Upload at home wakes
  the PS4, starts the stream and shows each step on that device. Choose Remember, and next time you
  only press Play. When you leave, Play ends by itself in a minute or two. At home you see one line
  with who is playing, End and Watch here, and the computer stays awake while you play. You can turn
  off "Let my devices start Play and wake the PS4". Not tested on a PS4 or in a car yet.
- **Play has three tabs**: Play here, Another device and Rooms. Under Another device you get the code,
  rename or forget your devices and choose the picture for them, or play a PS4 at another place on
  this device with a code from there.
- **New page, ps4upload.phantomptr.com/play**: play your own PS4, join a friend's room or find an open
  one, from any browser. Any code box takes a room code, a code from home or a link.
- **A page for your car**: bookmark ps4upload.phantomptr.com/car in your car's browser. It has big
  buttons for your PS4 and for joining a room. In a Tesla, Full screen checks whether the address bar
  went away, and if not shows the way through YouTube step by step. Not tested in a car yet.
- **On-screen controller in Arabic and Persian**: the buttons are no longer mirrored.
- **Delete copies on a server**: a game's page can now delete package files kept on a saved server,
  from the copy's "…" menu. A server has no Trash, so it asks first and the file is gone for good. If
  the server doesn't allow it, or the copy is in use, it says so.
- **Play Rooms from Docker Desktop**: when PS4Upload runs in Docker Desktop on a Mac or Windows PC, it
  can't open a port on your router, so friends on mobile data may not get in. The connection check and
  the invite now say so.
- **Upload & Install**: several packages added together now install in the right order: games first,
  then updates, then add-ons. An update whose game is in the same list no longer gets a warning.
- **Backports that are a whole game**: when the PS4 says the game is already installed, "Install over
  it" tries to put the package over that game without uninstalling it. When you add several packages,
  a box does the same for the whole list. Not tried on a PS4 yet, and the PS4 may still refuse.
- **Back up before a reset**: choose the folder the backup goes to. Cancel now stops it right away,
  also in the middle of a file, and the bar shows how far the backup is and starts from the beginning.
- **Windows: "The app's engine is not answering"**: when Windows keeps the app's usual ports for
  itself, the app now uses another one instead of not starting.
- **Offline sign-in on firmware 13.52 and newer**: the app now says clearly, before you send it and in
  Play's set-up, that the 1.4 sign-in file does not start there, and that restarting or sending it
  again won't help. Before, it blamed the file or asked you to try again.
- **Offline sign-in, the file**: a 1.4 file you picked yourself is recognized, and used again next
  time, so you only pick it once.
- **Undo sign-in** no longer fails over a setting the sign-in never changed. Not tried on a PS4 yet.
- **Installs from a Windows computer**: the app lets Windows send more at once, which can make
  installs over the network faster. The log now says which network adapter an install went through.
  Not tested on a PS4 yet.

---

## 0.0.20

- **Screenshots & Clips**: screenshots and clips on the PS4 itself can now be deleted too, not only
  copies on a USB drive. You are asked first; deleted captures can't be brought back. Not tried on a
  PS4 yet: if a deleted shot still shows in the PS4's Capture Gallery, restart the PS4.

---

## 0.0.19

- **Firmware 13.52 to 14.04**: the helper no longer stops with "Unsupported firmware" there. It
  now starts on the firmwares its toolkit knows, up to 14.04. Not tried on those firmwares yet.
- **"Nothing answered on port 9021"**: when Send helper finds no ELF loader, Connection and the
  setup steps say how to start it. With GoldHEN, one button sends the ELF loader to GoldHEN's port
  9090, waits a few seconds, then sends the helper. You can also send the helper to 9090. Help has a
  new answer, "The helper won't send or won't start". Not tested on a PS4 yet.
- **Screenshots & Clips**: with only captures on the PS4 itself selected, there is no greyed
  "Delete (0)" any more, but the reason: those are deleted in the PS4's Capture Gallery. Delete
  counts only the copies on a USB drive.
- **Offline sign-in**: the card says that the sign-in file's 1.4 build does not start on firmware
  13.52 and newer (a limit of that build), and what to do when its site gives the file to web
  browsers only.

- **Invite a device**: on a PS4's card in Connection, a QR code and a link add that PS4 to
  another phone or computer's PS4Upload. The link only says where the PS4 is; with "Ask before a
  new device can connect" on, you allow the new device from the same window.
- **"The connection keeps dropping"**: when a PS4 drops in and out several times, the app says so,
  with advice for a cable or Wi-Fi, and for a USB drive that disturbs the PS4's Wi-Fi. Not tested on
  a PS4 yet.
- **When a PS4 stops answering right after the helper was sent**, Connection says what to do
  (restart it, run the jailbreak, send the helper again), and the app does not send the helper to it
  by itself for 30 minutes. Not tested on a PS4 yet.
- **Which way a PS4 answers**: when a check finds no PS4, its card shows what answered at home
  and over Tailscale, port by port.
- **Settings › App › Engine** (computers): point the app at an engine on another computer, or
  restart this computer's engine.
- **A user the app set an account ID for is gone from the PS4**: Users says so, until you press OK.
- **Settings › App › Minion**: keep Minion off on PS4s you add from now on.
- **Haptic feedback** on Android phones and tablets: a short vibration on switches and choices.
  Turn it off in Settings › Accessibility.
- **Activity**: an entry's details show how much of how much went, the speed, and how it ended.
- **Settings › Uploads › Behavior**: Always overwrite without asking, Show the file list during
  uploads, Start the queue when you add something (off: what you add waits until Start queue),
  Auto-resume uploads after a failure, and Check files on the PS4 after writing. Not tested on a
  PS4 yet.
- **Another folder** when an upload's name is already in the PS4 folder: pick a drive or folder,
  and see where it will land. A copy to another PS4 that failed for the same reason can go
  somewhere else from its row too.
- **Mirror now** on an upload sends the same files to your other PS4s.
- **Uploads say what slows them down** ("Limited by: network", the PS4's drive, the files on this
  computer), with a short hint after half a minute of slow speed, and split the time left into
  sending, the PS4 writing, and the total. Not tested on a PS4 yet.
- **Sends from other devices** in Tasks: a copy between PS4s started on another phone or computer
  can be taken over or resumed here. Not tested on a PS4 yet.
- **Settings › Files & saves**: download the PS4's system files (off by default, reading only),
  and keep folder sizes fresh in the background (off by default). **Data & reset** shows the game
  pictures kept on this computer and can clear them.
- **Download from a link into a PS4 folder**: Files › more (⋯) › Download from a link. This
  computer downloads the file and sends it to the folder that is open as it arrives; it shows in
  Tasks and goes on where it stopped like any upload. Not tested on a PS4 yet.
- **Rename from title** in Files: a package on the PS4 gets a name made from its title, title ID,
  version and kind, with the same patterns as Games' Rename, or your own. Not tested on a PS4 yet.
- **Health fixes things in one click**: Fix sets the PS4's clock to this computer's, and a new
  "Leftover files" line lists unfinished uploads and old speed-test files, then deletes them only
  after you have seen the list and said yes. Not tested on a PS4 yet.
- **Space no file uses**, in Clean up: checks whether a USB or extended storage drive counts more
  space as used than its files take, which is what a deleted file something still holds looks
  like. Not tested on a PS4 yet.
- **See the install links this computer is serving**: "Serving n" in Games lists them with how
  much each sent, a Copy link, and Stop.
- **Workshop: leave out languages.** Under ③ Options, "Leave out languages (advanced)" lists the
  voice and text files of each language a game has, by their names, and leaves the ones you tick
  out of the package or game folder to make it smaller. Risky: a game may need a file left out.
  Not tested on a PS4 yet.
- **Workshop: a game folder straight to a server.** Making a game folder, choose Save to › A server
  and a folder on one of your saved servers: the files go there one at a time, `eboot.bin` and
  `param.sfo` last.
- **Workshop: finish a package whose check stopped.** A package written in full whose last step
  (reading it back) was stopped, or cut off by closing the app, is now kept and offered with Check
  and finish, so nothing has to be made again. Or delete it.
- **Automatic save backups do more.** Choose which PS4s are backed up (a new one asks first and
  says how big its first backup is), keep a copy of each backup on the PS4's own internal storage,
  USB drive or extended storage, arrange the backup folder by user, back up the folders a homebrew
  app or emulator keeps its saves in (and put them back), and follow each run in Backup progress,
  with Cancel, Retry and Continue. A save backup still goes back only to the same PS4 and user.
  Not tested on a PS4 yet.

## 0.0.18

Not tested on a PS4 or in the Mac app yet: tested in a browser.

- **A key to get your keyboard and mouse back from Play.** Press Ctrl+Option (Mac) or Ctrl+Alt
  and let go: the keys stop playing the PS4, the pointer comes back, and the app's own shortcuts
  work again. Click the picture to play again. A small "Ctrl+Alt to release" shows while you play,
  and the first time a card says so. Change the key, hide the reminder, or turn off "Hold Esc to
  release too" in Settings › Controls › Shortcuts. Not tested in the Mac app yet.
- **Phones**: What's new and other windows stay below the status bar, so their close button can be tapped. It sat under the status bar on Android.
- **Accounts › Remote Play** is now a full card: whether this app is paired with the PS4, the
  PS4's name, and the signed-in user's account ID as base64 and as a number, each with a copy
  button. Pair right there with the number the PS4 shows at Settings › Remote Play Connection
  Settings › Add Device (a PS4 can't make the number for the app), using the signed-in user's
  account ID or one you type. Not tried on a PS4 yet.

## 0.0.17

Tried on a PS4 Pro: Minion from the PS4 itself (opened by the PS4Upload Minion app), its pages, a
package install from the PS4, a payload download, and backing up and putting back saves. Installs
from network shares and links are not tested on a PS4 yet. Send the helper again after updating.

- **Minion runs on the PS4 itself**, with no computer on: open the PS4Upload Minion app, or type
  `http://127.0.0.1:9133/` in the PS4's browser. Install from the PS4, USB drives, network shares and
  links, follow the queue, your game folders, games, cheats, payloads, saves and power. It is on by
  default; turn it off for a PS4 in Settings › This PS4 › Minion, where you can also let phones and
  computers at home open it. What only the computer has stays in **Minion from this computer** (off
  by default).
- **In the PS4's browser** move the pointer onto a choice with the left stick, then press ✕.

## 0.0.16

Tried on a PS4 Pro: Shell, snapshots, Mesh Drive, packages already on the PS4, the network list, the
clock and the PS4Upload Minion app. The rest is not tested on a PS4 yet. Send the helper again after
updating.

- **Games** is one grid: games installed on the PS4, packages in your folders and on saved servers,
  with search, sorting and filters. A game's page shows every PS4 that has it and its copies.
- **Workshop** makes several packages in a row, and can look inside a package.
- **Upload & Install** lists packages already on the PS4 or a USB drive, asks before a batch, and its
  list can be started, stopped, retried and reordered.
- **Snapshots** in Files: keep a copy of a folder on the PS4 and put it back later.
- **Clean Up** can plan how to make room, and remove a game's updates.
- **Save Data** backs up and restores every save to a USB drive at once.
- **Mesh Drive** in Shared Folders: one folder kept the same on your computer and your PS4. Deleted
  files go to a trash folder for 30 days, and a change on both sides keeps both copies.
- **Shell** under Diagnostics: simple commands on the PS4 from this computer only. It can't touch
  PS4Upload's keys or anything outside /data and your drives.
- **Each PS4 has its own settings** for rest mode and waking up, and can be brought up by itself
  (off unless you turn it on).
- **Payloads** has named lists that send several payloads in order.
- **Console** shows the PS4's network, its clock (with Set to this computer's time), the load, and
  can eject a disc or beep.
- **Home, More, TV mode, Help, Backup & Restore and Accounts** look and work like the rest now.
- **PS4Upload Minion**: a small app that opens Minion from the PS4's home screen, and the steps to
  open Minion in the PS4's browser. Tried on a PS4 Pro.

## 0.0.15

- **Pages and names.** The sidebar is shorter. Install is now Upload & Install, Saves is Save Data,
  Network sources is Shared Folders, Hardware is Console, Users is Accounts and Console backup is
  Backup & Restore. Search and Disk usage are inside Files, and Processes is inside Payloads. Your
  pins and old links still work.
- **Settings** has two tabs, App and This PS4, with everything in groups.
- **Pin as many screens as you like.** The Pin button stopped working after 12.
- **Clear** the app's log, the helper's logs and the PS4's kernel log on the Logs screen, the install
  history, and jobs stuck as running in Activity. Clearing a log only empties the view: bug reports
  still have it.
- **New icons.** PS4Upload Play's icon has a play button, and Minion's page has its own icon.

## 0.0.14

Tried on a PS4 Pro: PS4Upload Play installs, updates, opens, lists the public rooms and closes. Joining a
room is not tested on a PS4 yet. Send the helper again after updating.

- **Install PS4Upload Play** works. It failed with "The engine couldn't use that request", and so did
  every package from an https link. Your computer now passes the package on, so keep PS4Upload open
  until it is installed.
- **Updating PS4Upload Play** takes the old version off first, as a PS4 needs. Its settings stay.
- **Installs** that worked are no longer shown as failed. One that failed can be tried again: the PS4
  said it was already installed.
- **Cancelling an install** frees the queue at once.
- **Rest, restart and power off** say so when the PS4 didn't do it.
- **Profile pictures** up to 20 MB can be sent. Over about 1.5 MB failed.
- **Public Play Rooms** always need your yes first, also when another program opens the room.
- **Clips.** Saving the last seconds of a game works in the Mac and Linux apps, and late sound goes
  where it belongs.
- **Set up a PS4** no longer shows in a new browser when PS4Upload already knows your PS4.
- **Reset all settings & data** can't be undone by device sync while it runs.
- **Full screen** works in a friend's game, and with a phone as the controller.
- **Go live's** download bar moves, and Set up Play no longer stays on "Waiting" on a slow network.
- **PS4Upload Play's logo** is no longer cut off on the TV.
- **Mac:** a capture device's picture shows in Play. **Linux:** a DualShock 4's touchpad and light bar
  work with the .deb and .rpm. **iPhone:** taking a photo for a user picture no longer closes the app.

## 0.0.13

Play was tried on a PS4 Pro: 720p and 1080p at 60 fps, the keyboard, the stats and the settings.
Everything else here is not tested on a PS4 yet. Send the helper again after updating.

**Play**
- **A new player.** A bar over the picture has stats, screenshot, record, sound, picture size, phones,
  your room, go live, the PS button, the game menu and full screen. Reconnects by itself, and says what
  ended a stream.
- **Docker and VPN.** Play starts from Docker, and through a VPN or Tailscale relay. It said "the PS4
  does not answer on the network" there.
- **Plain http pages** show the picture too. When the engine has HTTPS on, one link opens the secure
  page.
- **More settings**, in four tabs: bitrate, video decoding, low delay, sharpening and upscaling, crop
  to 21:9, sound buffer, dead zones for each stick and more. Your settings are kept.
- **Set up Play** goes one step at a time and ticks what it can read from the PS4.
- **Play as another user.** Pair several users of one PS4 and pick who to play as.
- **Game menu.** Turbo buttons, macros, mouse aim, cheats, save backup, temperatures and Fan boost.
- **Drop a package on the picture** to install it, now or when you stop playing.
- **Play a game from its page**, the Games list, the search box or Home, with Settings › Experimental ›
  Launch and close games on.
- **In the apps.** Picture in picture that stays on top, full screen made for phones, screenshots and
  clips saved to Photos or Downloads, a capture device's picture, and your controller's touchpad,
  rumble and light bar. Linux gets switches for video problems.

**Play with friends**
- **Play Room.** Opening a room goes step by step. Your room shows who is asking, the players and how
  good their connection is, and who is watching.
- **Join a friend** inside PS4Upload: from Rooms, a code, a link or a QR code. Rooms on your own network
  show up by themselves.
- **Phones as controllers** work from the app too.
- **Go live** has a new panel, and works from the phone and iPad apps.

**Cheats**
- **Switch a running game's cheats on and off**, in Play's game menu or on the Cheats screen. If a cheat
  doesn't match your game's version, nothing is changed.

**Settings**
- **Saved as you change them**, also in a file on your computer, so they come back after a reinstall.
  More of them are the same in every browser and on every device that uses the same PS4.
- **Backups.** A copy of your settings is kept each day: Settings › Backup. Passwords and pairings are
  never in it.
- **Reset all settings & data** starts over on this device. Your backups stay, and nothing on your
  PS4 changes.

## 0.0.12

- **Share.** A save a friend sent goes into the user you picked, also after a look at another screen.
  Before, the choice went back to the first user, whose save was then replaced. The same when you
  pick whose saves to send.
- **Install.** A package whose checks found a problem waits for your answer. It could be added by
  itself after a look at another screen.
- **Clean Up** leaves the package of an interrupted install alone, so you can resume it.
- **Games check** can remove the update a deleted game left behind, and says so when the PS4 did not
  really remove it. Send the helper again to get this. Not tested on a PS4 yet.
- **Remote Play.** A button no longer stays pressed on the PS4 when the browser that plays drops off
  the network, or is closed while another one shows the same stream. Not tested on a PS4 yet.
- **Files.** Save the folders you upload to with the star in the path bar, and open them with one
  press.
- **What you typed stays** when you come back to a screen: the backup folder and server in Saves,
  Tailscale's fields and the upload speed limit. Captures keeps what you ticked.
- **Copy to another PS4** asks before it deletes what was already copied.
- **Reload** and restoring settings also warn you while Remote Play is on.
- **Dark themes.** White text on the update buttons and on selected text is easier to read.

## 0.0.11

- **PS4Upload Play is back in the downloads.** 0.0.10 came out without its PS4 and PS5 packages.
- **Play rooms.** Typing a room's name while the last one is still being saved no longer loses it.

## 0.0.10

The helper ran on a PS4 Pro with firmware 9.00: several devices at once, an upload read back, rest mode
and waking. Tailscale and the rest have not been tried on a PS4 or a phone yet, unless it says so.

- **Tailscale.** Use your PS4 away from home: PS4Upload joins your Tailscale network by itself, with
  no Tailscale app. Sign in under Settings › Tailscale, then turn it on for the PS4 on the
  Connection screen. Off until you do. Your home network always comes first, and the status bar says
  when the app goes through Tailscale. You choose which of your devices may reach the PS4.
- **Uploads hold on.** They wait up to ten minutes for a PS4 that stops answering, and unfinished
  ones are still there after the app restarts. Installs keep going when the app restarts. An upload
  always asks before it replaces a file; in big folders it sometimes did not.
- **Nothing falls asleep.** Your computer or phone stays awake while something uploads, installs or
  streams. Settings › This PS4 can try to keep the PS4 awake too; on the PS4 Pro it did not stop it from
  resting five minutes after it was woken over the network with nobody signed in. A PS4 in rest
  mode is woken when an upload waits for it, if it is paired for Remote Play; you can turn that off.
- **Android.** Uploads and installs go on when you leave the app or lock the phone, with their
  progress in a notification. Share files to PS4Upload or open a .pkg with it. Files and folders are
  picked where they are, without copying them first: Android asks for access to all files, and No
  keeps the old way. Remote Play keeps playing in a small window. The bottom tabs and the keyboard
  no longer cover things.
- **Play on your home network.** Wi-Fi room links, a phone as a controller (scan a code on the Play
  screen) and PS4Upload Play now reach your computer. Other devices still can't use the app itself.
- **Play Rooms.** Friends who ask to join show on every screen, your room lists everyone and the game
  you play, and the app asks before anything ends a friend's game. Settings › Play Room has a
  connection check.
- **Remote Play** runs on in a small window when you leave Play. It ends by itself when nothing
  shows it for a few minutes; before, it could go on for good.
- **From a network server straight to the PS4,** with no copy on your computer first. Download a
  whole PS4 folder as a zip.
- **Saves** are backed up when you close a game (with automatic backups on). Name a backup to keep
  it, delete one, put back one from your server, search, and filter by user.
- **Games check** finds broken games and leftovers. Install has a history.
- **Docker** finds PS4s on your home network: it only looked on Docker's own, and took so long that
  the search failed. Needs `PS4UPLOAD_ALLOW_IP` or `PS4UPLOAD_PKG_HOST_IP` to name that network
  when Docker runs on a Mac or Windows.
- **Web UI.** Browsers of one server share the PS4 list, the sidebar and settings, and Copy works
  over http.
- **The app** starts even when another program uses its port, restarts its engine if it stops, and
  opens its window where you left it. Bug reports include crashes and never passwords or stream
  keys. Add PS4Upload to an AI assistant with one press in MCP & API; it also repairs an entry that
  still has the old port.
- **Mac:** Remote Play's microphone and room voice should work now. **Linux:** controllers that the
  app did not see, and fewer white windows. **Arabic and Persian:** names and tabs read the right way.
- **Minion** can clean up leftovers.

## 0.0.9

- **New ports.** PS4Upload now uses 19310 (the app and web UI), 19311 (packages the PS4 downloads),
  19312 (HTTPS) and 19313 (Minion's spare), so it never meets PS5Upload's. After updating: open the
  web UI at port 19310, use the new address Settings shows for Minion on the PS4, and set up your
  AI assistant again from the MCP screen. In Docker, change a published port or a firewall rule
  that names 19123 or 19124 (a port you set yourself stays). Update PS4Upload Play too.
- **Website.** The home page now shows Play Rooms with a Find a room button and the rooms open now,
  your PS4s, Share, Play, Minion and a list of everything the app does, with new pictures in every
  language.
- **Website downloads** list PS4Upload Play's packages for PS4 and PS5.
- **Use one PS4 from several devices.** Your phone finds and joins the helper your computer already
  started: the app looks by itself, says PS4Upload is already running there, and one tap on Add
  connects. Needs this version's helper on the PS4. Not tested on a PS4 yet.
- **Who gets in.** Any device on your home network can now use the helper without a code. Turn on
  "Ask before a new device can connect" on the Connection screen to allow each one first. The list
  there shows every device, to rename, remove or block.
- **Finding a PS4** works with Remote Play turned off on it.
- **Sending the helper** warns when another device is busy on the PS4 or the helper there is newer,
  and sends nothing when the same one already runs. Two devices no longer install at once.
- **Connection** no longer shows a PS4 as off after one missed answer. On Android the app says when
  the phone keeps it off your network.
- **Updates on a computer** download in the background and install when you quit, or with Restart
  now. They carry on after a lost connection, can be cancelled, and can install by themselves
  (Settings › Updates). If one does not install, the app says why and offers it again. A .deb or
  .rpm asks for your password. Only updates signed by PS4Upload install. Not tested on Windows or
  Linux yet.
- **Updates on Android** show their progress and open Android's own dialog. Not tested on a phone
  yet.
- **Updates in the web UI** say how to update, and who is playing in your room.

## 0.0.8

An audit of the whole app after 0.0.7: what did not work, what could lose data, and what was hard
to read. None of it has been tried on a PS4 yet, apart from starting the helper.

- **Rooms: passwords, friend passes and room codes work.** In 0.0.7 a room's host could not open
  any of them from the app or the website, so each read as a wrong password. A 0.0.8 host also
  lets in friends who are still on 0.0.7.
- **Rooms: Close room and Stop work while a friend is playing** (Stop asks first). A player who
  picked a user that was taken gets their controller back and the next player gets a turn;
  closing a room or removing a guest no longer leaves the host's controller doing nothing;
  blocking a guest removes every controller of their console; a removed guest gets no more picture
  or sound. A room with no region chosen says the host's own.
- **Remote Play opens in the web UI** (Docker, a browser, behind a reverse proxy); it was refused
  there. It remembers the quality you chose, and Start right after Stop waits instead of saying
  busy.
- **Restoring saves.** A save's two files now go together: if one does not arrive, the PS4 keeps
  or gets back the save it had, and the app says so. Restore questions name the PS4 and whose
  saves are replaced.
- **Save backups.** Automatic backups no longer remove another PS4's backups when it had the same
  address, and wait while a restore is half-way. A friend's save, a USB set or saves from another
  PS4 that could not be restored leave no folder among your backups. A USB export says so when a
  file could not be copied. Backups sent to a server no longer load each save into memory, and
  large ones to a WebDAV server are not cut off after two minutes.
- **Cleanup** no longer offers a package that is being installed or waits on the Install list.
- **Files.** A refresh can no longer show an older list or another PS4's files. Names that differ
  only in capital letters are refused, with both names, before anything is written to a USB drive
  or a Mac or Windows disk. Replace is a red button.
- **Users.** Undo of an offline activation also clears the account ID it made, and refuses when
  another user is in that slot now. A picture change checks its copy of the old files first.
- **Payloads.** Project page and release page links open again (they did nothing in the app); a
  running playlist shows in Activity with a Stop. Links in About and the offline sign-in open too.
- **Network sources.** Show more no longer lists one folder's files in another. A WebDAV download
  is never sent to an address on your own network; very deep folder trees stop with a message;
  SFTP says "permission denied" instead of "sign-in failed" for a folder you may not open.
- **Safer.** The PSN sign-in backup and PS4Upload Play's folder on the PS4 can no longer be read
  or changed through Files or the API. A cheat file's name can no longer place a download outside
  the cheats folder. Minion looks at a package link only from its own Install page. Uninstalling a
  game that is running is refused: close it first. AI assistants now ask before copying or
  unpacking over files, adding a cheat file, changing automatic backups, or pressing buttons
  through Remote Play. The audit log records turning on Minion, experimental features and
  changes by assistants, and marks Minion's changes.
- **Android.** Remote Play's microphone and room voice can ask for permission (they were refused
  without asking), and touch controls vibrate. Packages waiting on the Install list are still
  there after the phone closed the app. The app installs on Android TV, opens in TV mode and
  follows the remote. Not tested on a phone or TV yet.
- **Phones and narrow windows.** Saves, the queue, uploads and other lists keep names readable:
  buttons move under the name. Files keeps file names in a narrow window. Games shows two covers a
  row. Saves lists your games first. The app icon is no longer cut off.
- **Easier to read and use.** A failed load shows the same card everywhere, with Retry. Dark
  themes no longer put white text on pale blue; links and badges in Light and Peach are darker.
  Health no longer says a nearly full drive has room. Home says "Checking…" until the PS4 answers.
  Tab out of a row's menu continues from its button. PS4 tabs fade where they run out of room.
- **The helper.** Stopping or replacing it waits for its last background work. Extracting a zip
  no longer stops half-way on a very long file name. It looks in a second place for the PS4's CPU
  usage; that stays off until tried on a PS4.
- **Schedules.** A clock change or a new time no longer runs a task twice or marks it missed.
- **Settings backup** includes Play settings, key remap, update choices, the playlist and TV
  mode; older backup files still work.
- **Play Together.** The port opened on your router is closed when you close the app, and at the
  next start if it was stopped another way. Long guest names follow the same rules as short ones.
- **Smaller fixes.** Sharing: two things received at once each get their own folder, and a
  receive lost to an engine restart says so. Screenshots load small pictures. Minion never tells
  you to type "localhost" on the PS4. Bug reports mask one more kind of address. Help describes
  Payloads, logs and updates as they are now. A release whose phone build failed says so and
  tries again.

## 0.0.7

- **Share with a friend.** Send saves, screenshots, clips, cheats or a note by link. Nothing goes
  until you press Allow, and what a friend sends stays on your computer until you put it on the
  PS4. Your own saves are backed up first. A friend's save may not load on your account. Not tried
  on a PS4 yet.
- **Copy to another PS4.** In Files, copy files and folders from one of your PS4s to another,
  through your computer. Copies show with your uploads, and nothing is replaced unless you say so.
  Not tried on a PS4 yet.
- **Phones:** the bottom bar no longer covers a dialog's buttons.
- **Payloads** has three tabs: Library, On the PS4 and Send payload. The Library lists every payload
  once: download it, see its versions, update it, go back to an older one and send it. Downloads
  are checked against what their release lists, and files made for the PS5 are not offered. The web
  page can send payloads too. Not tested on a PS4 yet.
- **A game's page has Updates and Add-ons tabs** that follow an install: Waiting, Installing, then
  On the PS4 as soon as it is done. Not tested on a PS4 yet.
- **Name your drives.** In Volumes, give a USB drive a name; it follows the drive to another port
  and shows in Files. Needs the new helper. Not tested on a PS4 yet.
- **Hardware** shows each drive's partitions, and warns when nexHEN also sets the fan. Needs the
  new helper. Not tested on a PS4 yet.
- **Saves** show when they last changed, and the PS4 can show a notice when a backup check ends
  (off until you turn it on). Not tested on a PS4 yet.
- **PS4 packages made in Workshop** from games with trophies no longer stop at the start with
  NP-103284-8. Not tested on a PS4 yet.
- **Minion.** Long names stay readable, an old install error goes away, and what is already
  installed says Reinstall. Not tested on a PS4 yet.
- **A new helper.** Checking files after writing is faster, it is found again after rest mode, and
  it finishes a game launch before it stops. The kernel log works while another payload holds it.
  Not tested on a PS4 yet.
- **With nexHEN,** sends wait while it starts, and it can install a package when the PS4's own
  installer can't start. Not tested on a PS4 yet.
- **Files.** Double-click a payload on the PS4 to run it (it asks first), and show your computer's
  newest files first. The app's own settings folder stays out of the list.
- **Games list.** It could come up empty when two screens read it at the same moment.
- **Languages.** Clearer and more consistent wording in all 20 translations, with the PS4's own
  names for its menus and buttons.
- **Your saves and files are safer.**
  - A save backup says so when it could not read a user's saves, instead of leaving them out.
  - Automatic save backups are made again after you choose another folder.
  - Cleanup leaves a folder alone if you have put files in it since the scan.
  - "Uninstall and install again" checks the package before it removes the game.
  - Copying saves to another PS4, or restoring them from a USB drive, asks first.
  - Deleting several items in Files stops if you leave the screen, and says how many were deleted.
- **Uploads and the queue.** After a restart, a queued upload goes on with its own files. "Send now"
  no longer leaves a queued upload paused. A PS4 that is busy or off gives fewer errors, and no
  longer slows down your other PS4s.
- **Installs** to an external drive no longer show as failed, and one that could not start is
  cleared from the PS4. Not tested on a PS4 yet.
- **Safer on a network.** The engine is stricter about websites and other devices reaching it.
  Minion's pages are fully off until you turn Minion on. Behind a reverse proxy, see the updated
  guide: the proxy has to pass on the visitor's address.
- **Install on quit** never puts an older version over a newer one, and on Windows the app stays
  closed afterwards. Not tested on Windows yet.
- **Smaller fixes.** Open in Files opens the right folder. Saves and the speed test no longer get
  stuck if you look at another screen meanwhile. Microphones turn off when you leave the stream.
  Scheduled rest mode waits for installs and backups. Undoing a user's offline sign-in leaves the
  other users' alone.
- **PS4Upload Play, the console app.** On a PS4 or PS5, join friends' rooms on the TV; on your
  own PS4, see and run your room from the couch. It finds PS4Upload on your home network by
  itself, and pairs with a code on the TV or by itself through PS4Upload's helper. A console app
  can join an internet room through PS4Upload on its home network.
- **Install PS4Upload Play on a PS4** from PS4Upload: install, update, remove and open it.
- **The PS5 build of PS4Upload Play** says PS5 where it means the console it runs on.
- **In PS4Upload Play,** Settings › Rooms hub keeps your own or a friend's hub, Host sends the
  helper first when it isn't running, and closing a room leaves a stream you are watching alone.
  Not tested on a console yet.
- **Play Rooms in the app:** a Private tab, your friends' open rooms, Play again with Send
  invite, and more room settings (name, viewers, chat, language, what people see before
  joining). The guest page can send a room to PS4Upload Play on your PS4 or PS5, and the Rooms
  page has a link preview picture.

- **Remote Play motion controls.** Turn on Motion controls and tilting your DualShock 4 (in
  Chrome or Edge) or your phone moves the PS4's controller, for games with motion controls.
  Not tried on a PS4 yet.
- **Instant replay.** Remote Play can keep the last 15, 30 or 60 seconds of your game; Save
  replay turns them into a video on this computer. Not tried on a PS4 yet.
- **Wake & sign in.** Home's power card wakes the PS4 from rest mode and signs in the user you
  paired for Remote Play, without starting a stream; if that user has a passcode, the app asks
  for it. Not tried on a PS4 yet.
- **Save backups on a network server.** Automatic save backups (also the ones a schedule runs)
  can be copied to a folder on one of your saved servers (SMB, FTP, SFTP or WebDAV), with a Test
  button. If the server can't be reached, the backup on this computer is still made and the
  server is tried again next time. Not tried on a PS4 yet.
- **Folder sizes in Files.** Measure sizes works out what each folder holds and keeps it, so the
  Size column shows folders too; a "What takes space?" scan fills them in as well.
- **About this PS4.** Hardware shows the system software, processor, memory and how long the PS4
  has been on (with the new helper). Not tried on a PS4 yet.
- **Checked like the apps run it.** The browser tests now also run the app under the desktop and
  phone apps' security policy, and check phone layouts: nothing scrolls sideways, buttons are big
  enough to tap, and long German and Russian labels are not cut.
- **Open .pkg files with PS4Upload** (double-click or Open with): Install opens with the package's
  checks. Opening the app again brings back the open window, and ps4upload:// links open a screen
  (ps4upload://install?url=<a .pkg link> opens Install with it). Not tested on every system yet.
- **A PS4 at a new address.** When your PS4 stops answering because the router gave it another
  address, a banner offers to switch to the new one (it has to have been found once on Connection).
  Not tested on a PS4 yet.
- **Back on Android** closes an open dialog, menu or list before it changes the screen. Lists show
  placeholder rows while they load. Not tested on a phone yet.
- **Help is one screen** with FAQ, About and What's new as tabs. **Connection** has a Health Check
  tab (the problem checks, the network check and the speed test, moved from Hardware). **Volumes**
  lists the PS4's drives and ejects a USB drive, and **Console backup** is its own screen.
- **Screens keep their place.** The last few screens you used stay as you left them (what you typed,
  the tab, the scroll), and each PS4 goes back to the screen you last used with it.
- **Updates and dates.** Settings › Updates can offer a skipped version again; closing the
  "helper is out of date" prompt is remembered for that PS4 and helper version after a restart;
  dates and times follow the app's language instead of the computer's.
- **Engine not answering.** The red banner no longer shows while the app is still starting or
  after one slow answer, and the desktop app has a Restart engine button next to Check again.
- **The bell keeps its notifications** between starts: jobs that ended, a newer version, a PS4
  helper that doesn't match the app. Remove one, Clear all, or open See all; Settings ›
  Notifications sets how many days they are kept (30 unless you change it).
- **Messages in the corner** wait their turn: at most three show at once and none is lost; a
  failed job's message stays a little longer than a finished one's.
- **Rest mode, restart and turn off** no longer say "connection lost" when they worked: the PS4
  closes the connection as it goes.
- **Windows and messages like PS5Upload's.** Every window has a close button in its title bar,
  and What's new after an update lists every release since the version you last used, with View
  on GitHub and the full changelog.

- **nexHEN.** On a PS4 running nexHEN, Connection can have nexHEN start PS4Upload's helper at
  every boot, so you no longer send it. Cheats you add also go where nexHEN reads them, and
  nexHEN is in the payload catalog (its PS4 build).
- **Helper sent** and other success notes now go away by themselves after a moment.
- **Play.** The Remote Play screen is now called Play, in the sidebar, on phones and in TV mode.
- **Play settings in one place.** Picture, Sound and Controls are tabs of one Settings drawer:
  quality, picture size and colour, volume, microphone, controller and mouse, and the keys. The
  game gets no presses while it is open.
- **When a stream ends by itself**, Play says what ended it and has a Start again button.
- **On-screen controller.** On a phone or tablet with no controller connected, Play draws a
  controller over the picture (sticks, buttons, triggers, touch pad). Settings › Controls sets
  when it shows, its size and how see-through it is. The stream bar also has a PS button.
- **Choose your keys.** Settings › Controls lists what each keyboard key does on the controller,
  and Set key changes it. Reset to defaults puts the usual keys back.
- **Record a clip.** Record a clip on the stream bar records the picture and sound on this
  computer and saves them as a video file when you stop (at most 10 minutes per clip).

- **Saves on a USB drive.** Saves lists the saves on a USB drive plugged into the PS4 (the layout
  the PS4's own Copy to USB uses), restores one, and copies a game's saves onto the drive.
- **Remote Play microphone.** Turn on Microphone before Start, then Mic while you play to talk
  through the PS4 (voice chat).
- **Remove PS4Upload from a PS4.** Connection can delete PS4Upload's own files on the PS4 and stop
  the helper. Games, saves, GoldHEN and other payloads stay; so do the helper's pairing keys and,
  unless you tick the box, the PlayStation Network sign-in backup.
- **Saves to another PS4.** Copy a game's saves to another saved PS4; each user's saves go to the
  user there with the same account.

These changes were not tested on a PS4.

---

## 0.0.6

- **Upload from a browser.** In the web UI (Docker), Choose files and Choose a folder send what
  you pick to the app's engine first and then to the PS4, with progress. Before, you had to type a
  path on the engine's computer; that still works too.
- **More on Home, Files and Cleanup.** Home has a Power card to put the PS4 in rest mode. Files
  remembers recent folders, lets you pick a drive or recent folder when you copy or move, and
  shows an item's properties. Cleanup points at games that were never seen running.
- **Users.** Save every user and account ID to a text file, with how to give a new user an old
  account ID so its saves follow.
- **Newer helper.** Connection says when the PS4 runs a helper newer than this app.
- **Menu bar.** With closing to the menu bar on, hiding the app (Cmd+H) goes there too.
- **Notifications screen.** Everything the app told you, the messages on the PS4's screen, and
  the notification settings, in one place. The bell's See all opens it.
- **Bug Report.** Pick when the problem happened (the last 15 minutes up to the last 7 days); the
  report's logs cover from then until now.
- **Remote Play.** Start and the picture choice sit in one row above a stage that says Press
  Start; once paired, the setup checklist waits behind Set up. A volume slider and mute, a
  frame-rate count while you play, and picture tools: fit, fill or stretch, and brightness,
  contrast and colour. The mouse can aim: locked to the picture it moves the right stick, and its
  buttons are R2 and L2. Not tried on a PS4 yet.
- **Organize packages.** Rename files can also put each game's packages in its own folder
  (`CUSA33878 - Resident Evil 2`), and Undo puts everything back.
- **Install several packages from Files.** Pick .pkg files on the PS4 and Install puts them all
  on the install list.
- **Payload playlists.** Pick recent payloads in order and send them one after another, with a
  wait between (desktop app).
- **Audit log.** Logs › Audit log lists every change made through the app's engine: when, on which
  PS4, whether this app, an AI assistant, the install list or a schedule asked, and how it ended.
- **Restart and shut down.** Home's Power card can also restart the PS4 or shut it down, after
  asking. A restart ends the jailbreak. Not tried on a PS4 yet.
- **This computer beside the PS4.** Files can show this computer's folders next to the PS4's:
  pick files or folders and upload them into the PS4 folder that is open.
- **Collection as a table.** Games › Collection can show a table instead of covers: name, title
  ID, what is on the PS4, copies and size.
- **Slow uploads.** An upload running under 5 MB/s links to the network check in Hardware.
- **Folder sizes.** A folder's Properties in Files can measure how big it is on the PS4.
- **Uploads ask before replacing.** When something with the same name is already in the PS4
  folder, Files asks whether to replace it or leave it out.
- **Activity stats.** Activity & Logs › Tasks › Stats: what ended, done and failed, how much was
  uploaded, a 30-day chart, the fastest uploads, and the list as CSV.
- **Search results as CSV.** Export CSV saves what a search found: path, name, kind, size and
  when it changed.
- **More than one PS4.** A game's page can add its next packages to other saved PS4s too, each
  on its own install list.
- **Updates install when you quit.** On a computer, a new release now downloads in the
  background and installs as you quit PS4Upload (Settings › Updates can turn this off). Install
  and restart still works any time. This can only be tried for real with the release after this
  one.

These changes were not tested on a PS4.

---

## 0.0.5

- **A new look.** Back and Forward, a tab for each PS4 and search sit
  above every screen, with reload, notifications and a light/dark switch. The sidebar shows the
  PS4 you are using, folds its sections and can shrink to icons; a status line along the bottom
  says what is running. Text and controls are a little larger, and there are two new themes,
  Peach and OLED.
- **Screens rearranged.** Home greets you, starts with Remote Play and shows the PS4's status on
  the side. Files has a toolbar, drive buttons and a path bar. Games shows totals, filters and
  covers, and remembers what you played recently. Install has a drop area. Connection, Settings,
  About, Hardware, Payloads, Bug Report, Help, Thanks and Users have the new layout too.
- **Activity & Logs.** Transfers, Activity and Logs are one screen with tabs. Old links still
  open the right tab.
- **Quieter updates.** A new version shows as a row at the top of Settings, a dot and a
  notification, not a banner on every screen. Check for updates from the top bar, skip a
  version, and see what's new once after updating.
- **No accidental reloads.** In the desktop app, right-click Reload, Ctrl/Cmd+R and F5 no longer
  restart the window and hide running work.

These changes were not tested on a PS4.

---

## 0.0.4

- **Remote Play and captures.** The video and capture cards have smaller corners so the picture
  and capture details stay visible. Game and package artwork keeps its rectangular shape.
- **Connecting a PS4.** Setup explains that the ELF loader should be running on TCP port 9021
  before you send the helper.
- **Updates in Settings.** The sidebar shows the app version under its name. Check for a new
  version from the sidebar or More. The desktop app
  verifies the download before installing it and waits for your work to finish. Pre-releases are
  opt-in. Android can open its installer after downloading the update, iPhone links to the
  matching download, and the web UI shows how to update Docker.

These changes were not tested on a PS4.

---

## 0.0.3

- **A clearer layout.** Games has On PS4, Collection and Library tabs, plus package tools in
  Workshop. Files and captures make it easier to select several items and see transfer progress.
  Remote Play has Go live, Settings has search, and phones group secondary screens under More.
- **Safer save backups.** Backups use a new folder and refuse unsafe save names. Existing backups
  are kept if a new backup picks the same timestamp. Not tested on a PS4 yet.
- **A screen that breaks no longer takes the app with it.** If one screen hits a problem, a short
  message with Try again shows in its place and the sidebar and other screens keep working. A
  "Skip to main content" link is the first thing Tab reaches.
- **Safer engine on your computer.** A web page can no longer reach the engine by pointing its
  own name at your computer. The engine answers to its address, `localhost` and local names such
  as `nas.local`; behind a reverse proxy on your own domain, add that name with
  `PS4UPLOAD_ALLOW_HOST`. The app, the web UI by address, phones and Minion work as before.
- **Fixes.** A failed process stop now stays on screen. Dialogs keep the keyboard inside them.
  Switching PS4s no longer shows the old one's status for a moment. Remote Play has a Retry when
  it could not read its state. Save backups leave no empty file for a missing half, and a backup
  only goes back to its own game. Cleanup no longer offers an upload that is still running.
  Payload downloads keep each release in its own folder. Not tried on a PS4 yet.
- **Sign in to PlayStation Network offline, and a Remote Play setup list.** Users has a new card
  for the user using the PS4: it downloads the sign-in payload's newest PS4 build, shows its
  version, size and SHA-256, and refuses PS5 and old builds. Before anything is sent, the PS4
  saves every setting and file the sign-in changes, and your computer keeps a copy; Undo sign-in
  puts them back. Remote Play has a Set up list (also on Home) that ticks each step it can read
  from the PS4: helper, user, activated, signed in, Remote Play turned on (ticked by hand), paired.
  Not tried on a PS4 yet.
- **Rename a user, change their picture, delete a user.** Users can rename a PS4 user (the new
  name is checked after) and set their picture from an image on your computer: the app makes the
  same picture files the PS4 already keeps for that user, at the same sizes, and copies the old
  ones to your computer first, so Undo puts them back. Deleting a user removes them and their
  saves; it is off until you turn it on in Settings › Experimental, never touches the user in
  front or one signed in, and suggests a backup first. Adding a user is done on the PS4 (Switch
  User › New User). If the PS4 lacks one of these, the app says so and changes nothing. Not tried
  on a PS4 yet.
- **More archives, and leaving files out.** Uploading an archive now also takes tar files
  (`.tar`, `.tar.gz`, `.tar.xz`, `.tar.zst`, `.tar.bz2` and their short names) and `.zip` files
  packed with zstd. A "Leave out" list skips files you don't want on the PS4 (`.DS_Store`,
  `Thumbs.db` and the like by default; `!*.pkg` keeps only packages), and the check before you
  start says how many were left out. Links inside a tar are left out too. Retry now continues
  from what the PS4 already has for every kind of archive: a `.rar` starts again at the first
  file the PS4 is missing. Not tried on a PS4 yet.
- **Mac updates keep your folder access.** Mac releases can now be signed with PS4Upload's own
  certificate, the same one every time, so after an update macOS no longer asks again for the
  folders you allowed (it asks once more after the first update signed this way). macOS still
  shows its first-open warning, as before. Windows releases can be signed too when that is set up.
  Not tried on a signed release yet.
- **Back up a PS4 before a reset.** Users has Back up this PS4: every user's saves, the users and
  their account IDs, the PS4's settings, the home screen's lists and the users' system folders go
  to your computer, with RESTORE.md, a checklist for putting things back by hand. Nothing on the
  PS4 is changed, and nothing is written back by itself. Games has a check for installed games
  that the home screen no longer shows (after Rebuild Database); it only reports them. Not tried
  on a PS4 yet.
- **Users and offline activation.** A new Users screen lists the PS4's local users and can
  activate one offline: it gets an account ID (random, or one you type), which the PS4 needs for
  Remote Play without PSN. The app saves the old values on your computer first and Undo puts them
  back; a user that already has an account ID (maybe a PSN account's) is left alone unless you ask
  to replace it, and every change is read back. Renaming, adding or removing users is not offered.
  Not tried on a PS4 yet.
- **Unpack a .zip on the PS4.** In Files, a .zip already on the PS4 has Unpack: the PS4 unpacks it
  into a folder there itself, with progress and Stop. Every file name and the free space are
  checked before anything is written, a name that would land outside the folder refuses the
  whole archive, and each file is checked as it is written. Only .zip (not .7z or .rar, and not
  password-protected ones). Not tried on a PS4 yet.
- **Go live.** Stream what Remote Play shows straight to YouTube, Twitch, Kick, Facebook or a
  server of your own, from the new Go live screen: add a site with its stream key, tick it, press
  Go live. The PS4's picture is sent as it is; the first time, the app downloads a free helper
  (ffmpeg) to convert the sound. Stream keys stay encrypted on your computer and are never shown
  again. OBS can also show the stream: Go live gives the address for a Media Source. Not tried on a
  PS4 yet.
- **Remote Play: passcode, typing, controller setup.** When your PS4 user has a sign-in passcode,
  Remote Play now asks you for it and sends it to the PS4 (it is not saved) instead of giving up.
  When a game or the PS4 opens its on-screen keyboard, a text box shows over the picture: type,
  then Enter to keep it. Controller setup lets you set the sticks' dead zone, choose what each
  controller button sends, and use the mouse or trackpad on the picture as the touch pad. Save
  picture keeps the stream's picture as a PNG, picture in picture shows it over other apps where
  your system allows it, and the pairing screen lists your recent pairing tries. Not tried on a PS4
  yet.
- **Remote Play for assistants and scripts.** An AI assistant connected over MCP can see what
  streams, start a stream when you ask for one, look at the picture, press controller buttons (on
  top of yours, never in their place), wait for the picture to change, and type into the PS4's
  keyboard. Stopping a stream asks you first. Not tried on a PS4 yet.
- **TV mode.** A simple screen for a TV, a remote or a controller: your PS4 as one big card with
  a big Remote Play button, then Install, Games, Files and Settings. The arrow keys (or a remote's
  D-pad) move between buttons with a thick focus ring, Enter presses, Esc goes back. Turn it on in
  Settings › This app › TV mode; "Full app" is one button away, and a bar there brings you back.
  Not tried on a TV yet.
- **Collection: every game you have, in one place.** A new screen shows each PS4 game from your
  folders on this computer, your network sources (Network sources › Add folder to Collection) and
  your PS4 as one card, with its updates and add-ons together, its picture (from the package or the
  PS4, or looked up online once if you leave that on), and what the PS4 has of it: up to date, an
  update to install, not installed, or only on the PS4. A game's page lists every copy and what to
  do next: install the newest of what you have in one click (the game first, then its update and
  add-ons), make one package of a game and its update, rename the files, or see a package's details.
  Extra copies (the same package twice, or an older version of one you have newer) on this computer
  can be found and moved to the trash, and the whole list saved as CSV or JSON. It starts from the
  Library's folders. Not tried on a PS4 yet.
- **NFS network sources.** Network sources can now be an NFS export on a NAS or a Linux server
  (NFSv3; give the export and, if needed, a user and group ID like 1000:1000). Browse it, install
  from it and scan it in Library like the other kinds. Not tried on a PS4 yet.
- **Rename packages on a network source.** Library's Rename now also gives package files on a NAS
  or server readable names, with the same patterns and preview. It only works on a source where
  you turned on Allow renaming (off by default), and a file already there is never replaced. Not
  tried on a real NAS yet.
- **Find PS4s from an iPhone or iPad.** Find PS4s now also asks every address of your own home
  network one by one, at a gentle pace, besides the usual network-wide call. iPhones and iPads
  block that network-wide call for apps, so before this a PS4 was never found there; some Wi-Fi
  routers block it too. The first time, your iPhone asks to allow Local Network access; if it was
  turned off, the app says where to turn it on. You can still add a PS4 by its IP address. Not
  tried on an iPhone with a PS4 yet.
- **System notifications.** When an upload, download, install or send finishes or fails while the
  app is in the background, your computer or phone shows a notification. In front, the in-app
  message is enough, so you are not told twice. Settings › This app › Notifications turns it off;
  your computer or phone may ask once to allow notifications. On a phone the app has to be still
  running in the background for it to show.
- **Fan.** Hardware has a Fan card: choose the temperature at which the PS4's fan speeds up, from
  60 °C to 79 °C (the PS4's own setting), or go back to the PS4's own. A lower number makes the fan
  louder and the PS4 cooler; the PS4 still protects itself from overheating. The PS4 forgets the
  setting when it loses power, so the app sets it again whenever the helper starts. Not tried on a
  PS4 yet.
- **The PS4's kernel log and clock.** Logs has a PS4 kernel tab with the newest lines of the PS4
  system's own log, and a bug report now includes them. Hardware's health list checks the PS4's
  clock against your computer's and, when it is off by more than two minutes, says how to set it
  on the PS4 (the app does not change the PS4's clock). Not tried on a PS4 yet.
- **Find a setting in the registry.** Hardware can read the PS4's settings from its registry, and
  after you change one setting on the PS4, show which keys changed. It only reads: nothing on the
  PS4 is changed, and passwords, account IDs and keys show only as a short code. The same reads,
  snapshots and comparisons are in the API and for AI assistants. Not tried on a PS4 yet.
- **Stop an install, eject a USB drive.** An install the PS4 has accepted has Stop install on the
  Install screen: the PS4 stops it and takes it off its download list (what it installed so far
  is not kept). Hardware has Eject on each USB drive, so you can pull it out safely; a drive the
  PS4 still uses is left alone. Not tried on a PS4 yet.
- **Copy, move and permissions in Files.** Each file and folder has More: copy it or move it to a
  new path on the PS4 (the PS4 does it itself, with progress and Stop; a move to another drive
  deletes each file from the first drive only once its copy is safe), or set its permissions
  (like 755). New text file writes a small text file in the folder you are in. Save data and the
  helper's own folder are left alone. Not tried on a PS4 yet.
- **Messages on the PS4's screen.** Logs has a Messages on the PS4 tab: send a short message that
  the PS4 shows in its corner, and see the notifications the helper showed since it started
  (pairing codes, finished installs), with Clear. When an install the PS4 accepted finishes or
  fails, the PS4 now says so on its screen. Not tried on a PS4 yet.
- **Processes.** A new screen lists what runs on the PS4: games, apps, payloads and, when you ask,
  the PS4's own services, with their memory. You can stop a game, an app or a homebrew payload
  after confirming; the PS4's own processes and the helper can't be stopped. The same screen
  checks which of the ports that matter for homebrew and this app are in use (nothing is connected
  to or sent). Not tried on a PS4 yet.
- **PS4Upload Minion: the app in the PS4's own browser.** Turn on Settings › Minion and type the
  address it shows into the PS4's Internet Browser: a page made for the controller to install
  packages from your network servers, Library and Collection folders or a link (with the usual
  checks first, onto the same queue the app shows, with pause, start again, move and remove), see
  your Collection with Install next for what the PS4 is missing, see the PS4's drives, temperatures
  and what is running, uninstall games, add cheats from your repositories, send downloaded
  payloads, back up and put back saves, put the PS4 in rest mode or restart it, set the fan, eject
  a USB drive and stop an install the PS4 accepted. It is off by default, only the PS4 you pick may
  open it, and only these pages; anything that removes or replaces something asks first. What you
  do there shows in the app's Activity. It speaks the app's 21 languages and works with the Docker
  image on a NAS. Not tried on a PS4 yet.
- **Upload an archive, extracted on the way.** In Files, pick a `.zip`, `.7z` or `.rar` (for a
  multi-part `.rar`, its first part) and its files land already unpacked in the folder you are in,
  with the archive's own folders. It is unpacked on your computer while it uploads, so the archive
  itself never goes to the PS4. Before it starts you see how many files and how much space they
  need, and whether that fits. A `.rar` with a password asks for it. An archive with a file that
  would land outside the folder is refused before anything is sent. Progress, Stop and Retry (it
  goes on from what the PS4 already has) work as for any upload. `.rar` works in the desktop app
  and the Docker image, not on phones; password-protected `.zip` and `.7z` are not supported. Not
  tried on a PS4 yet.
- **Make packages.** A new screen, also reached from Library, makes a PS4 package your PS4's
  installer takes: from a game folder (a dumped game), from a PS4 fake package, or from a game and
  its update together, so one package installs the game already at the update's version. It
  checks the two go together, says what the update replaces and adds, checks there is room, and
  runs in the background with progress and Stop (it shows in Activity). The finished package is
  read back in full before it gets its name, and a file already there is never replaced. Only
  fake packages can be read, and the package is not compressed, so it can be bigger than the one
  it came from. Not tried on a PS4 yet.
- **More settings.** Settings has two tabs, This app and This PS4. New: make everything in the app
  bigger or smaller, pin the screens you use most to the top of the sidebar and hide the ones you
  don't need, keep the app running in the tray (the menu bar on a Mac) when its window is closed,
  save your settings and saved PS4s to a file and restore them, and turn off the "Updated to"
  note Home shows after an update. On This PS4 you can have the app put the PS4 in rest mode once
  its uploads and installs have finished. Rest mode after the jobs and the tray are not tested on
  a PS4 or on every system yet.
- **Command palette and keyboard shortcuts.** Press Ctrl+K (⌘K on a Mac), or the search button at
  the top of the sidebar, and type to open any screen, switch to another saved PS4, send the
  helper, switch between light and dark, or pin a screen. Press ? to see every shortcut.
- **Accessibility settings.** Less or no motion, high contrast, solid colours instead of frosted
  glass, an easier-to-read font (Atkinson Hyperlegible or OpenDyslexic when one is installed on
  the computer; none comes with the app), and a screen reader is told when an upload, install or
  other job finishes or fails, even with the job messages turned off.
- **Set up a PS4, step by step.** With no PS4 added yet the app opens on a short setup: confirm
  the jailbreak and GoldHEN, pick the payload loader (9021, the ELF loader, or 9090, GoldHEN's
  own), add the PS4, send the helper once and wait until it answers. Connection links to it any
  time. Sending the helper now uses the loader port saved for that PS4 (on Payloads or in the
  setup) everywhere in the app. Not tested on a PS4 yet.
- **Experimental: launch and close games.** Settings › Experimental has a switch, off by default,
  that shows Launch and Close on Games, each asking first. A launch once crashed the PS4's home
  screen, and then the PS4 has to be restarted by hand: turn it on only if you accept that. The
  AI assistant tools `games_launch` and `games_stop` work only while it is on, and an assistant
  can't turn it on. Not tested on a PS4 since that crash.
- **Payload catalog, sources and updates.** Payloads lists known PS4 payloads with links to their
  projects. Add one (or any GitHub or Gitea repository) as a source to download its newest
  release's PS4 file and send it, check all of them for updates in one click, and go back to the
  version before if a new one misbehaves. Nothing is downloaded until you ask. Not tried on a PS4
  yet.
- **Find cheats online.** On Cheats, "Look for my games" lists the cheat files the community
  repositories (GoldHEN's cheat repository and the HEN cheats collection) have for the games on
  your PS4, the ones for your installed version first, and a search finds others by title ID or
  name. Add puts one where GoldHEN reads it. Not tried on a PS4 yet.
- **Install from a link.** Paste an http or https link to a .pkg on the Install screen: the PS4
  downloads it straight from there. The usual checks before an install (space, firmware, already
  installed) still run, reading only the package's size and first bytes. Not tried on a PS4 yet.
- **Network sources.** Save your NAS or another computer (SMB, FTP, FTPS, SFTP or WebDAV) with
  Test, and browse it in the app. A package on it installs on the PS4 straight from the source
  (Stream & install reads it as the PS4 asks, nothing is copied first), Library can scan a folder
  on it like one on this computer, and any file or folder on it can be sent to the PS4 (copied
  here first, then uploaded). Passwords are stored encrypted on this computer and never shown or
  logged. Not tried on a PS4 yet.
- **Network check and speed test.** On Hardware, find out why uploads are slow: the app looks at
  how this computer reaches the PS4 (cable, Wi-Fi, a VPN; a cable's speed) and how fast the PS4
  answers, then measures the real speed both ways with a test file (it goes in /data/ps4upload on
  the PS4 and is removed afterwards). It ends with plain advice, like using a cable or turning a
  VPN off. Not tried on a PS4 yet.
- **Scheduled tasks.** In Settings, have the engine do something at a time of day: back up a
  PS4's changed saves, look for leftovers to clean up (nothing is deleted), put a PS4 in rest
  mode (only when nothing is uploading or installing), or remind you of something. Every day,
  on chosen days, or once. They run with no window open while the engine runs; a time missed
  while it was off is shown, not run late. Each run shows in Activity. Not tried on a PS4 yet.
- **Automatic save backups.** On Saves, turn on automatic backups for a PS4: the engine copies
  the saves that changed to your computer every hour (or 15 minutes, 6 hours, a day) and when the
  PS4 comes back on, with no window open needed, and keeps the last few versions of each game
  (you choose how many and where). Versions shows a game's backups, newest first, and puts one
  back. Saves of a game that is open wait for the next time. As before, a PS4 save backup goes
  back only to the same PS4 and user. Not tried on a PS4 yet.
- **One queue, kept by the engine.** Installs now wait in the engine's own queue for each PS4
  instead of in the app window: the list stays after you restart the app or the engine, and the
  desktop app, the web UI and an AI assistant all see and change the same one. Installs from a
  link or a network source and archive uploads (for an AI assistant) queue the same way, and
  "rest mode after the jobs finish" waits for the queue to be empty. Transfers shows
  what waits on each PS4, with Move up, Pause, Resume and Remove; the queue waits while the
  PS4's helper is not answering instead of failing everything. What the queue runs shows in
  Activity with the same messages and system notifications as a job started in the app. AI
  assistants get `queue_*` tools for it. Not tried on a PS4 yet.
- **Upload controls.** On Transfers, pause an upload and resume it later from where it stopped,
  or press Send now to run a waiting upload next: the one running pauses for it and goes on by
  itself afterwards. Set a speed limit for uploads (MB/s) so the rest of your network stays
  usable. An upload that stops moving for a minute says so, with what to check. Not tried on a
  PS4 yet.
- **Home.** Once a PS4 is added the app opens on Home: the PS4's name, model and firmware, whether
  the helper runs (with Send or Update right there), free space on each drive, temperatures,
  whether a game is open, what is running now, your last few Activity entries, and one-click ways
  to Upload, Install, Games, Saves and Payloads. On a phone, Home takes Connection's place in the
  bottom bar. Not tried on a PS4 yet.
- **Search.** Find files and folders on the PS4 by name (or a pattern like `*.pkg`) under a folder
  you pick, then open the result's folder in Files or download it. The search can be stopped, ends
  after a minute or 500 results, and leaves out the PS4's system folders. It also finds an
  installed game by its title or ID. Not tried on a PS4 yet.
- **Hardware.** The PS4's CPU and SoC temperature now and as a graph of the last five minutes
  while the screen is open, free space on each drive, and a health check: is the helper running,
  does its version match the app, is there enough free space, is GoldHEN's folder there, and is a
  loader port saved. Each problem says how to fix it, with a link. Not tried on a PS4 yet.
- **Cleanup.** Looks through the PS4's data folder for leftovers you can remove: package files
  (not needed once installed), unfinished uploads and empty folders, with their sizes. Pick what
  goes and confirm. Installed games, updates, add-ons, save data, system files and the helper's
  own folder are never offered or deleted. Not tried on a PS4 yet.
- **Disk usage.** Pick the PS4's storage, its data folder or a USB drive and see which folders
  take the space, largest first, and go into any of them. It runs in the background with Stop,
  leaves system folders out and never follows links. Not tried on a PS4 yet.
- **Screenshots & clips.** See the screenshots and video clips on the PS4 and on its USB drives,
  sorted by game, with small pictures of the screenshots. Download one or many to your computer
  or phone, and delete copies on a USB drive (the PS4's own copies are deleted in its Capture
  Gallery). Not tried on a PS4 yet.
- **Payloads.** Send a .elf or .bin file from your computer to the PS4's loader (port 9021, 9090
  or another one, saved for each PS4). The files you send stay in a list, so after each PS4
  start you can send them again in one click. Not tested on a PS4 yet.
- **FAQ in the app**, in every language, with a search.
- **What's new** has its own screen and says when a newer version is out on GitHub, with a link to
  its release page.
- **More downloads.** Windows on ARM PCs (`win-arm64` installer and no-install `.zip`), a Linux
  `.rpm` (Fedora, Bazzite) and a Linux no-install `.zip` whose `PS4Upload.sh` starts the app
  without FUSE and fixes a window that opens white. Not tried on those systems yet.
- **Updates from inside the app** on Mac, Windows and Linux: What's new › Install the update
  downloads the new version, checks that PS4Upload signed it, installs it and restarts the app.
  It offers only releases marked as the latest. Phones still update from the release page. Not
  tried end to end yet: the first release with it is the first one it can update to.
- **Docker and a web UI.** Run PS4Upload on a Linux server and use it from a browser on your
  network: two images for amd64 and arm64, `ghcr.io/phantomptr/ps4upload-engine-webui` (with the
  web UI) and `ghcr.io/phantomptr/ps4upload-engine` (the engine alone), and a ready
  `engine/compose.yaml`. Only the computers you list may use it. See "Docker / web UI" in the
  README. Not tested with a PS4 yet.
- **Android and iPhone apps.** Each release can carry an Android app (`.apk`) and an iPhone app
  (`.ipa`, sideloaded with AltStore or SideStore). They do their work on the phone itself, no
  computer needed. Not tested on a phone with a PS4 yet.
- **Activity.** A history of your uploads, downloads, installs, helper and payload sends,
  uninstalls and save backups and restores: how each ended, its size, when, and on which PS4,
  with filters and Clear. The last 100 stay on the device after a restart. Jobs running now show
  under the sidebar (on a phone, as a pill above the bottom bar), with Stop for uploads and
  downloads. Not tested on a PS4 yet.
- **Messages when a job ends.** A short message in the app when an upload, download, install or
  helper or payload send finishes or fails, with a link to Activity. Turn them off in Settings.
- **Light theme and a start folder.** Settings has a theme (dark, light, or the same as your
  device) and a start folder on the PS4: Files opens there, so uploads go there unless you open
  another folder.
- **Errors in plain words.** When something fails, every screen now says what happened and what to
  do next (for example "The helper isn't running on this PS4. Send it from the Connection
  screen."), with the PS4's code on a details line below. Install errors you are likely to meet
  are named: already installed, not enough space, the game missing for an update or add-on, and a
  damaged package. Not tested on a PS4 yet.
- **Files from the phone's file picker** now work in the phone apps for uploads, .pkg installs,
  cheats and payloads. The app copies each picked file into itself first (so the phone needs that
  much free space) and removes the copy when the job is over. Not tested on a phone with a PS4 yet.
- **Use PS4Upload from an AI assistant.** The engine has an MCP server built in
  (`http://127.0.0.1:19123/mcp`), so Claude, Cursor, Codex, Gemini CLI and other MCP clients can
  list and move files, upload, install packages, back up saves and more on your PS4. Tools that
  can lose something are marked so the assistant asks you first, and a switch lets assistants only
  look. **MCP & API** in the sidebar has the setup commands, the tool list and every route of the
  engine's API, which is now also described at `/api/openapi.json`. See "Use with an AI assistant
  (MCP)" in the README. Not tested with an assistant on a PS4 yet.
- **Remote Play (in progress).** A Remote Play screen: pair once with the number from the PS4's
  Add Device screen, then play the PS4 in the app with its picture and sound, using a controller
  connected to the computer or the keyboard, in a window or full screen (720p, or 1080p on a PS4
  Pro). Wake a PS4 in rest mode from the app. Not tried on a PS4 yet.
- **Package details.** Details on a package in Library or Install shows what it is before you
  install it: its icon, title, Title ID, content ID, version, type (game, update, add-on), size
  and the firmware it needs. It warns when your PS4's firmware is older than that, and when an
  update or add-on's game isn't installed on the PS4. Library also shows a game's icon from its
  package. Not tested on a PS4 yet.
- **Rename package files.** Rename files in Library gives the packages shown readable file names
  made from what each package says, like `Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg`. Pick
  one of a few patterns or type your own, check the preview, untick any you want to keep, then
  rename. Only the file name changes; a file already there is never replaced, and packages in the
  install list keep their names until they're installed.
- **Checks before installing.** Packages you add in Install or Library are first checked against
  the PS4: enough free space for the whole list, firmware new enough, not already installed in
  this or a newer version, and the game there for an update or add-on. When something isn't
  right you see what and can add them all anyway, only the ones without problems, or none. Not
  tested on a PS4 yet.

## 0.0.2

Tested on a PS4 Pro with firmware 9.00 (GoldHEN, the ELF loader on port 9021). Other models and
firmware are not tested yet.

- **Uploads to the PS4.** Files and folders, with resume after a stop and a check that every byte
  arrived (about 35–40 MB/s on a wired PS4 Pro).
- **Files.** Browse the PS4, make, rename and delete folders, download files.
- **Install.** Pick or drop .pkg files: the PS4 downloads each one straight from your computer
  and installs it (a 5 GB game took about a minute and a half), one after another. A .pkg already
  on the PS4 can be installed from Files. "Already installed" offers to uninstall and install again.
- **Games.** Everything installed, with icons, versions, sizes and add-ons; uninstall a game (save
  data stays). Starting games from the app is not available yet.
- **Connection.** Finds PS4s on your network, sends the helper and updates it, and shows each
  PS4's model, firmware and free space (internal and USB drives). First steps for a new user.
- **Logs and bug reports.** A Logs screen with the app's and the PS4 helper's logs. A bug report
  includes the PS4's logs, read over FTP when the helper does not answer.
- **About.** Versions, links and what's new.
- **Saves and temperatures.** A Saves screen lists the games with save data and backs up one game
  or all of them to a folder on your computer, copied as they are (they go back to the same PS4
  and user). Connection and About show the PS4's CPU and SoC temperatures.
  Tested on a PS4 Pro.
- **Cheats.** A Cheats screen shows which of your games have GoldHEN cheat or patch files, and
  whether a cheat is for the version you have installed. Pick or drop .json, .shn, .mc4 or .xml
  files to add them; a name GoldHEN would not read is explained. GoldHEN turns them on from its
  own in-game menu. Tested on a PS4 Pro.
- **Restore saves** from a backup: a copy of the PS4's saves is kept first, so a restore can be
  undone. Tested on a PS4 Pro.
- **Library.** Choose folders of .pkg files on your computer and see them by game, with what each
  one is (game, update, add-on), its version and whether the PS4 has it, has an older version, or
  is missing its game. Install one package, every newer update, or everything not on the PS4. Tested on a PS4 Pro.
- **Thanks screen and ways to support the project.**

## 0.0.1

Tagged but never published: its build failed. Everything planned for it is in 0.0.2.
