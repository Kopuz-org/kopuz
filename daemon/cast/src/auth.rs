//! Device authentication, before a receiver is asked to launch anything or told where the
//! stream is. The receiver signs a fresh nonce followed by the certificate it presented in the
//! TLS handshake, with a key whose certificate chains to one of Google's Cast roots: it proves
//! it is a certified Cast device and that this TLS connection is its own.
//!
//! This follows Open Screen's sender, `cast/sender/channel/cast_auth_util.cc` and
//! `cast/common/certificate/cast_cert_validator.cc` at the revision named in `roots/README.md`,
//! with these differences:
//! - The nonce must come back. Open Screen accepts a reply without it by default.
//! - No grace period for long-lived device chains past their expiry: Open Screen verifies those
//!   at an earlier date (b/416790717). Chromecast (2nd gen) and Chromecast Audio, whose
//!   intermediates expired on 2025-03-09, are refused.
//! - Revocation is not checked. Open Screen checks a CRL only when the reply carries one and
//!   does not require it; Kopuz embeds no CRL root and ignores the field. A revoked device
//!   certificate that still chains and has not expired is accepted.

use std::time::Duration;

use ring::rand::{SecureRandom as _, SystemRandom};
use rustls::pki_types::{
    AlgorithmIdentifier, CertificateDer, InvalidSignature, SignatureVerificationAlgorithm,
    UnixTime, alg_id,
};
use webpki::{EndEntityCert, ExtendedKeyUsageValidator, KeyPurposeIdIter};
use x509_cert::Certificate;
use x509_cert::der::Decode as _;
use x509_cert::ext::pkix::KeyUsage;

pub(crate) const NAMESPACE: &str = "urn:x-cast:com.google.cast.tp.deviceauth";

const NONCE_LEN: usize = 16;
/// Open Screen's `kMaxSelfSignedCertLifetimeInDays`: the receiver's TLS certificate is
/// short-lived, so an old one cannot be replayed with an old signature.
const MAX_TLS_LIFETIME: Duration = Duration::from_secs(4 * 24 * 60 * 60);

