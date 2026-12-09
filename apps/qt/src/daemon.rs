//! The one connection to kopuzd, as a QML singleton. It starts the daemon when nothing answers,
//! forwards every event as protobuf JSON, and tells QML where the local endpoint for calls and
//! covers lives. All state is kept in QML (`Store.qml`); this side only moves bytes.

use std::pin::Pin;

use cxx_qt::{CxxQtThread, Threading as _};
use cxx_qt_lib::QString;
use futures_util::StreamExt as _;

use crate::link::{Link, link, to_json};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, connected)]
        #[qproperty(QString, status)]
        #[qproperty(QString, base)]
        #[qproperty(QString, page)]
        type Daemon = super::DaemonRust;

        /// One event from the daemon's stream, as protobuf JSON.
        #[qsignal]
        fn received(self: Pin<&mut Daemon>, json: QString);

        /// A label from the shared Fluent catalogs; `args` is a JSON object of its arguments.
        #[qinvokable]
        fn t(self: &Daemon, key: &QString, args: &QString) -> QString;
    }

    impl cxx_qt::Threading for Daemon {}
    impl cxx_qt::Initialize for Daemon {}
}

#[derive(Default)]
pub struct DaemonRust {
    connected: bool,
    status: QString,
    base: QString,
    /// Where the window opens, from `--page`: a section, and optionally `nowplaying`, `queue` or
    /// `lyrics`, comma separated.
    page: QString,
}

impl cxx_qt::Initialize for qobject::Daemon {
    fn initialize(mut self: Pin<&mut Self>) {
        let mut args = std::env::args().skip_while(|arg| arg != "--page").skip(1);
        if let Some(page) = args.next() {
            self.as_mut().set_page(QString::from(page));
        }
        let Some(link) = link() else {
            return;
        };
        let thread = self.qt_thread();
        link.runtime.spawn(async move {
            match crate::server::start(link).await {
                Ok(base) => {
                    let base = QString::from(base);
                    queue(&thread, move |mut daemon| daemon.as_mut().set_base(base));
                }
                Err(error) => tracing::error!(%error, "could not open the local endpoint"),
            }
            follow(link, thread).await;
        });
    }
}

fn queue(
    thread: &CxxQtThread<qobject::Daemon>,
    update: impl FnOnce(Pin<&mut qobject::Daemon>) + Send + 'static,
) {
    if thread.queue(update).is_err() {
        tracing::debug!("the Daemon object is gone");
    }
}

/// Start kopuzd if it is not answering, then forward events until the stream ends; then again.
async fn follow(link: &'static Link, thread: CxxQtThread<qobject::Daemon>) {
    loop {
        let answers = || async { link.call("GetStatus", "{}").await.is_ok() };
        if let Err(reason) = client::launch::start(link.socket.clone(), answers).await {
            report(&thread, false, &reason);
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            continue;
        }
        let mut events = match link.stream("Subscribe", "{}").await {
            Ok(events) => events,
            Err(failure) => {
                report(&thread, false, &failure.message);
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                continue;
            }
        };
        report(&thread, true, "");
        while let Some(envelope) = events.next().await {
            match envelope {
                Ok(envelope) => {
                    let Some(event) = envelope.get_field_by_name("event") else {
                        continue;
                    };
                    let prost_reflect::Value::Message(event) = event.as_ref() else {
                        continue;
                    };
                    let json = QString::from(to_json(event));
                    queue(&thread, move |mut daemon| daemon.as_mut().received(json));
                }
                Err(status) => {
                    tracing::debug!(%status, "the event stream ended");
                    break;
                }
            }
        }
        report(&thread, false, "kopuzd closed the connection");
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

fn report(thread: &CxxQtThread<qobject::Daemon>, connected: bool, status: &str) {
    let status = QString::from(status);
    queue(thread, move |mut daemon| {
        daemon.as_mut().set_connected(connected);
        daemon.as_mut().set_status(status);
    });
}

impl qobject::Daemon {
    fn t(&self, key: &QString, args: &QString) -> QString {
        let key = key.to_string();
        let args = args.to_string();
        let parsed = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&args)
            .unwrap_or_default();
        if parsed.is_empty() {
            return QString::from(i18n::t(&key));
        }
        let values: Vec<(&str, fluent_bundle::FluentValue<'_>)> = parsed
            .iter()
            .map(|(name, value)| {
                let value = match value {
                    serde_json::Value::Number(number) => {
                        fluent_bundle::FluentValue::from(number.as_f64().unwrap_or_default())
                    }
                    serde_json::Value::String(text) => {
                        fluent_bundle::FluentValue::from(text.as_str())
                    }
                    other => fluent_bundle::FluentValue::from(other.to_string()),
                };
                (name.as_str(), value)
            })
            .collect();
        QString::from(i18n::t_with(&key, &values))
    }
}
