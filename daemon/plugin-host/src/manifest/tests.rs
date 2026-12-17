use super::*;

const SUBSONIC: &str = r#"
        id = "subsonic"
        name = "Subsonic"
        version = "0.1.0"
        api = "0.2"

        [permissions]
        network = ["$server"]

        [[service]]
        id = "subsonic"
        capabilities = { sync = true, radio = ["track"], playlists = "reorder" }

        [[service]]
        id = "custom"
        sign-in = "password"
    "#;

#[test]
fn a_manifest_reads_its_services_and_their_capabilities() {
    let manifest = Manifest::parse(SUBSONIC).expect("valid manifest");
    let subsonic = manifest.service("subsonic").expect("subsonic listed");
    assert!(subsonic.capabilities.sync);
    assert_eq!(subsonic.capabilities.radio, [RadioSeed::Track]);
    assert_eq!(subsonic.capabilities.playlists, PlaylistOps::Reorder);
    let custom = manifest.service("custom").expect("custom listed");
    assert_eq!(custom.capabilities, Capabilities::default());
    assert_eq!(custom.sign_in, SignIn::Password);
    assert_eq!(subsonic.sign_in, SignIn::None);
    let newer = SUBSONIC.replace("sign-in = \"password\"", "sign-in = \"browser\"");
    let newer = Manifest::parse(&newer).expect("valid manifest");
    assert_eq!(
        newer.service("custom").map(|custom| custom.sign_in),
        Some(SignIn::Browser)
    );
    assert!(!manifest.permissions.reads_folders());
}

#[test]
fn folder_access_is_read_or_nothing() {
    let reading = SUBSONIC.replace(
        "network = [\"$server\"]",
        "network = []\nfolders = \"read\"",
    );
    let manifest = Manifest::parse(&reading).expect("valid manifest");
    assert!(manifest.permissions.reads_folders());
    let writing = SUBSONIC.replace(
        "network = [\"$server\"]",
        "network = []\nfolders = \"write\"",
    );
    assert!(Manifest::parse(&writing).is_err());
}

#[test]
fn an_unknown_api_or_a_repeated_service_is_refused() {
    let future = SUBSONIC.replace("api = \"0.2\"", "api = \"9.0\"");
    assert!(matches!(
        Manifest::parse(&future),
        Err(ManifestError::UnsupportedApi(api)) if api == "9.0"
    ));
    let repeated = SUBSONIC.replace("id = \"custom\"", "id = \"subsonic\"");
    assert!(matches!(
        Manifest::parse(&repeated),
        Err(ManifestError::DuplicateService(id)) if id == "subsonic"
    ));
}

#[test]
fn a_misspelled_capability_is_an_error_not_a_silent_off() {
    let typo = SUBSONIC.replace("sync = true", "synk = true");
    assert!(matches!(
        Manifest::parse(&typo),
        Err(ManifestError::Parse(_))
    ));
}

#[test]
fn network_patterns_match_the_server_and_subdomains_only() {
    let permissions = Permissions {
        network: vec![
            "$server".into(),
            "*.sndcdn.com".into(),
            "api.example.com".into(),
        ],
        ..Permissions::default()
    };
    assert!(permissions.allows("music.home.test", Some("music.home.test")));
    assert!(!permissions.allows("music.home.test", None));
    assert!(!permissions.allows("evil.test", Some("music.home.test")));
    assert!(permissions.allows("cf-media.sndcdn.com", None));
    assert!(permissions.allows("sndcdn.com", None));
    assert!(!permissions.allows("notsndcdn.com", None));
    assert!(permissions.allows("API.example.com.", None));
    assert!(!permissions.allows("www.api.example.com", None));
}

#[test]
fn a_listed_host_may_not_be_an_address() {
    for address in ["127.0.0.1", "169.254.169.254.", "[::1]", "::1", "0.0.0.0"] {
        let manifest = SUBSONIC.replace(
            "network = [\"$server\"]",
            &format!("network = [\"{address}\"]"),
        );
        assert!(
            matches!(
                Manifest::parse(&manifest),
                Err(ManifestError::NamesAddress(_))
            ),
            "{address} is an address, not a host"
        );
    }
    let named = SUBSONIC.replace(
        "network = [\"$server\"]",
        "network = [\"$server\", \"*.sndcdn.com\"]",
    );
    assert!(Manifest::parse(&named).is_ok());
}

#[test]
fn a_grant_marker_is_not_a_host() {
    for marker in ["$library:read", "$playback:control", "$audio:read", "$typo"] {
        let manifest = SUBSONIC.replace(
            "network = [\"$server\"]",
            &format!("network = [\"{marker}\"]"),
        );
        assert!(
            matches!(
                Manifest::parse(&manifest),
                Err(ManifestError::ReservedHost(_))
            ),
            "{marker} is a marker, not a host"
        );
    }
}

