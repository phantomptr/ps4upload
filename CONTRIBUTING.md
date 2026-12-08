# Contributing to PS4Upload

Contributions come in through the usual **fork + pull request** flow.

PS4Upload focuses on bug fixes and on improvements that help many users. For a larger change,
open an issue first so we can agree it fits before you spend time on it.

1. Fork the repo and branch off `main`.
2. Keep the change focused: one logical change per pull request.
3. Run the checks below until they pass.
4. Open a pull request against `phantomptr/ps4upload:main`.

## Dev setup

```bash
scripts/install-ps4-sdk.sh   # prints PS4_PAYLOAD_SDK / LLVM_CONFIG to export
make setup                   # npm ci for the client, fetch the engine's crates
make build                   # helper ELF + engine + client UI
make run-client              # the desktop dev app
```

## Checks

```bash
make test        # engine fmt/clippy/tests + client typecheck/lint/tests
make payload     # needs PS4_PAYLOAD_SDK
```

Anything that talks to a real PS4 can't be checked in CI: say in the pull request how you tested
it on hardware. Strings the user sees go in `client/src/i18n/locales/en.ts` and every other
locale file. Questions: [#ps4upload-chat](https://discord.com/channels/1464735724434624524/1579734397119238214) on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM), or a
GitHub issue.

By contributing, you agree your work is licensed under the [GPLv3](LICENSE).
