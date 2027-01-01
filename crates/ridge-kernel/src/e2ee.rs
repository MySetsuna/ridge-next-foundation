//! End-to-end encryption over the WebRTC DataChannel (CHG-067, remote
//! increment 4). Contract: ridge-cloud `docs/ridge-cloud-protocol.md` §7.
//!
//! The relay/TURN never sees plaintext: on top of DTLS we run an ephemeral
//! X25519 handshake (§7.1), ChaCha20-Poly1305 frames with direction-separated
//! nonces and strict counter anti-replay (§7.2), 16 KiB transport
//! fragmentation (§7.2a), signaling-side public-key binding against relay
//! MITM (§7.3) and the trusted-controller grant decision core (§7.4).
//! Library selection follows §7.2 exactly (x25519-dalek + hkdf + sha2 +
//! chacha20poly1305) so Rust and noble-based browser peers agree byte-wise.

use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

/// Which side of the channel this endpoint is; decides nonce directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Host,
    Controller,
}

impl Role {
    /// §7.2: dir=0 host→controller, dir=1 controller→host.
    fn send_dir(self) -> u8 {
        match self {
            Role::Host => 0,
            Role::Controller => 1,
        }
    }
    fn recv_dir(self) -> u8 {
        1 - self.send_dir()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum E2eeError {
    /// Business frame before the handshake completed (§7.1: disconnect).
    NotEstablished,
    /// First frame was not a well-formed `0x01 || pubkey` handshake.
    BadHandshake,
    /// DataChannel public key differs from the signaling-side key (§7.3).
    KeyBindingMismatch,
    /// AEAD open failed (tampered or wrong key).
    Decrypt,
    /// Nonce direction is not the peer direction, or counter not strictly
    /// increasing (replay/reorder, §7.2).
    Replay,
    /// Send counter would wrap; the connection must be rebuilt (§7.2).
    CounterExhausted,
    Random(String),
}

impl std::fmt::Display for E2eeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            E2eeError::NotEstablished => write!(f, "e2ee not established"),
            E2eeError::BadHandshake => write!(f, "bad e2ee handshake frame"),
            E2eeError::KeyBindingMismatch => {
                write!(f, "e2ee public key does not match signaling-side key (possible MITM)")
            }
            E2eeError::Decrypt => write!(f, "e2ee frame decrypt failed"),
            E2eeError::Replay => write!(f, "e2ee frame replay/out-of-order"),
            E2eeError::CounterExhausted => write!(f, "e2ee counter exhausted, rebuild connection"),
            E2eeError::Random(e) => write!(f, "e2ee randomness: {e}"),
        }
    }
}

impl std::error::Error for E2eeError {}

fn random32() -> Result<[u8; 32], E2eeError> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| E2eeError::Random(e.to_string()))?;
    Ok(buf)
}

/// One E2EE session per (host, controller) pair; host keeps one per cid.
pub struct E2eeSession {
    role: Role,
    secret: StaticSecret,
    my_pub: [u8; 32],
    cipher: Option<ChaCha20Poly1305>,
    peer_pub: Option<[u8; 32]>,
    send_counter: u64,
    recv_counter: Option<u64>,
}

impl E2eeSession {
    pub fn new(role: Role) -> Result<Self, E2eeError> {
        Ok(Self::from_secret_bytes(role, random32()?))
    }

    /// Deterministic constructor for tests.
    pub fn from_secret_bytes(role: Role, secret: [u8; 32]) -> Self {
        let secret = StaticSecret::from(secret);
        let my_pub = PublicKey::from(&secret).to_bytes();
        Self {
            role,
            secret,
            my_pub,
            cipher: None,
            peer_pub: None,
            send_counter: 0,
            recv_counter: None,
        }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.my_pub
    }