const LIGHTS: &str = r#"
        id = "lights"
        name = "Lights"
        version = "0.1.0"
        api = "0.2"

        [permissions]
        network = ["$server"]

        [integration]
        server = "url"
        listens = ["playback", "audio"]

        [[integration.field]]
        key = "url"
        label = "Address"
        kind = "url"
        default = "ws://127.0.0.1:12345"
        required = true

        [[integration.field]]
        key = "mode"
        label = "Follow"
        kind = "choice"
        options = [{ value = "beat", label = "The beat" }, { value = "level", label = "The loudness" }]
    "#;

#[test]
fn a_phone_default_and_an_audio_switch_are_read_and_checked() {
    let switched = LIGHTS
            .replace(
                "options = [{ value = \"beat\", label = \"The beat\" }, { value = \"level\", label = \"The loudness\" }]",
                "options = [{ value = \"beat\", label = \"The beat\" }, { value = \"level\", label = \"The loudness\" }]\n        default = \"beat\"\n        default-phone = \"level\"",
            )
            .replace("listens = [\"playback\", \"audio\"]", "listens = [\"playback\", \"audio\"]\n        audio-if = { field = \"mode\", values = [\"beat\"] }");
    let manifest = Manifest::parse(&switched).expect("a phone default and an audio switch");
    let integration = manifest.integration.as_ref().expect("an integration");
    let mode = &integration.fields[1];
    assert_eq!(mode.default_phone.as_deref(), Some("level"));
    // Tests run on a computer, which takes the plain default.
    assert_eq!(mode.default_here().map(String::as_str), Some("beat"));

    let audio_if = integration.audio_if.as_ref().expect("an audio switch");
    assert!(audio_if.holds(&[("mode".into(), "beat".into())]));
    assert!(!audio_if.holds(&[("mode".into(), "level".into())]));

    let unknown = switched.replace("field = \"mode\"", "field = \"colour\"");
    assert!(matches!(
        Manifest::parse(&unknown),
        Err(ManifestError::BadAudioIf(_))
    ));
    let foreign = switched.replace("values = [\"beat\"]", "values = [\"rainbow\"]");
    assert!(matches!(
        Manifest::parse(&foreign),
        Err(ManifestError::BadAudioIf(_))
    ));
    let bad_phone = switched.replace("default-phone = \"level\"", "default-phone = \"rainbow\"");
    assert!(matches!(
        Manifest::parse(&bad_phone),
        Err(ManifestError::BadDefault(_))
    ));
}

#[test]
fn an_integration_reads_its_fields_and_names_its_server() {
    let manifest = Manifest::parse(LIGHTS).expect("an integration manifest");
    assert!(manifest.is_integration());
    let integration = manifest.integration.expect("integration");
    assert_eq!(integration.fields.len(), 2);
    assert!(integration.listens_to(Listen::Playback));
    assert!(integration.listens_to(Listen::Audio));
    assert_eq!(integration.tick_ms, 1_000, "a second unless it says");
    assert!(!manifest.permissions.controls_playback());
    let remote = Manifest::parse(&LIGHTS.replace(
        "network = [\"$server\"]",
        "network = [\"$server\"]\nplayback = \"control\"",
    ))
    .expect("an integration may ask to control playback");
    assert!(remote.permissions.controls_playback());
    assert!(!remote.permissions.reads_library());
    let stats = Manifest::parse(&LIGHTS.replace(
        "network = [\"$server\"]",
        "network = [\"$server\"]\nlibrary = \"read\"",
    ))
    .expect("an integration may ask to read the library");
    assert!(stats.permissions.reads_library());
    assert!(!stats.permissions.reads_audio());
    assert!(!stats.permissions.keeps_storage());
    let mixer = Manifest::parse(&LIGHTS.replace(
        "network = [\"$server\"]",
        "network = [\"$server\"]\naudio = \"read\"\nstorage = \"own\"",
    ))
    .expect("an integration may ask to read audio and keep a store");
    assert!(mixer.permissions.reads_audio());
    assert!(mixer.permissions.keeps_storage());
    assert_eq!(integration.fields[0].kind, FieldKind::Url);
    assert_eq!(integration.fields[1].options[1].value, "level");
    let answers = vec![
        ("mode".to_string(), "beat".to_string()),
        ("url".to_string(), "ws://127.0.0.1:12345".to_string()),
    ];
    assert_eq!(integration.server_url(&answers), "ws://127.0.0.1:12345");
    assert_eq!(integration.server_url(&[]), "");
}

