# Contributing to PS4Upload

Contributions come in through the usual **fork + pull request** flow: the repository doesn't
grant direct push access, so everyone proposes changes the same way.

## What gets worked on

PS4Upload focuses on bug fixes and on improvements that help many users. Requests and pull
requests that only fit one setup, one game or a rare workflow may be declined, even when they're
good ideas, so that time goes where it helps the most people. For a larger change, open an issue
first so we can agree it fits before you spend time on it.

## How to contribute

1. Fork the repo and branch off `main`.
2. Keep the change focused: one logical change per pull request.
3. Run the checks below until they pass.
4. Open a pull request against `phantomptr/ps4upload:main` and fill in the template.

Every pull request is gated by CI (the **`PR gate`** check) and reviewed by the code owner before
it can merge. Pull requests are squash-merged, so your branch becomes one commit on `main`.
Reviewers go by [.github/CODE_REVIEW_CHECKLIST.md](.github/CODE_REVIEW_CHECKLIST.md).

## Dev setup

```bash
scripts/install-ps4-sdk.sh   # prints PS4_PAYLOAD_SDK / LLVM_CONFIG to export
make setup                   # submodules, npm ci for the client, fetch the engine's crates
make                         # helper ELF + engine + client UI
make run-client              # the desktop dev app
```

`make help` lists every target. [TESTING.md](TESTING.md) has the toolchain and the tests in
detail.

## Checks

CI runs the same checks (nothing in CI runs on a PS4); running the part you changed first saves a
round trip.

```bash
make test            # engine fmt/clippy/tests + client typecheck/lint/tests
make test-scripts    # the scripts' tests (node --test)
make payload         # the helper builds (needs PS4_PAYLOAD_SDK)
make preflight       # the helper's imports checked against the SDK
make test-hub        # the Play Together hub (engine/crates/ps4upload-hub)
make stress-new-tests  # each test you added or changed, 20 runs (CI does the same)
make release-check   # the quick checks with one summary
make security        # cargo audit, cargo deny, npm audit, pinned actions, gitleaks
```

## Guidelines

- Match the surrounding code's style, naming and comment density.
- Keep pull requests small; unrelated cleanups belong in their own.
- Anything that talks to a real PS4 can't be checked in CI: say in the pull request how you tested
  it on hardware, or that you didn't.
- Strings the user sees go in `client/src/i18n/locales/en.ts` and every other locale file
  (`node scripts/i18n-coverage.mjs` checks them). Plain user language.
- A new or changed engine route changes the API's description: run
  `cd engine && cargo run -p ps4upload-apidoc` and commit `api/openapi.json` (the engine's tests
  fail otherwise), and describe it in [API.md](API.md).
- After editing the AVA1 app schema (`protocol/ps4upload-ava1/app.toml`), run
  `make ava1-app-gen`. A change to the protocol itself goes to
  [github.com/phantomptr/ava1](https://github.com/phantomptr/ava1) first; then the
  `third_party/ava1` submodule and the `ava1` version in `engine/Cargo.toml` move to that release
  together.
- The engine API has no password and listens on 127.0.0.1 by default: keep it that way, and keep
  PS4Upload's ports (engine 19123, package server 19124, helper 9130 and 9131).
- By contributing, you agree your work is licensed under the [GPLv3](LICENSE).

## More docs

- [API.md](API.md): the engine's HTTP API
- [MCP.md](MCP.md): AI agents
- [SELF_HOSTING.md](SELF_HOSTING.md) and [REVERSE_PROXY.md](REVERSE_PROXY.md): the Docker web UI
- [TESTING.md](TESTING.md) and [RELEASING.md](RELEASING.md)

## Questions

[#ps4upload-chat](https://discord.com/channels/1464735724434624524/1579734397119238214) on the
[UndefinedLab Discord](https://discord.gg/fzK3xddtrM), or a
[GitHub issue](https://github.com/phantomptr/ps4upload/issues).