    /// Base64 public key for the §5.3 `e2ee-pubkey` signaling frame.
    pub fn public_key_b64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.my_pub)
    }

    /// §7.1 first binary message: `0x01 || ephemeral_pub(32)`.
    pub fn handshake_frame(&self) -> Vec<u8> {
        let mut frame = Vec::with_capacity(33);
        frame.push(0x01);
        frame.extend_from_slice(&self.my_pub);
        frame
    }

    pub fn is_established(&self) -> bool {
        self.cipher.is_some()
    }

    pub fn peer_public_key(&self) -> Option<[u8; 32]> {
        self.peer_pub
    }

    /// Accept the peer handshake frame. `signaled_pub` is the §7.3
    /// signaling-side key when it has arrived: a mismatch rejects the
    /// session (relay MITM). `None` means the grace window has not produced
    /// a key yet and the caller decided to fall back to relay-trust.
    pub fn accept_handshake(
        &mut self,
        frame: &[u8],
        signaled_pub: Option<[u8; 32]>,
    ) -> Result<(), E2eeError> {
        if frame.len() != 33 || frame[0] != 0x01 {
            return Err(E2eeError::BadHandshake);
        }
        let mut peer_pub = [0u8; 32];
        peer_pub.copy_from_slice(&frame[1..]);
        if let Some(expected) = signaled_pub
            && expected != peer_pub
        {
            return Err(E2eeError::KeyBindingMismatch);
        }
        let shared = self.secret.diffie_hellman(&PublicKey::from(peer_pub));
        // salt = sorted(my_pub, peer_pub) concatenated (§7.1).
        let (lo, hi) =
            if self.my_pub <= peer_pub { (self.my_pub, peer_pub) } else { (peer_pub, self.my_pub) };
        let mut salt = [0u8; 64];
        salt[..32].copy_from_slice(&lo);
        salt[32..].copy_from_slice(&hi);
        let hkdf = Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes());
        let mut key = [0u8; 32];
        hkdf.expand(b"ridge-e2ee-v1", &mut key).expect("32-byte HKDF output is within limits");
        self.cipher = Some(ChaCha20Poly1305::new(Key::from_slice(&key)));
        self.peer_pub = Some(peer_pub);
        Ok(())
    }

    fn nonce(dir: u8, counter: u64) -> [u8; 12] {
        let mut nonce = [0u8; 12];
        nonce[0] = dir;
        nonce[4..].copy_from_slice(&counter.to_le_bytes());
        nonce
    }

    /// Seal one plaintext frame: `nonce(12) || ciphertext_with_tag` (§7.2).
    pub fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, E2eeError> {
        let cipher = self.cipher.as_ref().ok_or(E2eeError::NotEstablished)?;
        if self.send_counter == u64::MAX {
            return Err(E2eeError::CounterExhausted);
        }
        let nonce = Self::nonce(self.role.send_dir(), self.send_counter);
        let ct =
            cipher.encrypt(Nonce::from_slice(&nonce), plaintext).map_err(|_| E2eeError::Decrypt)?;
        self.send_counter += 1;
        let mut frame = Vec::with_capacity(12 + ct.len());
        frame.extend_from_slice(&nonce);
        frame.extend_from_slice(&ct);
        Ok(frame)
    }

    /// Open one sealed frame, enforcing peer direction and strictly
    /// increasing counter (§7.2 anti-replay).
    pub fn open(&mut self, frame: &[u8]) -> Result<Vec<u8>, E2eeError> {
        let cipher = self.cipher.as_ref().ok_or(E2eeError::NotEstablished)?;
        if frame.len() < 12 + 16 {
            return Err(E2eeError::Decrypt);
        }
        let nonce = &frame[..12];
        if nonce[0] != self.role.recv_dir() || nonce[1..4] != [0, 0, 0] {
            return Err(E2eeError::Replay);
        }
        let counter = u64::from_le_bytes(nonce[4..12].try_into().unwrap());
        if let Some(last) = self.recv_counter
            && counter <= last
        {
            return Err(E2eeError::Replay);
        }
        let pt = cipher
            .decrypt(Nonce::from_slice(nonce), &frame[12..])
            .map_err(|_| E2eeError::Decrypt)?;
        self.recv_counter = Some(counter);
        Ok(pt)
    }

    /// §7.4 transcript binding string: domain ‖ sorted(ephemeral pubs).
    /// Only meaningful after the handshake.
    pub fn transcript(&self) -> Option<Vec<u8>> {
        let peer = self.peer_pub?;
        let (lo, hi) = if self.my_pub <= peer { (self.my_pub, peer) } else { (peer, self.my_pub) };
        let mut out = b"ridge-e2ee-v1".to_vec();
        out.extend_from_slice(&lo);
        out.extend_from_slice(&hi);
        Some(out)
    }
}

