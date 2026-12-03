# Agent Development Guide

`kopuz` (package and binary) is the GPUI frontend for the Kopuz music daemon. It talks to the
daemon over a socket and nothing else: no database, no media source, no
credentials, no audio. The Dioxus frontend it is porting is the
[kopuz-legacy](https://github.com/Kopuz-org/kopuz-legacy) repo, and `docs/PARITY.md` is the
feature-by-feature checklist that port is measured against.

## Commands

This app is its own Cargo workspace inside the kopuz repo, and builds against the
checkout it lives in: the daemon, the contract crates (`api`, `config`, `i18n`,
`client`, ...), the dev shell and the version come from `../..` by path.

Everything runs inside kopuz's dev shell: `nix develop ../.. --command <cmd>`. A
bare `cargo` fails on this machine.

- **Check your crate:** `nix develop ../.. --command cargo clippy -p <crate> --all-targets -- -D warnings`
- **Whole workspace:** `just check`
- **Format:** `just fmt`
- **Run:** `just run` builds both halves and starts them on a dev socket;
  `just app` attaches to a daemon already listening.
  `KOPUZ_DAEMON_ADDR=host:port` attaches to a `--listen` daemon instead.
- **Versions:** there is one, the root workspace's. `Cargo.toml` says `0.0.0`;
  `scripts/pin-frontend.sh` stamps the real one in for a release build.

## Architecture

Dependencies point one way: `app` → feature crates → `components` →
`primitives` → `store` → `link` → `kopuz-api`.

- `link` — the daemon seam. `Link::call` runs an API call on the tokio
  runtime tonic needs and hands back a future GPUI can await; `Connection`
  supervises the socket and re-emits every `ApiEvent`, plus `Resync` on each
  attach.
- `store` — app-wide models, each `Model::global(cx) -> Entity<Model>`:
  `PlayerModel` (+ `Playhead` for the ticking position), `QueueModel`,
  `ConfigModel`, `SourcesModel`, `FavoritesModel`, `PlaylistsModel`,
  `DownloadsModel`, `JobsModel`, `Navigator`, `Chrome`, `Notices`.
  `Query<T>` is the read that keeps itself fresh; `store::actions` holds the
  play/queue/share commands; `store::artwork_source` feeds `img()`.
- `components` — every shared component, each defined once: `Cover`,
  `Tile`/`TileRow`, `TrackList`/`TrackRow`/`TrackHeader`, `PageHeader`,
  `EmptyState`, `Loading`, `SchemaForm`, `MenuButton`, `PickList`, menus, dialogs.
  It re-exports `primitives`, so a feature crate depends on `components` alone.
  Before drawing something a second page also draws, put it here instead.
- `primitives` — what components are drawn with: `style` tokens,
  `motion`, `focus`, `icons`, `format::{t, t_with, duration}`, `scroll`,
  `skin`. It cannot reach a component, and the compiler holds that line.
- `theme` — Kopuz's 13-token palettes projected onto the component theme.
- `page_*`, `sidebar`, `player_bar`, `side_panel`, `fullscreen`,
  `quick_search`, `overlays`, `metadata_dialog` — one feature each. The app
  shell composes them; features never depend on each other or on `app`.

## Conventions (enforced)

- **Comments: one line, maximum.** Write one only for a non-obvious "why".
  Never restate the code. This applies to doc comments too.
- Diagnostics via `tracing`; `println!`/`eprintln!` are clippy-denied.
- Never invent a GPUI or gpui-kit API: grep the real signature under
  `~/.cargo/registry/src/*/gpui-{pre,component,base,kit}-*/src`. The vendored
  skills in `.claude/skills/gpui-kit` are the reference for patterns.
- Read theme values from `cx.theme()`. No raw hex, `rgb()`, or `hsla()` in
  feature code, and prefer rem-scale helpers (`p_2()`, `text_sm()`, `w_64()`)
  over `px(...)` except for genuinely measured geometry such as row heights.
- Repeated elements need stable domain ids, never a list index that can move.
- Every user-visible string goes through `components::format::t` with a key that
  exists in `apps/common/i18n/locales/en.ftl`. If no key fits, use the
  literal English the Dioxus app used and leave a `TODO(i18n)`.
- Gate every affordance on `SourcesModel::global(cx).read(cx).capabilities()`,
  the way the checklist says. Never branch on a service name.
- Prefer real error handling over `unwrap()`/`expect()` outside tests.

## Issue and PR Guidelines

- Never create an issue or a PR.
