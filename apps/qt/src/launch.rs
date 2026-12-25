use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Default, Serialize)]
pub struct Launch {
    pub offline: bool,
    pub route: Option<String>,
    pub links: Vec<String>,
    pub files: Vec<String>,
    #[serde(skip)]
    pub page: String,
}

impl Launch {
    pub fn parse(args: impl IntoIterator<Item = OsString>, cwd: &Path) -> Self {
        let mut launch = Self::default();
        let mut literal = false;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if !literal {
                let text = arg.to_string_lossy();
                match text.as_ref() {
                    "--" => literal = true,
                    "--offline" => launch.offline = true,
                    "--page" => {
                        launch.page = args
                            .next()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    }
                    _ if text.starts_with('-') => tracing::warn!("unknown option ignored"),
                    _ if starts(&text, "kopuz://") || starts(&text, "https://kopuz.moe/") => {
                        launch.links.push(text.into_owned());
                    }
                    _ if starts(&text, "file://") => {
                        if let Some(path) = url::Url::parse(&text)
                            .ok()
                            .and_then(|url| url.to_file_path().ok())
                        {
                            launch.push_file(path);
                        }
                    }
                    _ => launch.push_file(cwd.join(arg)),
                }
            } else {
                launch.push_file(cwd.join(arg));
            }
        }
        launch
    }

    fn push_file(&mut self, path: PathBuf) {
        if path.is_file() {
            let path = path.canonicalize().unwrap_or(path);
            if let Some(value) = path.to_str() {
                self.files.push(value.to_owned());
            }
        }
    }
}

fn starts(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|part| part.eq_ignore_ascii_case(prefix))
}

pub fn current() -> &'static Launch {
    static LAUNCH: std::sync::OnceLock<Launch> = std::sync::OnceLock::new();
    LAUNCH.get_or_init(|| {
        let mut launch = Launch::parse(
            std::env::args_os().skip(1),
            &std::env::current_dir().unwrap_or_default(),
        );
        launch.route = std::env::var("KOPUZ_ROUTE").ok();
        launch
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_orders_files_and_stops_parsing_options() {
        let dir = std::env::temp_dir().join(format!("kopuz-qt-args-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let plain = dir.join("a b.wav");
        let dashed = dir.join("--offline");
        std::fs::write(&plain, []).unwrap();
        std::fs::write(&dashed, []).unwrap();
        let url = url::Url::from_file_path(&plain).unwrap();
        let open = Launch::parse(
            [
                "--unknown",
                "--page",
                "home",
                "KoPuZ://album/x",
                url.as_str(),
                "a b.wav",
                "--",
                "--offline",
            ]
            .map(OsString::from),
            &dir,
        );
        assert_eq!(open.page, "home");
        assert_eq!(open.links, ["KoPuZ://album/x"]);
        assert!(!open.offline);
        assert_eq!(
            open.files,
            [&plain, &plain, &dashed].map(|p| p
                .canonicalize()
                .unwrap()
                .to_string_lossy()
                .into_owned())
        );
        assert!(Launch::parse([OsString::from("--offline")], &dir).offline);
        std::fs::remove_file(plain).unwrap();
        std::fs::remove_file(dashed).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