/// §7.3 key-binding decision core (pure): once the signaling-side key has
/// arrived, comparison is mandatory; before that (grace window) the caller
/// may fall back to relay-trust, which a DataChannel MITM cannot force
/// because the key travels over the independent TLS signaling channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyBinding {
    /// Signaled key present and equal: proceed, MITM excluded.
    Enforced,
    /// Signaled key present and different: reject the session.
    Mismatch,
    /// No signaled key yet: relay-trust fallback (legacy peer).
    RelayTrust,
}

pub fn decide_key_binding(channel_pub: [u8; 32], signaled_pub: Option<[u8; 32]>) -> KeyBinding {
    match signaled_pub {
        Some(expected) if expected == channel_pub => KeyBinding::Enforced,
        Some(_) => KeyBinding::Mismatch,
        None => KeyBinding::RelayTrust,
    }
}

/// Decode a base64 32-byte public key from an `e2ee-pubkey` frame.
pub fn decode_pubkey_b64(text: &str) -> Option<[u8; 32]> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(text.trim()).ok()?;
    bytes.try_into().ok()
}

// ---- §7.2a transport fragmentation (below E2EE, above DataChannel) ----

/// Every wire message stays ≤ 16 KiB, safe under any negotiated
/// max-message-size.
pub const MAX_WIRE_MESSAGE: usize = 16 * 1024;
/// Reassembly ceiling; beyond it the message is dropped (§7.2a).
pub const MAX_REASSEMBLED: usize = 16 * 1024 * 1024;
const CHUNK_HEADER: usize = 9; // tag + msgId u32 BE + idx u16 BE + cnt u16 BE

/// Fragment one sealed frame into wire messages. `msg_id` distinguishes
/// concurrent chunked messages from this sender.
pub fn fragment(sealed: &[u8], msg_id: u32) -> Vec<Vec<u8>> {
    if sealed.len() < MAX_WIRE_MESSAGE {
        let mut msg = Vec::with_capacity(sealed.len() + 1);
        msg.push(0x00);
        msg.extend_from_slice(sealed);
        return vec![msg];
    }
    let part_cap = MAX_WIRE_MESSAGE - CHUNK_HEADER;
    let cnt = sealed.len().div_ceil(part_cap);
    let mut out = Vec::with_capacity(cnt);
    for (idx, part) in sealed.chunks(part_cap).enumerate() {
        let mut msg = Vec::with_capacity(CHUNK_HEADER + part.len());
        msg.push(0x01);
        msg.extend_from_slice(&msg_id.to_be_bytes());
        msg.extend_from_slice(&(idx as u16).to_be_bytes());
        msg.extend_from_slice(&(cnt as u16).to_be_bytes());
        msg.extend_from_slice(part);
        out.push(msg);
    }
    out
}

/// Ordered reassembler for §7.2a wire messages. The channel is reliable and
/// ordered, so chunks of one message arrive in order; anything malformed or
/// over the ceiling is dropped (returns `None`) without poisoning the next
/// message.
#[derive(Default)]
pub struct Reassembler {
    pending: Option<Pending>,
}

struct Pending {
    msg_id: u32,
    cnt: u16,
    next_idx: u16,
    buf: Vec<u8>,
}