#[test]
fn controls_are_off_unless_the_manifest_asks_for_them() {
    let plain = Manifest::parse(LIGHTS).expect("manifest");
    assert!(!plain.integration.expect("integration").controls);
    let shown = LIGHTS.replace("listens = ", "controls = true\n        listens = ");
    let manifest = Manifest::parse(&shown).expect("manifest");
    assert!(manifest.integration.expect("integration").controls);
}

#[test]
fn a_source_manifest_is_no_integration() {
    assert!(
        !Manifest::parse(SUBSONIC)
            .expect("subsonic")
            .is_integration()
    );
}

#[test]
fn an_integration_is_refused_where_its_fields_do_not_add_up() {
    let both = format!("{LIGHTS}\n[[service]]\nid = \"lights\"\n");
    assert!(matches!(
        Manifest::parse(&both),
        Err(ManifestError::SourceAndIntegration)
    ));
    let twice = LIGHTS.replace("key = \"mode\"", "key = \"url\"");
    assert!(matches!(
        Manifest::parse(&twice),
        Err(ManifestError::DuplicateField(key)) if key == "url"
    ));
    let no_server = LIGHTS.replace("server = \"url\"", "server = \"mode\"");
    assert!(matches!(
        Manifest::parse(&no_server),
        Err(ManifestError::NoServerField(key)) if key == "mode"
    ));
    let no_options = LIGHTS.replace(
            "options = [{ value = \"beat\", label = \"The beat\" }, { value = \"level\", label = \"The loudness\" }]",
            "",
        );
    assert!(matches!(
        Manifest::parse(&no_options),
        Err(ManifestError::NoOptions(key)) if key == "mode"
    ));
    let panel = format!(
        "{LIGHTS}\n[[integration.panel]]\nid = \"near\"\ntitle = \"Nearby\"\nplaces = [\"album\", \"artist\"]\n"
    );
    let parsed = Manifest::parse(&panel).expect("a panel");
    let near = &parsed.integration.expect("integration").panels[0];
    assert_eq!(near.places, [PanelPlace::Album, PanelPlace::Artist]);
    let tab = Manifest::parse(&panel.replace(
        "places = [\"album\", \"artist\"]",
        "places = [\"now-playing\"]",
    ))
    .expect("a tab");
    assert_eq!(
        tab.integration.expect("integration").panels[0].places,
        [PanelPlace::NowPlaying]
    );
    assert!(matches!(
        Manifest::parse(&format!("{panel}\n[[integration.panel]]\nid = \"near\"\ntitle = \"x\"\nplaces = [\"album\"]\n")),
        Err(ManifestError::DuplicatePanel(id)) if id == "near"
    ));
    assert!(matches!(
        Manifest::parse(&panel.replace("places = [\"album\", \"artist\"]", "places = []")),
        Err(ManifestError::PanelWithoutPlace(id)) if id == "near"
    ));
    let actions = format!(
        "{LIGHTS}\n[[integration.action]]\nid = \"party\"\nlabel = \"Party\"\nplaces = [\"palette\"]\n"
    );
    let parsed = Manifest::parse(&actions).expect("an action");
    let party = &parsed.integration.expect("integration").actions[0];
    assert_eq!(party.places, [ActionPlace::Palette]);
    assert_eq!(party.ask, None);
    let twice = format!(
        "{actions}\n[[integration.action]]\nid = \"party\"\nlabel = \"Again\"\nplaces = [\"track\"]\n"
    );
    assert!(matches!(
        Manifest::parse(&twice),
        Err(ManifestError::DuplicateAction(id)) if id == "party"
    ));
    let nowhere = actions.replace("places = [\"palette\"]", "places = []");
    assert!(matches!(
        Manifest::parse(&nowhere),
        Err(ManifestError::ActionWithoutPlace(id)) if id == "party"
    ));
    assert!(matches!(
        Manifest::parse(&format!("{actions}\n[[integration.action]]\nid = \"quiet\"\nlabel = \" \"\nplaces = [\"palette\"]\n")),
        Err(ManifestError::BlankAction(id)) if id == "quiet"
    ));
    let fast = LIGHTS.replace("server = \"url\"", "server = \"url\"\ntick-ms = 20");
    assert!(matches!(
        Manifest::parse(&fast),
        Err(ManifestError::TickTooShort(20))
    ));
    let source_driving = SUBSONIC.replace(
        "network = [\"$server\"]",
        "network = [\"$server\"]\nplayback = \"control\"",
    );
    assert!(matches!(
        Manifest::parse(&source_driving),
        Err(ManifestError::SourceControlsPlayback)
    ));
    let source_reading = SUBSONIC.replace(
        "network = [\"$server\"]",
        "network = [\"$server\"]\nlibrary = \"read\"",
    );
    assert!(matches!(
        Manifest::parse(&source_reading),
        Err(ManifestError::SourceReadsLibrary)
    ));
    let source_listening = SUBSONIC.replace(
        "network = [\"$server\"]",
        "network = [\"$server\"]\naudio = \"read\"",
    );
    assert!(matches!(
        Manifest::parse(&source_listening),
        Err(ManifestError::SourceReadsAudio)
    ));
    let source_storing = SUBSONIC.replace(
        "network = [\"$server\"]",
        "network = [\"$server\"]\nstorage = \"own\"",
    );
    assert!(matches!(
        Manifest::parse(&source_storing),
        Err(ManifestError::SourceKeepsStorage)
    ));
    let reserved = LIGHTS.replace("key = \"mode\"", "key = \"$enabled\"");
    assert!(matches!(
        Manifest::parse(&reserved),
        Err(ManifestError::ReservedField(key)) if key == "$enabled"
    ));
    let unknown = LIGHTS.replace("required = true", "required = true\nsecret = true");
    assert!(matches!(
        Manifest::parse(&unknown),
        Err(ManifestError::Parse(_))
    ));
}

