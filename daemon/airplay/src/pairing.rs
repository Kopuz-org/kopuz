//! HAP pairing on the control connection. A receiver that lets anyone play gets transient
//! pair-setup with the fixed PIN 3939; one that asks for a PIN once is paired with it through
//! [`Pairing`] into [`Credentials`], and every later connection proves those with pair-verify.
//! Either way the result is a secret the control channel's keys come from.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use ring::agreement::{self, EphemeralPrivateKey, X25519};
use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};

use crate::CHANGED;
use crate::crypto::{self, Key};
use crate::discovery::Device;
use crate::rtsp::{Connection, OCTET_STREAM, Request};
use crate::srp;
use crate::tlv::{self, Items};

const TRANSIENT_PIN: &str = "3939";

/// What a paired receiver and this sender know of each other: the receiver's identifier and
/// long-term public key, and this sender's identifier and long-term signing key. Stored as
/// text by the caller (`Display` / `FromStr`, the four hex fields pyatv uses).
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    receiver_key: [u8; 32],
    seed: [u8; 32],
    receiver_id: Vec<u8>,
    client_id: Vec<u8>,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("receiver_id", &String::from_utf8_lossy(&self.receiver_id))
            .field("client_id", &String::from_utf8_lossy(&self.client_id))
            .finish_non_exhaustive()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return Err("credentials are not hex".to_string());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| "credentials are not hex".to_string())
}

impl fmt::Display for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}:{}",
            hex(&self.receiver_key),
            hex(&self.seed),
            hex(&self.receiver_id),
            hex(&self.client_id)
        )
    }
}

impl FromStr for Credentials {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let fields: Vec<&str> = text.trim().split(':').collect();
        let [receiver_key, seed, receiver_id, client_id] = fields[..] else {
            return Err("credentials have four fields".to_string());
        };
        let key = |field: &str| -> Result<[u8; 32], String> {
            unhex(field)?
                .try_into()
                .map_err(|_| "a credentials key is not 32 bytes".to_string())
        };
        let credentials = Self {
            receiver_key: key(receiver_key)?,
            seed: key(seed)?,
            receiver_id: unhex(receiver_id)?,
            client_id: unhex(client_id)?,
        };
        if credentials.receiver_id.is_empty() || credentials.client_id.is_empty() {
            return Err("credentials name no receiver or sender".to_string());
        }
        Ok(credentials)
    }
}

fn signing_key(seed: &[u8; 32]) -> Result<Ed25519KeyPair, String> {
    Ed25519KeyPair::from_seed_unchecked(seed).map_err(|_| "a signing key is invalid".to_string())
}

fn verify_signature(key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), String> {
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message, signature)
        .map_err(|_| "the receiver's signature does not verify".to_string())
}

/// `version` is the `X-Apple-HKP` header: 3 for a stored pairing, 4 for a transient one.
async fn post(
    connection: &mut Connection,
    path: &str,
    version: u8,
    items: &[(u8, &[u8])],
) -> Result<Items, String> {
    let response = connection
        .exchange(
            Request::new("POST", path)
                .http()
                .header("X-Apple-HKP", version)
                .body(OCTET_STREAM, tlv::encode(items)),
        )
        .await?;
    let items = Items::decode(&response.body)?;
    items.check(path)?;
    Ok(items)
}

async fn pin_start(connection: &mut Connection, version: u8) -> Result<(), String> {
    connection
        .exchange(
            Request::new("POST", "/pair-pin-start")
                .http()
                .header("X-Apple-HKP", version),
        )
        .await
        .map(drop)
}

/// SRP from M1 to M4; returns the shared key K.
async fn setup_srp(
    connection: &mut Connection,
    version: u8,
    flags: &[u8],
    pin: &str,
) -> Result<srp::Answer, String> {
    let mut first: Vec<(u8, &[u8])> = vec![(tlv::METHOD, &[0]), (tlv::STATE, &[1])];
    if !flags.is_empty() {
        first.push((tlv::FLAGS, flags));
    }
    let m2 = post(connection, "/pair-setup", version, &first).await?;
    let salt = m2.require(tlv::SALT, "pair-setup M2")?.to_vec();
    let server = m2.require(tlv::PUBLIC_KEY, "pair-setup M2")?.to_vec();
    finish_srp(connection, version, &salt, &server, pin).await
}