impl Reassembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one wire message; returns the complete sealed frame when ready.
    pub fn push(&mut self, msg: &[u8]) -> Option<Vec<u8>> {
        match msg.first() {
            Some(0x00) => {
                self.pending = None;
                Some(msg[1..].to_vec())
            }
            Some(0x01) if msg.len() >= CHUNK_HEADER => {
                let msg_id = u32::from_be_bytes(msg[1..5].try_into().unwrap());
                let idx = u16::from_be_bytes(msg[5..7].try_into().unwrap());
                let cnt = u16::from_be_bytes(msg[7..9].try_into().unwrap());
                if cnt == 0 || idx >= cnt {
                    self.pending = None;
                    return None;
                }
                if idx == 0 {
                    self.pending = Some(Pending { msg_id, cnt, next_idx: 0, buf: Vec::new() });
                }
                let pending = self.pending.as_mut()?;
                if pending.msg_id != msg_id || pending.cnt != cnt || pending.next_idx != idx {
                    self.pending = None;
                    return None;
                }
                pending.buf.extend_from_slice(&msg[CHUNK_HEADER..]);
                pending.next_idx += 1;
                if pending.buf.len() > MAX_REASSEMBLED {
                    self.pending = None;
                    return None;
                }
                if pending.next_idx == pending.cnt {
                    return self.pending.take().map(|p| p.buf);
                }
                None
            }
            _ => {
                self.pending = None;
                None
            }
        }
    }
}

// ---- Terminal resize control frame (controller -> host) ----
//
// The decrypted stream is otherwise bare terminal bytes, so a resize rides
// as one whole private OSC sequence in its own plaintext chunk:
// `ESC ] 777 ; ridge-resize ; <cols> ; <rows> BEL`. The host intercepts a
// chunk that is exactly this frame and resizes the PTY instead of typing
// it into the shell. A user typing the same bytes by hand sends them mixed
// with other input (or the shell never sees them), so this cannot be
// triggered from the keyboard in practice. Sizes are clamped to a sane
// terminal range; anything outside is not a resize frame.

/// Largest/smallest grid a controller may ask for.
pub const RESIZE_COLS: std::ops::RangeInclusive<u16> = 10..=500;
pub const RESIZE_ROWS: std::ops::RangeInclusive<u16> = 3..=200;

pub fn resize_frame(cols: u16, rows: u16) -> Vec<u8> {
    let cols = cols.clamp(*RESIZE_COLS.start(), *RESIZE_COLS.end());
    let rows = rows.clamp(*RESIZE_ROWS.start(), *RESIZE_ROWS.end());
    format!("\u{1b}]777;ridge-resize;{cols};{rows}\u{7}").into_bytes()
}

/// Parse a whole-chunk resize frame; `None` for ordinary terminal input.
pub fn parse_resize_frame(bytes: &[u8]) -> Option<(u16, u16)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let body = text.strip_prefix("\u{1b}]777;ridge-resize;")?.strip_suffix('\u{7}')?;
    let (cols, rows) = body.split_once(';')?;
    let cols: u16 = cols.parse().ok()?;
    let rows: u16 = rows.parse().ok()?;
    (RESIZE_COLS.contains(&cols) && RESIZE_ROWS.contains(&rows)).then_some((cols, rows))
}

// ---- §7.4 trusted-controller grant decision core ----

/// Grant TTL: 24 hours (§7.4).
pub const GRANT_TTL_SECS: i64 = 24 * 3600;

/// Host-side grant record key material: `{identity, sha256(ctrlPub)}`.
pub fn grant_key_hash(ctrl_pub: &[u8; 32]) -> [u8; 32] {
    Sha256::digest(ctrl_pub).into()
}

/// Verify the §7.4 challenge proof:
/// `Ed25519(ctrlPriv, "ridge-totp-trust-v1" ‖ nonce ‖ transcript)`.
pub fn verify_trust_proof(
    ctrl_pub: &[u8; 32],
    nonce: &[u8; 32],
    transcript: &[u8],
    sig: &[u8; 64],
) -> bool {
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    let Ok(key) = VerifyingKey::from_bytes(ctrl_pub) else {
        return false;
    };
    let mut msg = b"ridge-totp-trust-v1".to_vec();
    msg.extend_from_slice(nonce);
    msg.extend_from_slice(transcript);
    key.verify(&msg, &Signature::from_bytes(sig)).is_ok()
}

