# RAR test fixtures

Small `.rar` archives for the RAR tests (`src/rar_source.rs`, and the `ps4upload-unrar`
program's own tests). Copied from the `unrar` crate's test `data/` (its wrapper is MIT OR
Apache-2.0, see `third_party/unrar/`); they hold that crate's source file listing, not
PS4Upload content.

- `crypted.rar`: content-encrypted (names listable without a password); password `unrar`.
  First entry `.gitignore` = `target\nCargo.lock\n`.
- `comment-hpw-password.rar`: header-encrypted (names need the password); password
  `password`.
- `archive.part1.rar`: the first part of a multi-part set (the other parts are not here, so
  it stands for a set with a missing part).
