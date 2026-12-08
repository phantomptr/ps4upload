# UnRAR linking exception (and required notice)

ps4upload is licensed under **GPL-3.0-or-later** (see `../LICENSE`). Its `.rar`
support is built on the **UnRAR** source code, compiled (via the `unrar` /
`unrar_sys` crates) into one program of its own, **`ps4upload-unrar`**
(`engine/crates/ps4upload-unrar`). UnRAR is **only used to *extract* RAR
archives** — ps4upload does not, and the UnRAR code here may not, be used to
compress RAR or build a RAR-compatible archiver.

`ps4upload-unrar` contains **only code the ps4upload project holds the
copyright to, plus UnRAR** (and the permissively licensed Rust crates it needs:
`unrar`, `serde`, `serde_json`). It is a separate executable: the engine
(`ps4upload-engine`, which the desktop app and the Docker images also carry)
does **not** link UnRAR; it starts `ps4upload-unrar` and exchanges requests and
decoded bytes with it over pipes. The engine may contain third-party GPL/AGPL
code whose authors grant no UnRAR exception, which is why UnRAR must stay out of
that binary. The desktop app and the release/Docker packages ship
`ps4upload-unrar` next to the engine.

UnRAR's own license is reproduced verbatim in `UnRAR-license.txt`. It is
compatible with permissive use but adds a field-of-use restriction that the GPL
would otherwise forbid combining with GPL code (GPLv3 §7). To resolve that, the
copyright holder grants the following additional permission. It covers the
code the ps4upload project holds the copyright to, which is all the GPL code in
`ps4upload-unrar`.

## Additional permission under GNU GPL version 3 section 7

> As a special exception, the copyright holders of ps4upload give you
> permission to combine ps4upload with the UnRAR source code (and the
> `unrar` / `unrar_sys` Rust crates that bundle it), and to convey the
> resulting work. You may extend this exception to your version of
> ps4upload, but you are not obligated to do so. If you do not wish to do
> so, delete this exception statement from your version.

## Required UnRAR notice (UnRAR license, paragraph 2)

Reproduced as required, verbatim:

> UnRAR source code may be used in any software to handle RAR archives without
> limitations free of charge, but cannot be used to develop RAR (WinRAR)
> compatible archiver and to re-create RAR compression algorithm, which is
> proprietary. Distribution of modified UnRAR source code in separate form or
> as a part of other software is permitted, provided that full text of this
> paragraph, starting from "UnRAR source code" words, is included in license,
> or in documentation if license is not available, and in source code comments
> of resulting package.

## Scope notes

- **Keep `ps4upload-unrar` that way.** It must not depend on `ps4upload-core`
  or any other ps4upload crate, nor on any crate that carries third-party
  GPL/AGPL code, and no binary that does (the engine, the desktop and phone
  app) may link the `unrar` crate. CI checks the engine and the app with
  `cargo tree` (no `unrar` in either, and no ps4upload crate under
  `ps4upload-unrar`).
- RAR is **desktop and Docker only**: there is no `ps4upload-unrar` for Android
  or iPhone (a phone app cannot start a second program), so the phone apps
  contain no UnRAR code and are unaffected by this exception. Without the
  helper (for example a standalone engine copied without it) RAR archives
  cannot be opened.
- The PS4 helper (`payload/`, built with the PS4 Payload SDK) is a **separate
  binary** from the engine and does not link with UnRAR — it is mere
  aggregation, not a combined work.