/// §7.4放行判定 (pure): trusted only when the proof verified, a grant
/// exists within TTL, and the verify throttle is not in a banned state
/// (a ban ignores grants and forces re-verification).
pub fn decide_trusted(
    proof_ok: bool,
    grant_last_verified_at: Option<i64>,
    now_unix: i64,
    throttle_banned: bool,
) -> bool {
    if !proof_ok || throttle_banned {
        return false;
    }
    match grant_last_verified_at {
        Some(at) => now_unix - at >= 0 && now_unix - at < GRANT_TTL_SECS,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (E2eeSession, E2eeSession) {
        let mut host = E2eeSession::from_secret_bytes(Role::Host, [7u8; 32]);
        let mut ctrl = E2eeSession::from_secret_bytes(Role::Controller, [9u8; 32]);
        let host_frame = host.handshake_frame();
        let ctrl_frame = ctrl.handshake_frame();
        host.accept_handshake(&ctrl_frame, Some(ctrl.public_key())).unwrap();
        ctrl.accept_handshake(&host_frame, Some(host.public_key())).unwrap();
        (host, ctrl)
    }

    #[test]
    fn handshake_and_frame_roundtrip_both_directions() {
        let (mut host, mut ctrl) = pair();
        let sealed = host.seal(b"pty output").unwrap();
        assert_eq!(sealed[0], 0, "host sends dir=0");
        assert_eq!(ctrl.open(&sealed).unwrap(), b"pty output");
        let sealed = ctrl.seal(b"key input").unwrap();
        assert_eq!(sealed[0], 1, "controller sends dir=1");
        assert_eq!(host.open(&sealed).unwrap(), b"key input");
        assert_eq!(host.transcript(), ctrl.transcript());
    }

    #[test]
    fn tamper_replay_and_wrong_direction_rejected() {
        let (mut host, mut ctrl) = pair();
        let sealed = host.seal(b"secret").unwrap();
        let mut tampered = sealed.clone();
        tampered[20] ^= 1;
        assert_eq!(ctrl.open(&tampered), Err(E2eeError::Decrypt));
        assert_eq!(ctrl.open(&sealed).unwrap(), b"secret");
        assert_eq!(ctrl.open(&sealed), Err(E2eeError::Replay));
        // Host receiving its own direction is a replay-class rejection.
        let sealed2 = host.seal(b"again").unwrap();
        assert_eq!(host.open(&sealed2), Err(E2eeError::Replay));
    }

    #[test]
    fn business_frame_before_handshake_and_bad_handshake_rejected() {
        let mut host = E2eeSession::from_secret_bytes(Role::Host, [3u8; 32]);
        assert_eq!(host.seal(b"x"), Err(E2eeError::NotEstablished));
        assert_eq!(host.open(&[0u8; 40]), Err(E2eeError::NotEstablished));
        assert_eq!(host.accept_handshake(&[0x02; 33], None), Err(E2eeError::BadHandshake));
        assert_eq!(host.accept_handshake(&[0x01; 10], None), Err(E2eeError::BadHandshake));
    }

    #[test]
    fn key_binding_mismatch_rejects_session() {
        let mut host = E2eeSession::from_secret_bytes(Role::Host, [7u8; 32]);
        let ctrl = E2eeSession::from_secret_bytes(Role::Controller, [9u8; 32]);
        let mitm = E2eeSession::from_secret_bytes(Role::Controller, [5u8; 32]);
        assert_eq!(
            host.accept_handshake(&mitm.handshake_frame(), Some(ctrl.public_key())),
            Err(E2eeError::KeyBindingMismatch)
        );
        assert!(!host.is_established());
        assert_eq!(
            decide_key_binding(ctrl.public_key(), Some(ctrl.public_key())),
            KeyBinding::Enforced
        );
        assert_eq!(
            decide_key_binding(mitm.public_key(), Some(ctrl.public_key())),
            KeyBinding::Mismatch
        );
        assert_eq!(decide_key_binding(ctrl.public_key(), None), KeyBinding::RelayTrust);
        assert_eq!(decode_pubkey_b64(&ctrl.public_key_b64()), Some(ctrl.public_key()));
        assert_eq!(decode_pubkey_b64("not-base64!!"), None);
    }

    #[test]
    fn fragmentation_roundtrip_and_bad_frames_dropped() {
        let small = vec![42u8; 100];
        let msgs = fragment(&small, 1);
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].len() <= MAX_WIRE_MESSAGE);
        let mut re = Reassembler::new();
        assert_eq!(re.push(&msgs[0]).unwrap(), small);

        let big: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let msgs = fragment(&big, 7);
        assert!(msgs.len() > 1);
        assert!(msgs.iter().all(|m| m.len() <= MAX_WIRE_MESSAGE));
        let mut out = None;
        for m in &msgs {
            out = re.push(m).or(out);
        }
        assert_eq!(out.unwrap(), big);

        // Out-of-order chunk drops the message; next single still works.
        let msgs = fragment(&big, 8);
        assert!(re.push(&msgs[1]).is_none());
        let single = fragment(&small, 9);
        assert_eq!(re.push(&single[0]).unwrap(), small);
        assert!(re.push(&[0x7f, 1, 2]).is_none());
    }

    #[test]
    fn trust_proof_and_grant_decision_matrix() {
        use ed25519_dalek::{Signer, SigningKey};
        let signing = SigningKey::from_bytes(&[11u8; 32]);
        let ctrl_pub = signing.verifying_key().to_bytes();
        let nonce = [13u8; 32];
        let transcript = b"ridge-e2ee-v1transcript".to_vec();
        let mut msg = b"ridge-totp-trust-v1".to_vec();
        msg.extend_from_slice(&nonce);
        msg.extend_from_slice(&transcript);
        let sig = signing.sign(&msg).to_bytes();
        assert!(verify_trust_proof(&ctrl_pub, &nonce, &transcript, &sig));
        assert!(!verify_trust_proof(&ctrl_pub, &[14u8; 32], &transcript, &sig));
        assert!(!verify_trust_proof(&[1u8; 32], &nonce, &transcript, &sig));

        let now = 1_700_000_000;
        assert!(decide_trusted(true, Some(now - 3600), now, false));
        assert!(!decide_trusted(true, Some(now - GRANT_TTL_SECS), now, false));
        assert!(!decide_trusted(true, None, now, false));
        assert!(!decide_trusted(false, Some(now), now, false));
        assert!(!decide_trusted(true, Some(now), now, true), "ban ignores grant");
        assert_ne!(grant_key_hash(&ctrl_pub), grant_key_hash(&[2u8; 32]));
    }

    #[test]
    fn resize_frame_roundtrip_and_rejects_plain_input() {
        assert_eq!(parse_resize_frame(&resize_frame(96, 28)), Some((96, 28)));
        // Clamped on encode, rejected on decode when out of range.
        assert_eq!(parse_resize_frame(&resize_frame(9999, 1)), Some((500, 3)));
        assert_eq!(parse_resize_frame(b"\x1b]777;ridge-resize;9;28\x07"), None);
        assert_eq!(parse_resize_frame(b"\x1b]777;ridge-resize;96;201\x07"), None);
        // Ordinary input, and a frame mixed with typing, are not resizes.
        assert_eq!(parse_resize_frame(b"echo hi\r"), None);
        let mut mixed = resize_frame(96, 28);
        mixed.extend_from_slice(b"ls\r");
        assert_eq!(parse_resize_frame(&mixed), None);
        assert_eq!(parse_resize_frame(b"\x1b]0;title\x07"), None);
    }
}
