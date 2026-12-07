# Changelog

## 0.2.0

Commands, flags, exit codes, config keys, target schemes, template fields
and JSON field names are unchanged. See "Upgrading to 0.2" in the README for
the short version.

### Breaking

- `PUSHBENCH_FCM_URL`, `PUSHBENCH_APNS_URL` and `PUSHBENCH_GOOGLE_TOKEN_URL`
  accept only a server on this machine (`localhost`, `127.0.0.1`, `::1`).
  They exist for tests; before, they sent credentials to any host, even over
  plain HTTP. A service account key's `token_uri` is checked the same way:
  HTTPS to a Google or Apple push or sign-in host, or this machine.
- `--dry-run` masks device tokens in the APNs URL and the FCM body
  (`abcd…wxyz`), like every other output.
- `lint` text and `lint --json` (`template`) give template paths relative to
  the folder holding `pushbench.toml` instead of absolute paths. Paths
  outside it are shown with `~` for the home folder.

### Fixed

- `send --title` or `--body` with a template whose `message` or
  `notification` is not a mapping crashed (exit 101). It is now an error
  (exit 2).
- `history --resend 0` resent the latest entry. It is now an error.
- One line in the history file that is not UTF-8 made `history` show no
  sends at all. Only that line is skipped now.
- A template that does not parse no longer repeats its path twice in `lint`.
- `doctor` counts template files, not every file in the templates folder.

### Security and privacy

- A network error showed the full APNs URL, which holds the device token.
  Errors no longer include URLs.
- A syntax error in `pushbench.toml` or `pushbench.local.toml` quoted the
  line, so a device token could end up in a terminal or CI log. It now names
  the line and column only.
- An error about an inline target (`--to fcm:<token>`, or a typo such as
  `fmc:<token>`) showed the whole token. It is masked now.
- Redirects are not followed. A redirect from a sign-in or push endpoint
  would have replayed the request body, with a refresh token or device token,
  to another host.
- When a `PUSHBENCH_*_URL` override is set, the local test server is reached
  directly, not through `HTTP_PROXY`.
- The history file is created readable by the user only (0600, in a 0700
  folder) on macOS and Linux, and an older file is narrowed on the next send.
  `init` creates `pushbench.local.toml` the same way.
- The `PR rules` workflow printed file names and diff lines from the pull
  request as they were, so a file named `::error title=x::y` ran as a
  workflow command. They are now printed with workflow commands stopped.
- `tests/architecture.rs` fails if code outside `src/infra/send.rs` uses the
  network, if code outside `src/infra/device.rs` runs a program, or if
  `src/core/` touches files, the environment or the network.
- `tests/hardening.rs` covers each of the above end to end, with a local
  server and keys made at test time.

### Changed

- The source is split into `src/core/` (templates, rendering, lint, error
  table, target resolution; no I/O), `src/infra/` (files, history, `simctl`
  and `adb`, HTTPS) and `src/cli/` (arguments, commands, output).

### Docs

- README rewritten: install from source (0.1.0 has no prebuilt binaries and
  is not on crates.io), the lint rules with their levels, which commands take
  `--json`, CI usage, "Your data", and upgrade notes. The comparison table
  with other tools is gone, as its claims could not be checked.
- SECURITY.md describes what is sent where and what is stored, and no longer
  mentions a local web UI, which does not exist yet.
- AGENTS.md and CONTRIBUTING.md describe the new layout.

## 0.1.0 - 2026-11-30

First version:

- `send` to the iOS Simulator (`simctl push`), FCM HTTP v1 (tokens, topics, conditions)
  and APNs (`.p8` token auth), from one template.
- FCM sign-in with a service account key or `gcloud` application default credentials.
- Templates as FCM v1 messages with `{{params}}`, `{{env.NAME}}`, `{{uuid}}`, `{{unix}}`.
- APNs rendering that matches FCM: push type, topic suffix and priority worked out from
  the payload, Live Activity timestamps, `gcm.message_id` for Firebase apps.
- `render`, `lint`, `explain`, `link`, `targets`, `doctor`, `history`, `init`;
  `--state`, `--dry-run`, `--validate` and `--json`.
