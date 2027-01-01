//! SRP-6a over the 3072-bit group of RFC 5054 with SHA-512, as HAP pair-setup uses it.
//! Numbers go into hashes at their minimal big-endian length except where RFC 5054 pads
//! them to the group's length (`k` and `u`), which is what Apple's receivers expect.

use num_bigint::BigUint;
use ring::digest::{Context, SHA512, digest};

/// The username HAP pair-setup always uses.
pub(crate) const USERNAME: &str = "Pair-Setup";

const PRIME: &str = concat!(
    "ffffffffffffffffc90fdaa22168c234c4c6628b80dc1cd129024e088a67cc74",
    "020bbea63b139b22514a08798e3404ddef9519b3cd3a431b302b0a6df25f1437",
    "4fe1356d6d51c245e485b576625e7ec6f44c42e9a637ed6b0bff5cb6f406b7ed",
    "ee386bfb5a899fa5ae9f24117c4b1fe649286651ece45b3dc2007cb8a163bf05",
    "98da48361c55d39a69163fa8fd24cf5f83655d23dca3ad961c62f356208552bb",
    "9ed529077096966d670c354e4abc9804f1746c08ca18217c32905e462e36ce3b",
    "e39e772c180e86039b2783a2ec07a28fb5c55df06f4c52c9de2bcbf695581718",
    "3995497cea956ae515d2261898fa051015728e5a8aaac42dad33170d04507a33",
    "a85521abdf1cba64ecfb850458dbef0a8aea71575d060c7db3970f85a6e1e4c7",
    "abf5ae8cdb0933d71e8c94e04a25619dcee3d2261ad2ee6bf12ffa06d98a0864",
    "d87602733ec86a64521f2b18177b200cbbe117577a615d6c770988c0bad946e2",
    "08e24fa074e5ab3143db5bfce0fd108e4b82d120a93ad2caffffffffffffffff",
);
const GENERATOR: u32 = 5;
const LENGTH: usize = 384;

struct Group {
    n: BigUint,
    g: BigUint,
    /// k = H(N | PAD(g))
    k: BigUint,
}

impl Group {
    fn new() -> Self {
        let n = BigUint::parse_bytes(PRIME.as_bytes(), 16).unwrap_or_default();
        let g = BigUint::from(GENERATOR);
        let k = number(&hash(&[&n.to_bytes_be(), &pad(&g)]));
        Self { n, g, k }
    }
}

fn hash(parts: &[&[u8]]) -> Vec<u8> {
    let mut context = Context::new(&SHA512);
    for part in parts {
        context.update(part);
    }
    context.finish().as_ref().to_vec()
}

fn number(bytes: &[u8]) -> BigUint {
    BigUint::from_bytes_be(bytes)
}

fn pad(value: &BigUint) -> Vec<u8> {
    let bytes = value.to_bytes_be();
    let mut padded = vec![0u8; LENGTH.saturating_sub(bytes.len())];
    padded.extend(bytes);
    padded
}

/// x = H(s | H(I | ":" | P))
fn private_key(salt: &[u8], pin: &str) -> BigUint {
    let inner = hash(&[USERNAME.as_bytes(), b":", pin.as_bytes()]);
    number(&hash(&[salt, &inner]))
}

/// M1 = H(H(N) xor H(g) | H(I) | s | A | B | K)
fn client_proof(group: &Group, salt: &[u8], a: &BigUint, b: &BigUint, key: &[u8]) -> Vec<u8> {
    let hn = digest(&SHA512, &group.n.to_bytes_be());
    let hg = digest(&SHA512, &group.g.to_bytes_be());
    let xor: Vec<u8> = hn
        .as_ref()
        .iter()
        .zip(hg.as_ref())
        .map(|(n, g)| n ^ g)
        .collect();
    let user = hash(&[USERNAME.as_bytes()]);
    hash(&[&xor, &user, salt, &a.to_bytes_be(), &b.to_bytes_be(), key])
}

/// The controller's half of one SRP exchange.
pub(crate) struct Client {
    group: Group,
    private: BigUint,
    public: BigUint,
}

/// What the controller sends in M3, and what it expects back in M4.
pub(crate) struct Answer {
    /// A, the controller's public key.
    pub public: Vec<u8>,
    /// M1, proof that the controller knows the PIN.
    pub proof: Vec<u8>,
    /// K, the secret both sides now share.
    pub key: Vec<u8>,
    expected: Vec<u8>,
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff = std::hint::black_box(diff | (x ^ y));
    }
    diff == 0
}

impl Answer {
    /// Checks M2, the receiver's proof that it derived the same key.
    pub(crate) fn verify(&self, proof: &[u8]) -> Result<(), String> {
        if constant_time_eq(proof, &self.expected) {
            Ok(())
        } else {
            Err("the receiver's SRP proof does not match".to_string())
        }
    }
}

