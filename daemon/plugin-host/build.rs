use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    // The first 0.2 sources exported the same interface name with different
    // upload methods. Keep that signature frozen, sharing the SDK's data types.
    let wit = format!(
        "package kopuz:plugin@0.2.0;\n{}\n{}\nworld legacy-source {{ import types; export source; }}",
        include_str!("../plugins/sdk/wit/types.wit"),
        include_str!("src/source_v02.wit"),
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    fs::write(
        out.join("legacy.rs"),
        format!(
            r#"wasmtime::component::bindgen!({{
                inline: {wit:?},
                world: "legacy-source",
                exports: {{ default: async }},
                with: {{ "kopuz:plugin/types": crate::bindings::kopuz::plugin::types }},
            }});"#,
        ),
    )
}
