# Code Review Checklist

Use this checklist when reviewing pull requests or your own changes.

## Code
- [ ] Matches the surrounding code's style, naming and comment density
- [ ] One logical change; unrelated cleanups are in their own pull request
- [ ] Errors are handled and say what to do, in plain words
- [ ] No memory leaks or unchecked lengths (the helper's C in `payload/`)
- [ ] No security problems: the engine API has no password and binds to 127.0.0.1 by default;
      nothing new listens on the network or trusts a value a web page or the PS4 can send
- [ ] Ports stay PS4Upload's own: engine 19310, package server 19311, helper 9130/9131, data
      folder `/data/ps4upload`

## Behaviour
- [ ] Works as described, including edge cases (a PS4 that goes away, a full drive, a cancel)
- [ ] No regression in existing features
- [ ] Large files and folders still move at full speed

## Strings
- [ ] Every new user-visible string is in `client/src/i18n/locales/en.ts` and translated in every
      other locale (`node scripts/i18n-coverage.mjs`)
- [ ] Plain user language; anything not tried on a PS4 says so ("Not tested on a PS4 yet")

## Documentation
- [ ] **README.md**: features, usage, examples
- [ ] **FAQ.md**: user-facing behaviour changed
- [ ] **API.md**: a route added or changed (and `engine/crates/ps4upload-engine/api/openapi.json`
      regenerated: `cd engine && cargo run -p ps4upload-apidoc`; the engine's tests fail otherwise)
- [ ] **MCP.md**: an MCP tool added, removed or made destructive
- [ ] **SELF_HOSTING.md**, **REVERSE_PROXY.md**, `engine/compose.yaml`: a Docker or network
      setting changed
- [ ] **TESTING.md**: tests, CI or the hardware check changed
- [ ] **RELEASING.md**: the release workflows changed
- [ ] **CHANGELOG.md**: a line for anything a user notices
- [ ] Example commands in the docs were run and work; paths and links are right

## Testing
- [ ] `make test` (engine fmt, clippy, tests; client typecheck, lint, tests) or the matching CI
      lanes passed
- [ ] `make test-scripts` for a change to `scripts/` or `.github/scripts/`
- [ ] `make payload` builds the helper (needs the PS4 Payload SDK) for a change to `payload/`
- [ ] `make test-hub` for a change to the Play Together hub
- [ ] Tested on a real PS4, or the pull request says it was not

## Git
- [ ] Commit messages say what changed for the user; "For #N" to point at an issue
- [ ] No merge conflicts; the branch is up to date with main
- [ ] No unneeded files committed (build output, logs, secrets)

## Before merging
- [ ] `PR gate` passed
- [ ] Documentation matches the code

---

**Stale documentation is worse than none. Update the docs with the code.**