async fn finish_srp(
    connection: &mut Connection,
    version: u8,
    salt: &[u8],
    server: &[u8],
    pin: &str,
) -> Result<srp::Answer, String> {
    let (salt, server, pin) = (salt.to_vec(), server.to_vec(), pin.to_string());
    let answer = tokio::task::spawn_blocking(move || {
        let client = srp::Client::new(&crypto::random::<32>()?);
        client.answer(&salt, &server, &pin)
    })
    .await
    .map_err(|error| format!("SRP computation failed: {error}"))??;
    let m4 = post(
        connection,
        "/pair-setup",
        version,
        &[
            (tlv::STATE, &[3]),
            (tlv::PUBLIC_KEY, &answer.public),
            (tlv::PROOF, &answer.proof),
        ],
    )
    .await?;
    answer.verify(m4.require(tlv::PROOF, "pair-setup M4")?)?;
    Ok(answer)
}

/// Transient pair-setup; returns the shared secret.
pub(crate) async fn transient(connection: &mut Connection) -> Result<Vec<u8>, String> {
    pin_start(connection, 4).await?;
    let answer = setup_srp(connection, 4, &[tlv::TRANSIENT], TRANSIENT_PIN).await?;
    Ok(answer.key)
}

/// Pair-verify with stored credentials; returns the shared secret.
pub(crate) async fn verify(
    connection: &mut Connection,
    credentials: &Credentials,
) -> Result<Vec<u8>, String> {
    let rng = SystemRandom::new();
    let private = EphemeralPrivateKey::generate(&X25519, &rng)
        .map_err(|_| "no key agreement key".to_string())?;
    let public = private
        .compute_public_key()
        .map_err(|_| "no key agreement key".to_string())?;
    let public = public.as_ref().to_vec();
    let m2 = post(
        connection,
        "/pair-verify",
        3,
        &[(tlv::STATE, &[1]), (tlv::PUBLIC_KEY, &public)],
    )
    .await?;
    let theirs = m2.require(tlv::PUBLIC_KEY, "pair-verify M2")?.to_vec();
    let shared = agreement::agree_ephemeral(
        private,
        &agreement::UnparsedPublicKey::new(&X25519, &theirs),
        |secret| secret.to_vec(),
    )
    .map_err(|_| "the receiver's key agreement key is invalid".to_string())?;
    let session = Key::new(&crypto::derive(
        "Pair-Verify-Encrypt-Salt",
        "Pair-Verify-Encrypt-Info",
        &shared,
    ))?;
    let inner = session.open(
        crypto::label(b"PV-Msg02"),
        &[],
        m2.require(tlv::ENCRYPTED_DATA, "pair-verify M2")?,
    )?;
    let inner = Items::decode(&inner)?;
    let id = inner.require(tlv::IDENTIFIER, "pair-verify M2")?;
    if id != credentials.receiver_id {
        return Err(format!("{CHANGED}: it answers with another identity"));
    }
    verify_signature(
        &credentials.receiver_key,
        &[&theirs[..], id, &public].concat(),
        inner.require(tlv::SIGNATURE, "pair-verify M2")?,
    )
    .map_err(|_| format!("{CHANGED}: it signs with another key"))?;
    let signature = signing_key(&credentials.seed)?
        .sign(&[&public[..], &credentials.client_id, &theirs[..]].concat());
    let proof = tlv::encode(&[
        (tlv::IDENTIFIER, &credentials.client_id),
        (tlv::SIGNATURE, signature.as_ref()),
    ]);
    post(
        connection,
        "/pair-verify",
        3,
        &[
            (tlv::STATE, &[3]),
            (
                tlv::ENCRYPTED_DATA,
                &session.seal(crypto::label(b"PV-Msg03"), &[], &proof),
            ),
        ],
    )
    .await?;
    Ok(shared)
}

/// Pairs with a receiver that asks for a PIN: [`Pairing::start`] has it show one, and
/// [`Pairing::finish`] with that PIN returns credentials for every later connection.
pub struct Pairing {
    connection: Connection,
    salt: Vec<u8>,
    server: Vec<u8>,
}

impl Pairing {
    pub async fn start(device: &Device) -> Result<Self, String> {
        let mut connection = Connection::connect(device.address, Duration::from_secs(10)).await?;
        pin_start(&mut connection, 3).await?;
        let m2 = post(
            &mut connection,
            "/pair-setup",
            3,
            &[(tlv::METHOD, &[0]), (tlv::STATE, &[1])],
        )
        .await?;
        Ok(Self {
            salt: m2.require(tlv::SALT, "pair-setup M2")?.to_vec(),
            server: m2.require(tlv::PUBLIC_KEY, "pair-setup M2")?.to_vec(),
            connection,
        })
    }

