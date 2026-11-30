# The GPUI frontend (the apps/kopuz submodule): `just gpui run`, `just gpui check`, and the rest.
mod gpui "apps/kopuz/justfile"
# The legacy Dioxus frontend (the apps/legacy submodule): `just legacy serve`, `just legacy build`, and the rest.
mod legacy "apps/legacy/justfile"

default:
    @just --list

# The legacy app on a debug kopuzd and a socket of its own, never the daemon serving the real library.
serve:
    just legacy serve

build:
    just legacy build

# The legacy app on its own debug kopuzd, as `serve` runs it. Extra flags reach cargo,
# so `just run --release` builds the app released.
run *FLAGS:
    just legacy run {{FLAGS}}

daemon *FLAGS:
    cargo run {{FLAGS}} -p kopuz-kopuzd --bin kopuzd

ctl *ARGS:
    cargo run -p kopuz-ctl -- {{ARGS}}

# Prepare a release: both apps to their latest master, flake.lock to match, and kopuz's version bumped, all staged.
# Pass the release notes to add them to the metainfo too: just bump-version 1.1.0 "Kopuz 1.1 adds ..."
bump-version version notes="":
    scripts/bump-version.sh {{version}} "{{notes}}"

# Build the example community plugins into a local marketplace, then run the
# app against it to try installing one (see docs/plugins.md).
plugin-market:
    nu scripts/plugin_market.nu

serve-market: plugin-market
    KOPUZ_PLUGIN_INDEX="file://{{justfile_directory()}}/target/plugin-market/index.json" just legacy serve

run-release:
    just legacy run-release

clean:
    cargo clean
    rm -rf dist build-dir .flatpak-builder

flatpak:
    @chmod +x packaging/build-flatpak.sh
    ./packaging/build-flatpak.sh

flatpak-install: flatpak

flatpak-run:
    flatpak run moe.kopuz.kopuz