impl Client {
    /// `private` is the secret exponent a, random for every pairing.
    pub(crate) fn new(private: &[u8]) -> Self {
        let group = Group::new();
        let private = number(private);
        let public = group.g.modpow(&private, &group.n);
        Self {
            group,
            private,
            public,
        }
    }

    /// Answers the receiver's salt and public key B with the PIN.
    pub(crate) fn answer(&self, salt: &[u8], server: &[u8], pin: &str) -> Result<Answer, String> {
        if server.is_empty() || server.len() > LENGTH {
            return Err("the receiver sent an invalid SRP public key".to_string());
        }
        let Group { n, g, k } = &self.group;
        let b = number(server);
        if b == BigUint::ZERO || &b >= n {
            return Err("the receiver sent an invalid SRP public key".to_string());
        }
        let u = number(&hash(&[&pad(&self.public), &pad(&b)]));
        if u == BigUint::ZERO {
            return Err("the receiver sent an invalid SRP public key".to_string());
        }
        let x = private_key(salt, pin);
        // S = (B - k * g^x) ^ (a + u * x) mod N, with the subtraction kept non-negative.
        let kgx = (k * g.modpow(&x, n)) % n;
        let base = (&b + n - kgx) % n;
        let secret = base.modpow(&(&self.private + &u * &x), n);
        let key = hash(&[&secret.to_bytes_be()]);
        let proof = client_proof(&self.group, salt, &self.public, &b, &key);
        let expected = hash(&[&self.public.to_bytes_be(), &proof, &key]);
        Ok(Answer {
            public: self.public.to_bytes_be(),
            proof,
            key,
            expected,
        })
    }
}

/// The receiver's half, for the fake receiver.
#[cfg(test)]
pub(crate) struct Server {
    group: Group,
    salt: Vec<u8>,
    verifier: BigUint,
    private: BigUint,
    pub public: Vec<u8>,
}

#[cfg(test)]
impl Server {
    pub(crate) fn new(pin: &str, salt: &[u8], private: &[u8]) -> Self {
        let group = Group::new();
        let verifier = group.g.modpow(&private_key(salt, pin), &group.n);
        let private = number(private);
        let public = (&group.k * &verifier + group.g.modpow(&private, &group.n)) % &group.n;
        Self {
            group,
            salt: salt.to_vec(),
            verifier,
            private,
            public: public.to_bytes_be(),
        }
    }