    pub async fn finish(mut self, pin: &str) -> Result<Credentials, String> {
        let connection = &mut self.connection;
        let answer = finish_srp(connection, 3, &self.salt, &self.server, pin.trim()).await?;
        let seed = crypto::random::<32>()?;
        let signer = signing_key(&seed)?;
        let client_id = uuid::Uuid::new_v4()
            .hyphenated()
            .to_string()
            .to_uppercase()
            .into_bytes();
        let ours = crypto::derive(
            "Pair-Setup-Controller-Sign-Salt",
            "Pair-Setup-Controller-Sign-Info",
            &answer.key,
        );
        let public = signer.public_key().as_ref().to_vec();
        let signature = signer.sign(&[&ours[..], &client_id, &public].concat());
        let session = Key::new(&crypto::derive(
            "Pair-Setup-Encrypt-Salt",
            "Pair-Setup-Encrypt-Info",
            &answer.key,
        ))?;
        let inner = tlv::encode(&[
            (tlv::IDENTIFIER, &client_id),
            (tlv::PUBLIC_KEY, &public),
            (tlv::SIGNATURE, signature.as_ref()),
        ]);
        let m6 = post(
            connection,
            "/pair-setup",
            3,
            &[
                (tlv::STATE, &[5]),
                (
                    tlv::ENCRYPTED_DATA,
                    &session.seal(crypto::label(b"PS-Msg05"), &[], &inner),
                ),
            ],
        )
        .await?;
        let inner = session.open(
            crypto::label(b"PS-Msg06"),
            &[],
            m6.require(tlv::ENCRYPTED_DATA, "pair-setup M6")?,
        )?;
        let inner = Items::decode(&inner)?;
        let receiver_id = inner.require(tlv::IDENTIFIER, "pair-setup M6")?.to_vec();
        if receiver_id.is_empty() {
            return Err("pair-setup M6 has an empty receiver identifier".to_string());
        }
        let receiver_key: [u8; 32] = inner
            .require(tlv::PUBLIC_KEY, "pair-setup M6")?
            .try_into()
            .map_err(|_| "the receiver's long-term key is not 32 bytes".to_string())?;
        let theirs = crypto::derive(
            "Pair-Setup-Accessory-Sign-Salt",
            "Pair-Setup-Accessory-Sign-Info",
            &answer.key,
        );
        verify_signature(
            &receiver_key,
            &[&theirs[..], &receiver_id, &receiver_key].concat(),
            inner.require(tlv::SIGNATURE, "pair-setup M6")?,
        )?;
        Ok(Credentials {
            receiver_key,
            seed,
            receiver_id,
            client_id,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn credentials() -> Credentials {
        Credentials {
            receiver_key: [1; 32],
            seed: [2; 32],
            receiver_id: b"7E:97:5C:5B:5C:2A".to_vec(),
            client_id: b"C0FFEE00-0000-4000-8000-000000000000".to_vec(),
        }
    }

    #[test]
    fn credentials_round_trip_through_text() {
        let credentials = credentials();
        let text = credentials.to_string();
        assert_eq!(text.split(':').count(), 4);
        assert_eq!(text.parse::<Credentials>().unwrap(), credentials);
    }

    #[test]
    fn credentials_text_from_pyatv_parses() {
        let text = format!(
            "{}:{}:{}:{}",
            "ab".repeat(32),
            "cd".repeat(32),
            hex(b"receiver"),
            hex(b"client")
        );
        let credentials: Credentials = text.parse().unwrap();
        assert_eq!(credentials.receiver_id, b"receiver");
        assert_eq!(credentials.receiver_key, [0xab; 32]);
    }

    #[test]
    fn malformed_credentials_are_refused() {
        for text in [
            "",
            "aa:bb",
            "zz:zz:zz:zz",
            &format!("{}:{}:{}:{}", "ab".repeat(31), "cd".repeat(32), "01", "02"),
            &format!("{}:{}::{}", "ab".repeat(32), "cd".repeat(32), "02"),
        ] {
            assert!(text.parse::<Credentials>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn debug_output_leaves_the_keys_out() {
        let shown = format!("{:?}", credentials());
        assert!(!shown.contains("seed"), "{shown}");
        assert!(shown.contains("7E:97"), "{shown}");
    }
}
