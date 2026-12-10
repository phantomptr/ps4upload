# Security Policy

## Supported versions

Only the **latest release** gets fixes. Please check the problem on the newest
[release](https://github.com/phantomptr/ps4upload/releases) before reporting.

## Reporting a vulnerability

**Please do not open a public issue for a security problem.**

Report it privately with GitHub's
**[Report a vulnerability](https://github.com/phantomptr/ps4upload/security/advisories/new)**
button (Security tab › Report a vulnerability). Only you and the maintainer can see it.

If you can't use that, ask the maintainer for a private channel on the
[UndefinedLab Discord](https://discord.gg/fzK3xddtrM). Don't post details in public.

Please include:

- what the problem is and what an attacker could do with it,
- how to reproduce it (steps or a proof of concept),
- the version and the system (Windows, macOS, Linux, Android, iPhone, Docker).

**What happens next.** You get an answer within 7 days. This is a free project kept by one
person, so a fix takes as long as it takes, but security reports come first. A fix goes out in
the next release, its notes say what was fixed, and you are credited if you want to be. Please
give us 90 days, or until the fix is released if that is sooner, before you talk about it in
public.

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
