# Security Policy

## Supported versions

Only the **latest release** gets fixes. Please check the problem on the newest
[release](https://github.com/phantomptr/ps4upload/releases) before reporting.

## Report a security problem

**Please don't write about it in public first:** no issue, no Discord message with details, no video. Others
could use it before there is a fix.

**With a GitHub account (best):**

1. Open **[Report a vulnerability](https://github.com/phantomptr/ps4upload/security/advisories/new)**. Or in the
   repository: **Security** tab › **Report a vulnerability**.
2. Give it a short title, for example "The app sends X to Y".
3. In the description, write:
   - **What happens**, and what someone could do with it.
   - **How to see it**, step by step.
   - **Your versions:** PS4Upload, your system (Windows, macOS, Linux, Android, iPhone, Docker) and, if it
     matters, the PS4's firmware.
   - What you tested, and what you only suspect.
4. Leave the fields you don't know empty and send it. Only you and the maintainer can see it.

Please use made-up addresses and keys in examples, and never test on someone else's console without their yes.

**Without a GitHub account:** write in **#ps4upload-bugs** on the
[UndefinedLab Discord](https://discord.gg/fzK3xddtrM) only that you have a security problem to report,
**without any details**. You then get a private way to send it.

**What happens next:** you get an answer in the report, within 7 days. We check it, fix it with priority, and
tell you when the update is out. Then the report is published, with your name if you want that. Please give us
90 days, or until the fix is out if that is sooner, before you talk about it in public. This is a free project
run in spare time, so there is no paid bounty.

### Is it a security problem?

| Report it privately | A normal [issue](https://github.com/phantomptr/ps4upload/issues/new/choose) is right |
|---|---|
| Someone can see, change or use something they shouldn't | Something doesn't work, crashes or looks wrong |
| Keys, passwords, account IDs or private data end up in the wrong place | Your antivirus or macOS warns about the app ([what to do](https://ps4upload.phantomptr.com/faq/)) |
| A way past a code, an invite or the check of who may connect | A question or an idea |

Not sure? Report it privately. That is never wrong.

## Scope

PS4Upload talks to a jailbroken PS4 on your home network.

**The helper on the PS4.** AVA1 (port 9130) encrypts and authenticates every byte (a Noise XX
handshake). The computer that sent the helper is trusted through a key built into the helper it
sent. Any other device must pair with a code the PS4 shows as a notification, and pairing opens
by itself for 5 minutes only while nothing is paired yet. Ways past the handshake or the
pairing, or bugs in the helper's message handling, are in scope.

**The engine.** The engine has no password, so only the computer (or phone) it runs on and the
addresses in `PS4UPLOAD_ALLOW_IP` may use it, and requests from other websites are refused. It
listens on the network (port 19310; UDP 19262 says where it is), because friends and PS4Upload
Play on a console reach it there. Any other device reaches only: the guest page and its socket
(`/join`), the phone controller's (`/pad`), a share's (`/share`), PS4Upload Play's socket
(`/api/play/app`), a room's preview, signalling, connection test and bridge, the supporters list,
and icons. Each checks an invite, a key or a pairing, or waits for you to allow it, before it
gives anything. `PS4UPLOAD_BIND=127.0.0.1` keeps the engine to this computer. Every request must
name the engine by an address, `localhost`, a local-only name (`nas.local`) or a name in
`PS4UPLOAD_ALLOW_HOST`, so a page that points its own name at the engine is refused too. The package
server for Stream & install (port 19311) is on the network so the PS4 can download from it; it
answers only for packages you started installing, each at its own random address. A way past
those checks is in scope. Anyone they let through can use all of the engine.

Most in scope:

- the desktop, phone and web apps and the engine,
- the PS4 helper's network handlers,
- the release pipeline and what it bundles.

Out of scope: what the defaults above already allow on your own network, physical access to an
unlocked computer, and the security of the jailbreak and loader the helper runs on.

## Not a security problem?

Legal questions, copyright or takedown requests: write to phantomptr@gmail.com or open an
[issue](https://github.com/phantomptr/ps4upload/issues) (keep private details out of public
issues). See [DISCLAIMER.md](DISCLAIMER.md).
