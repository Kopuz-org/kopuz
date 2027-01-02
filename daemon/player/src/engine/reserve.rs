//! Holds an ALSA card through the `org.freedesktop.ReserveDevice1` D-Bus protocol,
//! which PipeWire (WirePlumber) and PulseAudio both follow: whoever owns the card's
//! bus name may open the card, and dropping the name hands the card back.

use std::time::Duration;

use zbus::blocking::{Connection, connection::Builder};
use zbus::fdo::{RequestNameFlags, RequestNameReply};

/// WirePlumber holds cards at -20 and PulseAudio at 0; each yields to a higher number.
const PRIORITY: i32 = 10;
/// A sound server that never answers must not hang playback.
const TIMEOUT: Duration = Duration::from_secs(2);

/// What others see on the bus while Kopuz holds the card.
struct Reserved;

#[zbus::interface(name = "org.freedesktop.ReserveDevice1")]
impl Reserved {
    /// Another program wants the card: refused, since pausing already gives it back.
    fn request_release(&self, _priority: i32) -> bool {
        false
    }

    #[zbus(property)]
    fn priority(&self) -> i32 {
        PRIORITY
    }

    #[zbus(property)]
    fn application_name(&self) -> &str {
        "Kopuz"
    }

    #[zbus(property)]
    fn application_device_name(&self) -> &str {
        ""
    }
}

/// The card is ours until this is dropped.
pub(super) struct CardReservation {
    pub(super) card: u32,
    name: String,
    connection: Connection,
}

impl CardReservation {
    pub(super) fn acquire(card: u32) -> zbus::Result<Self> {
        let name = format!("org.freedesktop.ReserveDevice1.Audio{card}");
        let path = format!("/org/freedesktop/ReserveDevice1/Audio{card}");
        let connection = Builder::session()?
            .method_timeout(TIMEOUT)
            .serve_at(path.as_str(), Reserved)?
            .build()?;

        let free = RequestNameFlags::DoNotQueue.into();
        match connection.request_name_with_flags(name.as_str(), free) {
            Err(zbus::Error::NameTaken) => {
                let released: bool = connection
                    .call_method(
                        Some(name.as_str()),
                        path.as_str(),
                        Some("org.freedesktop.ReserveDevice1"),
                        "RequestRelease",
                        &PRIORITY,
                    )?
                    .body()
                    .deserialize()?;
                if !released {
                    return Err(zbus::Error::NameTaken);
                }
                let replace = RequestNameFlags::DoNotQueue | RequestNameFlags::ReplaceExisting;
                connection.request_name_with_flags(name.as_str(), replace)?;
            }
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
            Ok(_) => return Err(zbus::Error::NameTaken),
            Err(error) => return Err(error),
        }
        tracing::info!(card, "reserved the sound card");
        Ok(Self {
            card,
            name,
            connection,
        })
    }
}

impl Drop for CardReservation {
    fn drop(&mut self) {
        match self.connection.release_name(self.name.as_str()) {
            Ok(_) => tracing::info!(card = self.card, "gave the sound card back"),
            Err(error) => tracing::warn!(card = self.card, %error, "could not release the card"),
        }
    }
}
