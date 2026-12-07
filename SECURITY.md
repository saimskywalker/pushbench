# Security policy

## Supported versions

`pushbench` is not published to crates.io yet. Only the latest version on
`main` gets security fixes.

| Version | Supported |
|---|---|
| 0.2.x (`main`) | yes |
| 0.1.x | no |

## Reporting a vulnerability

Please do not open a public issue for a vulnerability.

Report it privately through GitHub's private vulnerability reporting: open the
[Security tab](https://github.com/saimskywalker/pushbench/security)
and choose "Report a vulnerability". Only the maintainer can see the report.

## What pushbench sends and stores

pushbench handles FCM service account keys, Google application default
credentials, APNs `.p8` keys and device tokens.

- **Network.** Only `src/infra/send.rs` opens connections, and only to
  `fcm.googleapis.com`, `oauth2.googleapis.com`, `api.push.apple.com` and
  `api.sandbox.push.apple.com` over HTTPS with certificate checks, or to
  `localhost`/`127.0.0.1`/`::1` when a `PUSHBENCH_*_URL` override is set for
  tests. Redirects are not followed. `HTTPS_PROXY`, `ALL_PROXY` and
  `NO_PROXY` are honoured. There is no telemetry and no update check.
- **Files read.** `pushbench.toml` and `pushbench.local.toml` in the current
  folder or a parent, the templates, the key files they name, and the gcloud
  application default credentials (`GOOGLE_APPLICATION_CREDENTIALS`, or
  gcloud's default location).
- **Files written.** The history file (see the README's "Your data"),
  readable by the user only on macOS and Linux; and, for `init`,
  `pushbench.toml`, `pushbench.local.toml` (user only), `push/hello.yaml` and
  a line in `.gitignore`.
- **Programs run.** `xcrun simctl` and `adb`, without a shell on this
  machine.
- **Output.** Inline device tokens are masked in results, errors and
  `--dry-run`. Access tokens and keys are never printed or written.

`tests/architecture.rs` and `tests/hardening.rs` check these.

## What to report

The cases that matter most are the ones that could leak or misuse
credentials:

- a credential, OAuth token or device token showing up in output, logs,
  history files or error messages
- a request carrying a credential to any host other than the ones above
- a template or config making pushbench read, write or run something outside
  what the user asked for

Please include:

- the smallest command, template or config that shows it (with any real
  keys and tokens removed)
- what happened and what you expected
- the pushbench version (`pushbench --version`) and your OS

You should hear back usually within a week. Once a fix is ready it is merged
and the advisory is published, with credit to you unless you prefer otherwise.
