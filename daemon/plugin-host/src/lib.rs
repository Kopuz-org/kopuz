//! Runs kopuz plugins: a `kopuz-plugin.toml` manifest plus a component built
//! against `wit` in kopuz-plugin-sdk crate, or a native plugin whose code the host supplies.
//! A plugin is a source, opened per signed-in connection, or an integration,
//! opened once from the fields the person filled in. A component's only ways
//! out are the `http` and `tcp` imports, checked against its manifest. This
//! crate knows nothing of kopuz's models.

mod bridge;
pub mod folders;
mod host;
mod integration;
pub mod manifest;
pub mod market;
mod plugin;
mod registry;
mod session;
pub mod transition;
mod v01;

pub use bridge::{Answer, Bridge, MAX_EXCERPT_SECONDS, MAX_PAGE};
pub use host::{Decryption, Opener};
pub use integration::{Integration, Setpoint};
pub use plugin::{Code, Origin, Plugin};
pub use registry::{
    AUDIO_GRANT, Bundled, COMPONENT_FILE, FOLDERS_GRANT, LIBRARY_GRANT, MANIFEST_FILE,
    PLAYBACK_GRANT, Pending, Registry, STORAGE_GRANT, grants, host_set, listing_grants,
    plugin_dirs,
};
pub use session::Session;

mod bindings {
    wasmtime::component::bindgen!({
        path: "../plugins/sdk/wit",
        world: "source-plugin",
        imports: { default: async },
        exports: { default: async },
    });
}

mod legacy {
    include!(concat!(env!("OUT_DIR"), "/legacy.rs"));
}

// Its imports are the source world's, so one host implementation serves both.
mod integration_bindings {
    wasmtime::component::bindgen!({
        path: "../plugins/sdk/wit",
        world: "integration-plugin",
        imports: { default: async },
        exports: { default: async },
        additional_derives: [PartialEq],
        with: {
            "kopuz:plugin/types": crate::bindings::kopuz::plugin::types,
            "kopuz:plugin/http": crate::bindings::kopuz::plugin::http,
            "kopuz:plugin/log": crate::bindings::kopuz::plugin::log,
            "kopuz:plugin/tcp": crate::bindings::kopuz::plugin::tcp,
            "kopuz:plugin/browser": crate::bindings::kopuz::plugin::browser,
        },
    });
}

pub mod wit {
    pub use crate::bindings::kopuz::plugin::types::*;
    pub use crate::integration_bindings::exports::kopuz::plugin::integration::{
        ActionTarget, AudioFrame, Block, ChoiceOption, Control, ControlKind, FoundLyrics,
        NowPlaying, PanelAction, PanelTarget, PlaybackEvent, Section, Setting, Slider, Song,
        Started,
    };
    pub use crate::integration_bindings::kopuz::plugin::transitions::{
        Bands, DeckCurves, TransitionAnswer, TransitionPlan,
    };

    pub mod playback {
        pub use crate::integration_bindings::kopuz::plugin::playback::{Command, QueueMode};
    }

    pub mod audio {
        pub use crate::integration_bindings::kopuz::plugin::audio::{Clip, End};
    }

    pub mod library {
        pub use crate::integration_bindings::kopuz::plugin::library::{Playlist, Track, TrackPage};
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum PluginError {
    #[error("the plugin runtime is unavailable: {0}")]
    Runtime(String),
    #[error("the plugin is not a valid component: {0}")]
    Invalid(String),
    #[error("the plugin crashed: {0}")]
    Trapped(String),
    #[error("the plugin did not answer in time")]
    TimedOut,
}

impl PluginError {
    pub fn into_source_error(self) -> wit::SourceError {
        wit::SourceError::Backend(self.to_string())
    }
}
