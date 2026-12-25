# The GPUI frontend (apps/kopuz): `just gpui run`, `just gpui check`, and the rest.
mod gpui "apps/kopuz/justfile"

mod qt "apps/qt/justfile"

mod swiftui "apps/swiftui/justfile"

default:
    @just --list

serve:
    just gpui run

build:
    just gpui build release

run *FLAGS:
    just gpui run {{replace(FLAGS, "--release", "release")}}

daemon *FLAGS:
    cargo run {{FLAGS}} -p kopuz-kopuzd --bin kopuzd

ctl *ARGS:
    cargo run -p kopuz-ctl -- {{ARGS}}

# Build the example community plugins into a local marketplace, then run the
# app against it to try installing one (see docs/plugins.md).
plugin-market:
    nu scripts/plugin_market.nu

serve-market: plugin-market
    KOPUZ_PLUGIN_INDEX="file://{{justfile_directory()}}/target/plugin-market/index.json" just gpui run

run-release:
    just gpui run release

clean:
    cargo clean
    rm -rf dist build-dir .flatpak-builder

flatpak:
    @chmod +x packaging/build-flatpak.sh
    ./packaging/build-flatpak.sh

flatpak-install: flatpak

flatpak-run:
    flatpak run moe.kopuz.kopuz
