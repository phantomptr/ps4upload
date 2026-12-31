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
- `pw-rar5-data.rar`, `pw-rar5-headers.rar`, `pw-rar5-multi.part1..3.rar`: made with RAR 7 for these
  tests, content- or header-encrypted; password `pässwörd RAR5` (outside ASCII on purpose).
  `sub/deep/c.txt` = `deep ` 3000 times. `pw-rar4-headers.rar`: RAR 4, encrypted names; opened only with
  a wrong password here.
- `large-dictionary.rar`: 60 crafted bytes, one entry that asks for a dictionary over 4 GB.
- `pw-rar4-data.rar`: RAR 4 with only its data encrypted; password `this is a long RAR 4 password, 46
  characters!!` (on one line). `rar5.rar`: the same files with no password.