fn integration_with(extra: &str, field: &str) -> String {
    format!(
        "id = \"lights\"\nname = \"Lights\"\nversion = \"0.1.0\"\napi = \"0.2\"\n\
             [permissions]\nnetwork = [\"$server\"]\n{extra}\
             [integration]\nserver = \"url\"\n\
             [[integration.field]]\nkey = \"url\"\nlabel = \"Address\"\nkind = \"url\"\n\
             [[integration.field]]\n{field}\n"
    )
}

#[test]
fn an_integration_field_has_to_make_sense() {
    let parse = |field: &str| Manifest::parse(&integration_with("", field));
    assert!(parse("key = \"mode\"\nlabel = \"Mode\"\nkind = \"choice\"\noptions = [{ value = \"a\", label = \"A\" }]\ndefault = \"a\"").is_ok());
    assert!(matches!(
        parse("key = \" \"\nlabel = \"Mode\""),
        Err(ManifestError::BlankField)
    ));
    assert!(matches!(
        parse("key = \"$enabled\"\nlabel = \"On\""),
        Err(ManifestError::ReservedField(_))
    ));
    assert!(matches!(
        parse("key = \"mode\"\nlabel = \"Mode\"\noptions = [{ value = \"a\", label = \"A\" }]"),
        Err(ManifestError::OptionsOutsideChoice(_))
    ));
    assert!(matches!(
        parse(
            "key = \"mode\"\nlabel = \"Mode\"\nkind = \"choice\"\noptions = [{ value = \"a\", label = \"A\" }, { value = \"a\", label = \"B\" }]"
        ),
        Err(ManifestError::DuplicateOption(_))
    ));
    assert!(matches!(
        parse("key = \"token\"\nlabel = \"Token\"\nkind = \"secret\"\ndefault = \"hunter2\""),
        Err(ManifestError::SecretDefault(_))
    ));
    assert!(matches!(
        parse("key = \"on\"\nlabel = \"On\"\nkind = \"toggle\"\ndefault = \"yes\""),
        Err(ManifestError::BadDefault(_))
    ));
    assert!(matches!(
        parse(
            "key = \"mode\"\nlabel = \"Mode\"\nkind = \"choice\"\noptions = [{ value = \"a\", label = \"A\" }]\ndefault = \"b\""
        ),
        Err(ManifestError::BadDefault(_))
    ));
}

#[test]
fn an_integration_may_not_read_folders_or_reach_a_server_it_has_no_field_for() {
    let field = "key = \"note\"\nlabel = \"Note\"";
    assert!(matches!(
        Manifest::parse(&integration_with("folders = \"read\"\n", field)),
        Err(ManifestError::IntegrationReadsFolders)
    ));
    let serverless = integration_with("", field).replace("server = \"url\"\n", "");
    assert!(matches!(
        Manifest::parse(&serverless),
        Err(ManifestError::NoServer)
    ));
}

#[test]
fn an_id_that_could_name_another_path_is_refused() {
    for id in ["../up", "a/b", ".hidden", "with space"] {
        let text = integration_with("", "key = \"note\"\nlabel = \"Note\"")
            .replace("id = \"lights\"", &format!("id = \"{id}\""));
        assert!(
            matches!(Manifest::parse(&text), Err(ManifestError::BadId(_))),
            "{id}"
        );
    }
}