/// `cast_channel.proto`'s `DeviceAuthMessage`.
#[derive(Clone, PartialEq, prost::Message)]
pub(crate) struct DeviceAuthMessage {
    #[prost(message, optional, tag = "1")]
    pub challenge: Option<AuthChallenge>,
    #[prost(message, optional, tag = "2")]
    pub response: Option<AuthResponse>,
    #[prost(message, optional, tag = "3")]
    pub error: Option<AuthError>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(crate) struct AuthChallenge {
    #[prost(enumeration = "SignatureAlgorithm", optional, tag = "1")]
    pub signature_algorithm: Option<i32>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub sender_nonce: Option<Vec<u8>>,
    #[prost(enumeration = "HashAlgorithm", optional, tag = "3")]
    pub hash_algorithm: Option<i32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(crate) struct AuthResponse {
    #[prost(bytes = "vec", required, tag = "1")]
    pub signature: Vec<u8>,
    #[prost(bytes = "vec", required, tag = "2")]
    pub client_auth_certificate: Vec<u8>,
    #[prost(bytes = "vec", repeated, tag = "3")]
    pub intermediate_certificate: Vec<Vec<u8>>,
    #[prost(enumeration = "SignatureAlgorithm", optional, tag = "4")]
    pub signature_algorithm: Option<i32>,
    #[prost(bytes = "vec", optional, tag = "5")]
    pub sender_nonce: Option<Vec<u8>>,
    /// SHA-1 when absent, the proto's default.
    #[prost(enumeration = "HashAlgorithm", optional, tag = "6")]
    pub hash_algorithm: Option<i32>,
    #[prost(bytes = "vec", optional, tag = "7")]
    pub crl: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(crate) struct AuthError {
    #[prost(int32, required, tag = "1")]
    pub error_type: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub(crate) enum SignatureAlgorithm {
    Unspecified = 0,
    RsassaPkcs1v15 = 1,
    RsassaPss = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub(crate) enum HashAlgorithm {
    Sha1 = 0,
    Sha256 = 1,
}

/// The roots a device chain has to reach, and when it is checked.
pub(crate) struct Trust {
    roots: Vec<CertificateDer<'static>>,
    at: Option<UnixTime>,
}

impl Trust {
    /// Google's Cast device roots; see `roots/README.md`.
    pub(crate) fn cast() -> Self {
        Self {
            roots: vec![
                CertificateDer::from(&include_bytes!("roots/cast_root_ca.der")[..]),
                CertificateDer::from(&include_bytes!("roots/eureka_root_ca.der")[..]),
            ],
            at: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn only(root: &'static [u8], at: UnixTime) -> Self {
        Self {
            roots: vec![CertificateDer::from(root)],
            at: Some(at),
        }
    }

    #[cfg(test)]
    pub(crate) fn cast_at(at: UnixTime) -> Self {
        Self {
            at: Some(at),
            ..Self::cast()
        }
    }

    fn now(&self) -> UnixTime {
        self.at.unwrap_or_else(UnixTime::now)
    }
}

/// One connection's challenge, with the nonce its answer has to carry.
pub(crate) struct Challenge {
    nonce: [u8; NONCE_LEN],
}

impl Challenge {
    pub(crate) fn new() -> Result<Self, String> {
        let mut nonce = [0; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| "no randomness for the authentication challenge".to_string())?;
        Ok(Self { nonce })
    }

    /// The `DeviceAuthMessage` to send, asking for a SHA-256 signature as Open Screen does.
    pub(crate) fn message(&self) -> Vec<u8> {
        prost::Message::encode_to_vec(&DeviceAuthMessage {
            challenge: Some(AuthChallenge {
                signature_algorithm: None,
                sender_nonce: Some(self.nonce.to_vec()),
                hash_algorithm: Some(HashAlgorithm::Sha256 as i32),
            }),
            response: None,
            error: None,
        })
    }

    /// Checks the receiver's answer against the certificate it presented in the TLS handshake.
    pub(crate) fn verify(
        &self,
        reply: &[u8],
        peer: &CertificateDer<'_>,
        trust: &Trust,
    ) -> Result<(), String> {
        let message: DeviceAuthMessage = prost::Message::decode(reply)
            .map_err(|_| "its answer is not an authentication reply".to_string())?;
        if let Some(error) = message.error {
            return Err(format!(
                "it answered with authentication error {}",
                error.error_type
            ));
        }
        let response = message
            .response
            .ok_or_else(|| "its answer carries no credentials".to_string())?;
        let now = trust.now();
        tls_lifetime(peer, now)?;
        if response.sender_nonce.as_deref() != Some(&self.nonce[..]) {
            return Err("its answer is not to this connection's challenge".to_string());
        }
        let leaf = CertificateDer::from(response.client_auth_certificate.as_slice());
        let intermediates: Vec<CertificateDer<'_>> = response
            .intermediate_certificate
            .iter()
            .map(|der| CertificateDer::from(der.as_slice()))
            .collect();
        let device = device_cert(&leaf, &intermediates, trust, now)?;
        let hash = response
            .hash_algorithm
            .unwrap_or(HashAlgorithm::Sha1 as i32);
        let sig_alg = response
            .signature_algorithm
            .unwrap_or(SignatureAlgorithm::RsassaPkcs1v15 as i32);
        let mut signed = self.nonce.to_vec();
        signed.extend_from_slice(peer);
        signed_by(&device, sig_alg, hash, &signed, &response.signature)
    }
}

/// The receiver's TLS certificate is not checked as X.509, but its signed validity bounds how
/// long the signature over it counts.
fn tls_lifetime(peer: &CertificateDer<'_>, now: UnixTime) -> Result<(), String> {
    let cert = Certificate::from_der(peer)
        .map_err(|error| format!("its TLS certificate does not parse ({error})"))?;
    let validity = &cert.tbs_certificate.validity;
    let now = now.as_secs();
    let not_before = validity.not_before.to_unix_duration().as_secs();
    if now < not_before {
        return Err("its TLS certificate is not valid yet".to_string());
    }
    let not_after = validity.not_after.to_unix_duration().as_secs();
    if not_after < now {
        return Err("its TLS certificate has expired".to_string());
    }
    if not_after.saturating_sub(not_before) > MAX_TLS_LIFETIME.as_secs() {
        return Err("its TLS certificate is valid for too long".to_string());
    }
    Ok(())
}

/// Algorithms a Cast chain is signed with: RSA, with SHA-1 on older devices.
static CHAIN_ALGS: &[&dyn SignatureVerificationAlgorithm] = &[
    RSA_PKCS1_2048_8192_SHA1,
    webpki::ring::RSA_PKCS1_2048_8192_SHA256,
    webpki::ring::RSA_PKCS1_2048_8192_SHA384,
    webpki::ring::RSA_PKCS1_2048_8192_SHA512,
];

/// `sha1WithRSAEncryption`, which webpki leaves out and older Cast chains still use.
static RSA_PKCS1_2048_8192_SHA1: &dyn SignatureVerificationAlgorithm = &RsaSha1;

#[derive(Debug)]
struct RsaSha1;

impl SignatureVerificationAlgorithm for RsaSha1 {
    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        ring::signature::UnparsedPublicKey::new(
            &ring::signature::RSA_PKCS1_2048_8192_SHA1_FOR_LEGACY_USE_ONLY,
            public_key,
        )
        .verify(message, signature)
        .map_err(|_| InvalidSignature)
    }

    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        // The OID 1.2.840.113549.1.1.5 and NULL parameters, as the other `alg_id`s are written.
        AlgorithmIdentifier::from_slice(&[
            0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x05, 0x05, 0x00,
        ])
    }
}

/// Cast device certificates carry no extended key usage; like Open Screen, none is required.
struct AnyPurpose;

impl ExtendedKeyUsageValidator for AnyPurpose {
    fn validate(&self, _: KeyPurposeIdIter<'_, '_>) -> Result<(), webpki::Error> {
        Ok(())
    }
}

/// The device certificate, once it chains to a trusted root at `now` and may sign.
pub(crate) fn device_cert<'a>(
    leaf: &'a CertificateDer<'a>,
    intermediates: &'a [CertificateDer<'a>],
    trust: &Trust,
    now: UnixTime,
) -> Result<EndEntityCert<'a>, String> {
    let anchors = trust
        .roots
        .iter()
        .map(webpki::anchor_from_trusted_cert)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("a trusted root does not parse ({error})"))?;
    let device = EndEntityCert::try_from(leaf)
        .map_err(|error| format!("its device certificate does not parse ({error})"))?;
    device
        .verify_for_usage(
            CHAIN_ALGS,
            &anchors,
            intermediates,
            now,
            AnyPurpose,
            None,
            None,
        )
        .map_err(|error| format!("its device certificate is not trusted ({error})"))?;
    let usage = Certificate::from_der(leaf)
        .map_err(|error| format!("its device certificate does not parse ({error})"))?
        .tbs_certificate
        .get::<KeyUsage>()
        .map_err(|error| format!("its device certificate's key usage does not parse ({error})"))?;
    if !usage.is_some_and(|(_, usage)| usage.digital_signature()) {
        return Err("its device certificate may not sign".to_string());
    }
    Ok(device)
}

/// Whether `device` signed `message` using the advertised signature & hash algorithm.
pub(crate) fn signed_by(
    device: &EndEntityCert<'_>,
    sig_alg: i32,
    hash: i32,
    message: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    let sig_alg = SignatureAlgorithm::try_from(sig_alg)
        .map_err(|_| format!("it signed with unknown signature algorithm {sig_alg}"))?;
    let hash =
        HashAlgorithm::try_from(hash).map_err(|_| format!("it signed with unknown hash {hash}"))?;
    let algorithm = match (sig_alg, hash) {
        (
            SignatureAlgorithm::Unspecified | SignatureAlgorithm::RsassaPkcs1v15,
            HashAlgorithm::Sha1,
        ) => RSA_PKCS1_2048_8192_SHA1,
        (
            SignatureAlgorithm::Unspecified | SignatureAlgorithm::RsassaPkcs1v15,
            HashAlgorithm::Sha256,
        ) => webpki::ring::RSA_PKCS1_2048_8192_SHA256,
        (SignatureAlgorithm::RsassaPss, HashAlgorithm::Sha256) => {
            webpki::ring::RSA_PSS_2048_8192_SHA256_LEGACY_KEY
        }
        (SignatureAlgorithm::RsassaPss, HashAlgorithm::Sha1) => {
            return Err("RSA-PSS with SHA-1 is not supported".to_string());
        }
    };
    device
        .verify_signature(algorithm, message, signature)
        .map_err(|_| "its signature does not match this connection".to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 2030-01-02, inside every test certificate's validity.
    pub(crate) fn test_time() -> UnixTime {
        UnixTime::since_unix_epoch(Duration::from_secs(1_893_542_400))
    }

    pub(crate) const ROOT: &[u8] = include_bytes!("testdata/auth/root.der");
    pub(crate) const RECEIVER_TLS: &[u8] = include_bytes!("testdata/receiver.der");

    /// What a receiver holding `device` answers to `challenge`, signing `nonce` and `tls`.
    pub(crate) fn reply(chain: &[&[u8]], key: &[u8], nonce: &[u8], tls: &[u8]) -> Vec<u8> {
        let key = ring::signature::RsaKeyPair::from_pkcs8(key).expect("device key");
        let mut signed = nonce.to_vec();
        signed.extend_from_slice(tls);
        let mut signature = vec![0; key.public().modulus_len()];
        key.sign(
            &ring::signature::RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            &signed,
            &mut signature,
        )
        .expect("sign");
        prost::Message::encode_to_vec(&DeviceAuthMessage {
            challenge: None,
            response: Some(AuthResponse {
                signature,
                client_auth_certificate: chain[0].to_vec(),
                intermediate_certificate: chain[1..].iter().map(|der| der.to_vec()).collect(),
                signature_algorithm: Some(SignatureAlgorithm::RsassaPkcs1v15 as i32),
                sender_nonce: Some(nonce.to_vec()),
                hash_algorithm: Some(HashAlgorithm::Sha256 as i32),
                crl: None,
            }),
            error: None,
        })
    }

    pub(crate) const TRUSTED: [&[u8]; 2] = [
        include_bytes!("testdata/auth/device.der"),
        include_bytes!("testdata/auth/ica.der"),
    ];
    pub(crate) const TRUSTED_KEY: &[u8] = include_bytes!("testdata/auth/device.key.der");
    pub(crate) const UNTRUSTED: [&[u8]; 2] = [
        include_bytes!("testdata/auth/other_device.der"),
        include_bytes!("testdata/auth/other_ica.der"),
    ];
    pub(crate) const UNTRUSTED_KEY: &[u8] = include_bytes!("testdata/auth/other_device.key.der");

    fn nonce_of(challenge: &Challenge) -> Vec<u8> {
        let message: DeviceAuthMessage =
            prost::Message::decode(challenge.message().as_slice()).unwrap();
        let challenge = message.challenge.unwrap();
        assert_eq!(challenge.hash_algorithm, Some(HashAlgorithm::Sha256 as i32));
        challenge.sender_nonce.unwrap()
    }

    fn check(reply: &[u8], challenge: &Challenge) -> Result<(), String> {
        challenge.verify(
            reply,
            &CertificateDer::from(RECEIVER_TLS),
            &Trust::only(ROOT, test_time()),
        )
    }

    #[test]
    fn a_device_chained_to_a_trusted_root_that_signed_this_connection_passes() {
        let challenge = Challenge::new().unwrap();
        let nonce = nonce_of(&challenge);
        assert_eq!(nonce.len(), NONCE_LEN);
        let answer = reply(&TRUSTED, TRUSTED_KEY, &nonce, RECEIVER_TLS);
        assert_eq!(check(&answer, &challenge), Ok(()));
    }

    #[test]
    fn every_challenge_has_its_own_nonce() {
        let (a, b) = (Challenge::new().unwrap(), Challenge::new().unwrap());
        assert_ne!(nonce_of(&a), nonce_of(&b));
    }

    #[test]
    fn a_chain_to_another_root_is_refused() {
        let challenge = Challenge::new().unwrap();
        let answer = reply(
            &UNTRUSTED,
            UNTRUSTED_KEY,
            &nonce_of(&challenge),
            RECEIVER_TLS,
        );
        let error = check(&answer, &challenge).unwrap_err();
        assert!(error.contains("not trusted"), "{error}");
    }

    #[test]
    fn a_device_certificate_without_its_intermediate_is_refused() {
        let challenge = Challenge::new().unwrap();
        let answer = reply(
            &TRUSTED[..1],
            TRUSTED_KEY,
            &nonce_of(&challenge),
            RECEIVER_TLS,
        );
        assert!(check(&answer, &challenge).is_err());
    }

    #[test]
    fn an_answer_to_another_challenge_is_refused() {
        let challenge = Challenge::new().unwrap();
        let earlier = Challenge::new().unwrap();
        let answer = reply(&TRUSTED, TRUSTED_KEY, &nonce_of(&earlier), RECEIVER_TLS);
        let error = check(&answer, &challenge).unwrap_err();
        assert!(error.contains("challenge"), "{error}");
    }

    #[test]
    fn a_signature_over_another_tls_certificate_is_refused() {
        let challenge = Challenge::new().unwrap();
        let answer = reply(&TRUSTED, TRUSTED_KEY, &nonce_of(&challenge), TRUSTED[0]);
        let error = check(&answer, &challenge).unwrap_err();
        assert!(error.contains("signature"), "{error}");
    }

    #[test]
    fn a_signature_by_a_key_other_than_the_device_certificates_is_refused() {
        let challenge = Challenge::new().unwrap();
        let answer = reply(&TRUSTED, UNTRUSTED_KEY, &nonce_of(&challenge), RECEIVER_TLS);
        assert!(check(&answer, &challenge).is_err());
    }

    #[test]
    fn the_tls_certificate_has_to_be_current_and_short_lived() {
        let challenge = Challenge::new().unwrap();
        let answer = reply(&TRUSTED, TRUSTED_KEY, &nonce_of(&challenge), RECEIVER_TLS);
        let peer = CertificateDer::from(RECEIVER_TLS);
        let later = UnixTime::since_unix_epoch(Duration::from_secs(1_893_542_400 + 2 * 86_400));
        let error = challenge
            .verify(&answer, &peer, &Trust::only(ROOT, later))
            .unwrap_err();
        assert!(error.contains("expired"), "{error}");

        // A twenty-year certificate as the TLS one — even if checked near its expiry.
        let long = CertificateDer::from(TRUSTED[0]);
        let answer = reply(&TRUSTED, TRUSTED_KEY, &nonce_of(&challenge), TRUSTED[0]);
        let error = challenge
            .verify(&answer, &long, &Trust::only(ROOT, test_time()))
            .unwrap_err();
        assert!(error.contains("too long"), "{error}");

        let cert = Certificate::from_der(TRUSTED[0]).unwrap();
        let near_expiry = UnixTime::since_unix_epoch(Duration::from_secs(
            cert.tbs_certificate
                .validity
                .not_after
                .to_unix_duration()
                .as_secs()
                - 3600,
        ));
        let error = tls_lifetime(&long, near_expiry).unwrap_err();
        assert!(error.contains("too long"), "{error}");
    }

    #[test]
    fn unknown_signature_algorithm_is_refused() {
        let challenge = Challenge::new().unwrap();
        let nonce = nonce_of(&challenge);
        let mut msg: DeviceAuthMessage =
            prost::Message::decode(reply(&TRUSTED, TRUSTED_KEY, &nonce, RECEIVER_TLS).as_slice())
                .unwrap();
        msg.response.as_mut().unwrap().signature_algorithm = Some(99);
        let encoded = prost::Message::encode_to_vec(&msg);
        let error = check(&encoded, &challenge).unwrap_err();
        assert!(error.contains("signature algorithm"), "{error}");
    }

    #[test]
    fn malformed_and_refused_answers_are_refused() {
        let challenge = Challenge::new().unwrap();
        assert!(check(b"\xff\xff not protobuf", &challenge).is_err());
        let refused = prost::Message::encode_to_vec(&DeviceAuthMessage {
            challenge: None,
            response: None,
            error: Some(AuthError { error_type: 1 }),
        });
        let error = check(&refused, &challenge).unwrap_err();
        assert!(error.contains("error 1"), "{error}");
        let empty = prost::Message::encode_to_vec(&DeviceAuthMessage::default());
        assert!(check(&empty, &challenge).is_err());
    }

    /// Real devices' chains, from Open Screen's test data; see `testdata/openscreen/README.md`.
    mod real {
        use super::*;

        /// 2016-04-01, when Open Screen checks these chains.
        fn april_2016() -> UnixTime {
            UnixTime::since_unix_epoch(Duration::from_secs(1_459_468_800))
        }

        fn chain(files: &[&'static [u8]], at: UnixTime) -> Result<(), String> {
            let certs: Vec<CertificateDer<'_>> =
                files.iter().map(|der| CertificateDer::from(*der)).collect();
            device_cert(&certs[0], &certs[1..], &Trust::cast_at(at), at).map(|_| ())
        }

        const GEN1: [&[u8]; 2] = [
            include_bytes!("testdata/openscreen/gen1-0.der"),
            include_bytes!("testdata/openscreen/gen1-1.der"),
        ];
        const GEN2: [&[u8]; 2] = [
            include_bytes!("testdata/openscreen/gen2-0.der"),
            include_bytes!("testdata/openscreen/gen2-1.der"),
        ];
        const AUDIO: [&[u8]; 2] = [
            include_bytes!("testdata/openscreen/audio-0.der"),
            include_bytes!("testdata/openscreen/audio-1.der"),
        ];
        const VIZIO: [&[u8]; 2] = [
            include_bytes!("testdata/openscreen/vizio-0.der"),
            include_bytes!("testdata/openscreen/vizio-1.der"),
        ];

        #[test]
        fn certified_devices_chain_to_the_cast_roots() {
            for (name, files) in [
                ("Chromecast, Eureka root, SHA-1", &GEN1),
                ("Chromecast 2nd gen", &GEN2),
                ("Chromecast Audio", &AUDIO),
                ("Vizio, SHA-256", &VIZIO),
            ] {
                assert_eq!(chain(files, april_2016()), Ok(()), "{name}");
            }
        }

        #[test]
        fn a_chain_with_an_expired_intermediate_is_refused() {
            // 2026-12-14: the Chromecast 2nd gen intermediate expired on 2025-03-09.
            let now = UnixTime::since_unix_epoch(Duration::from_secs(1_797_206_400));
            assert!(chain(&GEN2, now).is_err());
        }

        #[test]
        fn a_device_certificate_without_its_chain_is_refused() {
            let unchained: &[u8] = include_bytes!("testdata/openscreen/unchained-0.der");
            assert!(chain(&[unchained], april_2016()).is_err());
        }

        #[test]
        fn a_real_device_signature_verifies_with_either_hash() {
            let leaf = CertificateDer::from(GEN1[0]);
            let intermediates = [CertificateDer::from(GEN1[1])];
            let device = device_cert(
                &leaf,
                &intermediates,
                &Trust::cast_at(april_2016()),
                april_2016(),
            )
            .unwrap();
            let message: &[u8] = include_bytes!("testdata/openscreen/gen1-message.bin");
            for (hash, signature) in [
                (
                    HashAlgorithm::Sha1,
                    &include_bytes!("testdata/openscreen/gen1-signature-sha1.bin")[..],
                ),
                (
                    HashAlgorithm::Sha256,
                    &include_bytes!("testdata/openscreen/gen1-signature-sha256.bin")[..],
                ),
            ] {
                assert_eq!(
                    signed_by(
                        &device,
                        SignatureAlgorithm::RsassaPkcs1v15 as i32,
                        hash as i32,
                        message,
                        signature,
                    ),
                    Ok(()),
                    "{hash:?}"
                );
            }
            assert!(
                signed_by(
                    &device,
                    SignatureAlgorithm::RsassaPkcs1v15 as i32,
                    HashAlgorithm::Sha256 as i32,
                    b"other",
                    include_bytes!("testdata/openscreen/gen1-signature-sha256.bin"),
                )
                .is_err()
            );
        }
    }
}