    /// Checks the controller's M1 and returns the shared key and M2.
    pub(crate) fn verify(&self, client: &[u8], proof: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
        let n = &self.group.n;
        let a = number(client);
        let b = number(&self.public);
        let u = number(&hash(&[&pad(&a), &pad(&b)]));
        let secret = (&a * self.verifier.modpow(&u, n)).modpow(&self.private, n);
        let key = hash(&[&secret.to_bytes_be()]);
        if client_proof(&self.group, &self.salt, &a, &b, &key) != proof {
            return Err("wrong PIN".to_string());
        }
        let answer = hash(&[client, proof, &key]);
        Ok((key, answer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    const SALT: &str = "beb25379d1a8581eb5a727673a2441ee";
    const CLIENT_PRIVATE: &str = "60975527035cf2ad1989806f0407210bc81edc04e2762a56afd529ddda2d4393";
    const SERVER_PRIVATE: &str = "e487cb59d31ac550471e81f00f6928e01dda08e974a004f49e61f5d105284d20";

    /// Computed with srptools 1.0 (the library pyatv pairs with) for user `Pair-Setup`,
    /// PIN `3939` and the private values above.
    const SERVER_PUBLIC: &str = concat!(
        "7fdcefb678642a4c363a4e7ee7ed73722696d0ecb9db13f99da705b5522355305fa28ac2f6dcfb8f9700cc0ee44a624082ecc9b66e5044bea57e62f8d15bc564",
        "a172b81dc4fbe01895ee33d45020ddc6228ccf793b25033a3afea9dbf7a9316364baf1cd7ff24fc13670ec284eb4cb3e65e403bed4a5bd9dc1b928808833be9c",
        "db365971ac195539db1ea329011968389b72cba31bee88e439d411a79a1fb148477ebb79a25283b2a3b1fd84be99f3a7512cdc1ed719dbc2212a7c51ec4e1316",
        "c6e6c01299cd902662af249aa98650657d9f6ecac3b7ba9f5527ba8f655672e4694bdd885a6993cacb062fd2f08954aa226fd84c50298929cfa8ee95ba879e56",
        "75fd06d5eb641f1253195e1acf3af52445f31f613bd4ac930707286051b44f0833b71b43710d1a46fc190e9fe55f4584ffde44ae763411c0223e12f51f49b3c7",
        "377a7e4aa7da8479cc3569ebb385d64bffc1c1e6d9b7108915eba1d783ee6bdf1dc475f48e11942ff386cfb5e9bbf10a45337dd2564287318cbdfb0f755a77e9",
    );
    const CLIENT_PUBLIC: &str = concat!(
        "fab6f5d2615d1e323512e7991cc37443f487da604ca8c9230fcb04e541dce6280b27ca4680b0374f179dc3bdc7553fe62459798c701ad864a91390a28c93b644",
        "adbf9c00745b942b79f9012a21b9b78782319d83a1f8362866fbd6f46bfc0ddb2e1ab6e4b45a9906b82e37f05d6f97f6a3eb6e182079759c4f6847837b62321a",
        "c1b4fa68641fcb4bb98dd697a0c73641385f4bab25b793584cc39fc8d48d4bd867a9a3c10f8ea12170268e34fe3bbe6ff89998d60da2f3e4283cbec1393d52af",
        "724a57230c604e9fbce583d7613e6bffd67596ad121a8707eec46944957033686a155f644d5c5863b48f61bdbf19a53eab6dad0a186b8c152e5f5d8cad4b0ef8",
        "aa4ea5008834c3cd342e5e0f167ad04592cd8bd279639398ef9e114dfaaab919e14e850989224ddd98576d79385d2210902e9f9b1f2d86cfa47ee244635465f7",
        "1058421a0184be51dd10cc9d079e6f1604e7aa9b7cf7883c7d4ce12b06ebe16081e23f27a231d18432d7d1bb55c28ae21ffcf005f57528d15a88881bb3bbb7fe",
    );
    const KEY: &str = "b34f19177fa0e658ef88ed08e26a3e6beac1dc665c27db9fbe831383eb98c81cb21d6af7292b27c16bede95036abbfd518d8339fe8b974fc70839204f4c7c1b3";
    const CLIENT_PROOF: &str = "85ef2b81846947fe49f271d2246c0c1a461f0c011f29023d304c3b01603346ea96e7fb81a9f15ece171efde9b70ed5ddf6e0c8b29c59e648fa4481dfd75c24e8";
    const SERVER_PROOF: &str = "603b97ce7d2631b6bbc9c3746363ceef5d8ff94fceb68b0c3261485bf708ce2b7b3f113b9dafa777d643c054f7d6c55d5fa16a7c1fdccf9b5baa738acb66f56b";

    #[test]
    fn the_client_matches_the_reference_vectors() {
        let client = Client::new(&hex(CLIENT_PRIVATE));
        let answer = client
            .answer(&hex(SALT), &hex(SERVER_PUBLIC), "3939")
            .unwrap();
        assert_eq!(answer.public, hex(CLIENT_PUBLIC));
        assert_eq!(answer.key, hex(KEY));
        assert_eq!(answer.proof, hex(CLIENT_PROOF));
        assert!(answer.verify(&hex(SERVER_PROOF)).is_ok());
        assert!(answer.verify(&hex(CLIENT_PROOF)).is_err());
    }

    #[test]
    fn the_server_matches_the_reference_vectors() {
        let server = Server::new("3939", &hex(SALT), &hex(SERVER_PRIVATE));
        assert_eq!(server.public, hex(SERVER_PUBLIC));
        let (key, proof) = server
            .verify(&hex(CLIENT_PUBLIC), &hex(CLIENT_PROOF))
            .unwrap();
        assert_eq!(key, hex(KEY));
        assert_eq!(proof, hex(SERVER_PROOF));
    }

    #[test]
    fn a_wrong_pin_fails_on_both_sides() {
        let server = Server::new("1234", &hex(SALT), &hex(SERVER_PRIVATE));
        let answer = Client::new(&hex(CLIENT_PRIVATE))
            .answer(&hex(SALT), &server.public, "4321")
            .unwrap();
        assert!(server.verify(&answer.public, &answer.proof).is_err());
    }

    #[test]
    fn a_zero_public_key_is_refused() {
        let client = Client::new(&hex(CLIENT_PRIVATE));
        assert!(client.answer(&hex(SALT), &[], "3939").is_err());
        assert!(client.answer(&hex(SALT), &[0], "3939").is_err());
        let n = BigUint::parse_bytes(PRIME.as_bytes(), 16).unwrap();
        assert!(client.answer(&hex(SALT), &n.to_bytes_be(), "3939").is_err());
    }

    #[test]
    fn oversized_or_out_of_range_server_public_keys_are_refused() {
        let client = Client::new(&hex(CLIENT_PRIVATE));
        assert!(
            client
                .answer(&hex(SALT), &[0x01; LENGTH + 1], "3939")
                .is_err(),
            "keys larger than the 3072-bit group length must be rejected"
        );
        assert!(
            client
                .answer(&hex(SALT), &[0x00; LENGTH + 1], "3939")
                .is_err(),
            "zero-padded oversized keys must be rejected"
        );
        assert!(
            client.answer(&hex(SALT), &[0xFF; LENGTH], "3939").is_err(),
            "keys >= N must be rejected"
        );
        let n_plus_one = BigUint::parse_bytes(PRIME.as_bytes(), 16).unwrap() + BigUint::from(1u32);
        assert!(
            client
                .answer(&hex(SALT), &n_plus_one.to_bytes_be(), "3939")
                .is_err()
        );
    }
}
