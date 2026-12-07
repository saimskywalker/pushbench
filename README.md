# pushbench

**Send test push notifications to the iOS Simulator, APNs and FCM from
templates kept in your repo.**

Write a push once, as an FCM v1 message with `{{placeholders}}`, and send it
to a booted simulator, an iPhone through APNs, or Android and iOS through FCM.
It works for any app (Flutter, native, React Native), checks each template
against FCM's and APNs' rules before sending, and explains the error codes
that come back.

[![GitHub release](https://img.shields.io/github/v/release/saimskywalker/pushbench)](https://github.com/saimskywalker/pushbench/releases)
[![CI](https://github.com/saimskywalker/pushbench/actions/workflows/ci.yml/badge.svg)](https://github.com/saimskywalker/pushbench/actions/workflows/ci.yml)
[![Rust: stable](https://img.shields.io/badge/rust-stable-orange?logo=rust)](https://www.rust-lang.org/tools/install)
[![license: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/saimskywalker/pushbench/blob/main/LICENSE-MIT)

![macOS](https://img.shields.io/badge/macOS-tested-black?logo=apple)
![Linux](https://img.shields.io/badge/Linux-tested-black?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-tested-black?logo=windows)
![telemetry: none](https://img.shields.io/badge/telemetry-none-success)

![pushbench lint in a terminal: one clean template, then warnings and errors for an image without a service extension, a placeholder with no default, a Live Activity start without attributes, and a background push with a number in data and priority 10](https://raw.githubusercontent.com/saimskywalker/pushbench/main/doc/images/terminal.png)

<sub>`pushbench lint` on four invented templates; it exits with `2` because of the errors.</sub>

[Install](#install) · [What it does](#what-it-does) · [Configuration](#configuration) · [CI](#in-ci) · [Your data](#your-data) · [Upgrading](#upgrading-to-02) · [Contributing](#contributing)

## Install

One binary for macOS, Linux and Windows; CI tests all three. There are no
prebuilt binaries yet, and it is not on crates.io or Homebrew, so build it
with a stable Rust toolchain:

```bash
cargo install --locked --git https://github.com/saimskywalker/pushbench
```

The iOS Simulator needs macOS with Xcode (`xcrun simctl`). `adb` is only
needed for `--state` and `link` on Android.

```bash
cd your-app
pushbench init           # pushbench.toml, pushbench.local.toml (git-ignored), push/hello.yaml
# set bundle_id in pushbench.toml, run the app on a booted simulator, allow notifications
pushbench send hello --to sim
```

| Exit code | Meaning |
|:---:|---|
| `0` | Everything was sent (or, for `lint`, no errors) |
| `1` | A service rejected a push: bad token, wrong environment, ... |
| `2` | Bad input: unknown target, missing value, lint errors |
| `3` | Could not send: credentials, network or a missing tool. `doctor` also exits with `3` when a check fails |

## What it does

### Templates

A template is one push in a `.yaml`, `.yml` or `.json` file, written as an
[FCM HTTP v1 `message`](https://firebase.google.com/docs/reference/fcm/rest/v1/projects.messages),
the shape most backends already send:

```yaml
# push/chat.yaml
description: A chat message; tapping it should open the thread.
params:
  sender: Ada            # defaults; override with --set sender=Bo
  unread: 1
message:
  notification:
    title: "{{sender}}"
    body: Sent you a message
  data:
    type: chat_message
    thread_id: "{{uuid}}"
  android:
    priority: high
    notification: { channel_id: messages }
  apns:
    payload:
      aps: { sound: default, badge: "{{unread}}" }
```

- `{{name}}` takes a value from `params` or `--set name=value`. A string that
  is exactly one placeholder keeps the value's type, so `badge` is a number.
- `{{env.NAME}}` reads an environment variable, `{{uuid}}` is a new UUID and
  `{{unix}}` the current UNIX time.
- `--title` and `--body` replace the notification text, or send a quick push
  without a template: `pushbench send --title Hi --body Test --to sim`.

The same template is rendered for each way of delivering it. See the result
with `pushbench render chat --for apns`, `--for sim` or `--for fcm`:

- **FCM** gets the message as written, plus the token, topic or condition.
- **APNs and the simulator** get `notification` as `aps.alert`, `data` keys at
  the top level, and `mutable-content` when there is an image. The push type
  comes from the payload (an `event` is a Live Activity, no alert, badge or
  sound is a background push), the topic gets its suffix (`.voip`,
  `.push-type.liveactivity`, `.complication`, ...), background pushes get
  priority 5 and Live Activities a `timestamp`.
- **Firebase apps**: APNs and simulator pushes also get the `gcm.message_id`
  and `google.c.a.e` keys that FCM adds. Turn this off with
  `fcm_compat = false`.

### Targets

`--to` takes a name from `[targets]` or one of these; repeat it to send to
several at once.

| Target | Sends through | Needs |
|---|---|---|
| `sim`, `sim:<name or UDID>` | `xcrun simctl push` | macOS with Xcode, `bundle_id` |
| `fcm:<token>` | FCM HTTP v1 | `project`, Google credentials |
| `topic:<name>`, `condition:<expr>` | FCM HTTP v1 | `project`, Google credentials |
| `apns:<token>` | APNs (HTTP/2, token auth) | `.p8` key, `key_id`, `team_id`, `bundle_id` |

`simctl push` only takes the payload, so the simulator does not check APNs
headers; use an APNs or FCM target for that.
### Commands

| Command | What it does |
|---|---|
| `send [template] --to ...` | Send. `--set k=v`, `--title`, `--body`, `--state foreground\|background\|killed`, `--dry-run` (print, don't send), `--validate` (FCM checks the message without delivering it) |
| `render <template> --for apns\|sim\|fcm` | Print the exact payload, as JSON |
| `lint [templates]` | Check templates against FCM and APNs rules (all of them by default) |
| `explain [code]` | What an FCM, APNs or simulator error code means and how to fix it |
| `link <url> --on sim\|adb[:serial]` | Open a deep link |
| `targets` | Configured targets, booted simulators, adb devices |
| `doctor` | Check tools, config, templates and credentials |
| `history [--resend N]` | Recent sends; send one again |
| `init` | Start a config and an example template |

`--json` gives machine-readable output for `send`, `lint`, `explain`,
`targets` and `history`, and for errors.

`--state` backgrounds or kills the app first, to test a tap on a cold start,
on simulators and on FCM targets with an `adb` device (Android: `am kill`,
not a force-stop).

### Lint rules

`send` runs them too, and does not send when there is an error.

| Rule | Level |
|---|:---:|
| Only FCM message fields at the top; no `token`, `topic` or `condition` (those come from `--to`) | ![error](https://img.shields.io/badge/-error-d73a4a) |
| `notification` holds only `title`, `body` and `image` | ![error](https://img.shields.io/badge/-error-d73a4a) |
| `data` values are strings, and no reserved keys (`from`, `notification`, `message_type`, `google.*`, `gcm.*`) | ![error](https://img.shields.io/badge/-error-d73a4a) |
| `notification` and `data` together at most 4096 bytes | ![error](https://img.shields.io/badge/-error-d73a4a) |
| `android.priority` is `normal` or `high`; `android.ttl` is a duration like `"3600s"` | ![error](https://img.shields.io/badge/-error-d73a4a) |
| `apns-priority` is 1, 5 or 10, and not 10 for a background push; `apns-push-type` is a known type | ![error](https://img.shields.io/badge/-error-d73a4a) |
| The iOS payload is at most 4096 bytes (5120 for VoIP) | ![error](https://img.shields.io/badge/-error-d73a4a) |
| A Live Activity has `event` start, update or end, `content-state`, and on start `attributes-type` and `attributes` | ![error](https://img.shields.io/badge/-error-d73a4a) |
| A background push has `content-available: 1` | ![warning](https://img.shields.io/badge/-warning-bf8700) |
| An image needs a Notification Service Extension on iOS | ![warning](https://img.shields.io/badge/-warning-bf8700) |
| A placeholder has no default (`lint` only) | ![warning](https://img.shields.io/badge/-warning-bf8700) |

## Configuration

`pushbench.toml` is committed and holds no secrets. `pushbench.local.toml`,
next to it and git-ignored, holds tokens and key paths and overrides the
first. Both accept `{{env.NAME}}`. pushbench looks for them in the current
folder and its parents.

```toml
# pushbench.toml
templates = "push"
bundle_id = "com.example.app"   # iOS
package = "com.example.app"     # Android, for --state on adb devices

[fcm]
project = "example-app-dev"     # the Firebase project your debug build uses
# credentials = "~/keys/firebase-dev.json"   # default: gcloud application default credentials

[apns]
environment = "sandbox"         # debug builds: sandbox; TestFlight and App Store: production
# key, key_id and team_id go in pushbench.local.toml

[targets]
sim = "sim"
pixel = { to = "fcm:{{env.PIXEL_TOKEN}}", adb = "emulator-5554" }
iphone = "apns:{{env.IPHONE_TOKEN}}"
news = "topic:news"
```

`pushbench.local.toml` then holds, for example, `[apns]` with
`key = "~/keys/AuthKey_ABC123DEFG.p8"`, `key_id` and `team_id`.
A target's settings come from the top level, then its section (`[fcm]`,
`[apns]`), then the target itself. A misspelt setting in a section or a
target is an error.

**Credentials.** For FCM, the Google application default credentials are
used by default, so `gcloud auth application-default login` is enough if your
account may send through the project; or set `credentials` to a service
account key. For APNs, use an auth key (`.p8`) with its key id and your team
id. `pushbench doctor` checks both: it signs in to Google once and signs an
APNs token locally.

## In CI

```yaml
name: Push templates
on: [push, pull_request]

jobs:
  lint:
    runs-on: ubuntu-latest
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@v7
        with:
          persist-credentials: false
      - run: rustup toolchain install stable --profile minimal && rustup default stable
      - run: cargo install --locked --git https://github.com/saimskywalker/pushbench
      - run: pushbench lint
```

`lint` exits with `2` on an error; `lint --json` lists findings per template.
With FCM credentials in the job, `send chat --to topic:qa --validate` has
FCM check a message without delivering it.

## Your data

What pushbench does with keys, credentials and device tokens:

- **Sends only to Google and Apple.** Credentials, tokens and payloads go to
  `fcm.googleapis.com`, `oauth2.googleapis.com`, `api.push.apple.com` and
  `api.sandbox.push.apple.com` over HTTPS, with certificates checked against
  the system's trust store. Any other host is refused, including a
  `token_uri` in a key file. It does not follow redirects. No telemetry and
  no update check; the simulator and `adb` need no network at all.
- **Proxies.** `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` (or their lower-case
  forms) are honoured; system proxy settings are not read. The
  connection to Google or Apple is encrypted end to end, so a proxy sees the
  host name only.
- **Credentials stay where they are.** Keys are read from the files you
  name; the Google access token is kept in memory for one run and never
  written anywhere.
- **Tokens are masked in output.** Results, errors, `targets` and
  `--dry-run` show inline tokens as `fcm:abcd…wxyz`. Errors in
  `pushbench.local.toml` give the line and column without quoting the line.
- **History.** Each send adds a line to `history.jsonl` in the user data
  folder (`~/Library/Application Support/pushbench/` on macOS,
  `~/.local/share/pushbench/` on Linux, `%LOCALAPPDATA%\pushbench\` on
  Windows; `PUSHBENCH_HISTORY` sets another file). It keeps the time, the
  template name, the `--set`, `--title` and `--body` values, the target names
  with inline tokens masked, and whether it worked; never credentials or the
  rendered payload. On macOS and Linux only you can read it, and `init`
  creates `pushbench.local.toml` the same way. Delete the file to clear it.
- **Paths.** `lint` reports template paths relative to the project.
- **Your environment.** `{{env.NAME}}` reads only the variables you name,
  and `render` and `--dry-run` print their values.

Report a leak privately, as [SECURITY.md](https://github.com/saimskywalker/pushbench/blob/main/SECURITY.md) describes.

## Upgrading to 0.2

Commands, flags, config keys and template fields are unchanged. What
changed:

- `PUSHBENCH_FCM_URL`, `PUSHBENCH_APNS_URL` and `PUSHBENCH_GOOGLE_TOKEN_URL`
  (meant for tests) accept only a server on this machine, and a service
  account's `token_uri` must be one of the hosts in [Your data](#your-data).
- `--dry-run` shows device tokens masked, in the APNs URL and the FCM body.
- `lint` and `lint --json` give template paths relative to the project
  (`push/chat.yaml`) instead of absolute paths.
- `history --resend 0` is an error instead of resending the latest entry.

Details in the [CHANGELOG](https://github.com/saimskywalker/pushbench/blob/main/CHANGELOG.md#020).

## Contributing

Contributions are welcome, from a docs fix to a new lint rule. The issues
below say what to change, where, and how to tell you are done, and every one
can be tested without real keys or devices.

[![good first issue](https://img.shields.io/github/issues/saimskywalker/pushbench/good%20first%20issue?label=good%20first%20issue&color=7057ff)](https://github.com/saimskywalker/pushbench/issues?q=is%3Aopen+label%3A%22good+first+issue%22+label%3Aaccepted)
[![help wanted](https://img.shields.io/github/issues/saimskywalker/pushbench/help%20wanted?label=help%20wanted&color=008672)](https://github.com/saimskywalker/pushbench/issues?q=is%3Aopen+label%3A%22help+wanted%22+label%3Aaccepted)
[![documentation](https://img.shields.io/github/issues/saimskywalker/pushbench/documentation?label=documentation&color=0075ca)](https://github.com/saimskywalker/pushbench/issues?q=is%3Aopen+label%3Adocumentation+label%3Aaccepted)

### Pick something

| Label | What it means |
|---|---|
| `good first issue` | Small and self-contained, with the files to touch and a "Done when" list. |
| `help wanted` | Bigger, or needs some FCM or APNs background. Ask in the issue if anything is unclear. |
| `documentation` | Docs and examples. Most need no Rust. |
| `accepted` | Ready to work on. A pull request must close an issue with this label. |

Comment on the issue before you start. A new lint rule, header or error
explanation needs a link to Apple's or Google's documentation.

### Make the change

```bash
git clone https://github.com/<you>/pushbench && cd pushbench
cargo run -- explain UNREGISTERED                 # see it work
cargo fmt --all -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
```

### What a pull request needs

The `PR rules` check enforces the first four:

- **`Closes #N`** pointing at an `accepted` issue, one issue per pull request.
- **A test** for every change under `src/`: a new `#[test]` or a change under
  `tests/`. A bug fix comes with a test that fails without it.
- **At most 400 changed lines** (`Cargo.lock` not counted), and no
  `#[allow(`, `#[expect(` or `#[rustfmt::skip]`.
- **At most 2 open pull requests** per person.
- **No real keys or tokens** in tests, fixtures or issues. Tests run against
  a local server and keys made at test time.
- **AI use is fine.** Say which tool and model in the template's "AI use"
  section, write the description yourself, and understand every line you
  submit.

[CONTRIBUTING.md](https://github.com/saimskywalker/pushbench/blob/main/CONTRIBUTING.md)
has the details, and
[AGENTS.md](https://github.com/saimskywalker/pushbench/blob/main/AGENTS.md)
is the brief to give a coding agent.

### What you can expect

A reply on new issues and pull requests within 3 days, and a review within 7
days of the checks going green. If that slips, a comment pinging the
maintainer is welcome. Please follow the
[code of conduct](https://github.com/saimskywalker/pushbench/blob/main/CODE_OF_CONDUCT.md).

## Trademarks

Apple, iOS, iPhone and Xcode are trademarks of Apple Inc. Google, Android and
Firebase are trademarks of Google LLC. This project is not affiliated with or
endorsed by either; the names only say which service a feature talks to.

## License

MIT © saimskywalker. See [LICENSE-MIT](https://github.com/saimskywalker/pushbench/blob/main/LICENSE-MIT).
