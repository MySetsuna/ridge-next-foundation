//! WebRTC host peers (CHG-067, remote increment 4).
//!
//! Contract: ridge-cloud protocol §5.2/§5.3/§7. The host is always the
//! answerer and keeps one PeerConnection + independent E2EE session per
//! controller cid. Library selection: `str0m` (sans-IO, no threads/async)
//! fits the kernel's blocking-thread model (ureq/tungstenite) and keeps
//! tokio out of both entries; the `webrtc` crate would pull a large async
//! stack for the same DataChannel. str0m does no ICE gathering itself, so
//! host candidates come from the bound UDP socket and server-reflexive
//! candidates from a minimal STUN binding exchange against the §5.2
//! ice-servers list. TURN relay allocation is not implemented: v1 cloud
//! deploys no TURN (§5.2); if the list ever carries TURN entries they are
//! reported via [`RtcHost::turn_unsupported`] instead of silently ignored.

use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};

use crate::bridge::TerminalBridge;
use crate::cloud::IceServer;
use crate::e2ee::{E2eeSession, Reassembler, Role, decode_pubkey_b64, fragment};
use crate::signaling::{SignalMsg, answer_frame, e2ee_pubkey_frame, kick_frame};

/// Factory for the terminal bridge of a newly negotiated controller.
/// Increment 5 mounts a real PTY session; tests use the memory bridge.
pub type BridgeFactory = Box<dyn FnMut(&str) -> Result<Box<dyn TerminalBridge>, String> + Send>;

struct Peer {
    rtc: Rtc,
    socket: UdpSocket,
    local_addr: SocketAddr,
    channel: Option<ChannelId>,
    e2ee: E2eeSession,
    reassembler: Reassembler,
    signaled_pub: Option<[u8; 32]>,
    handshake_sent: bool,
    bridge: Box<dyn TerminalBridge>,
    next_msg_id: u32,
    next_timeout: Instant,
    dead: Option<String>,
}

impl Peer {
    fn channel_write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let cid = self.channel.ok_or("data channel not open")?;
        let mut channel = self.rtc.channel(cid).ok_or("data channel gone")?;
        channel.write(true, bytes).map_err(|e| format!("channel write: {e:?}"))?;
        Ok(())
    }

    fn on_channel_data(&mut self, data: &[u8]) -> Result<(), String> {
        if !self.e2ee.is_established() {
            // §7.1: first binary message must be the handshake; §7.3 binding
            // enforced when the signaling-side key already arrived.
            self.e2ee.accept_handshake(data, self.signaled_pub).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let Some(sealed) = self.reassembler.push(data) else {
            return Ok(()); // fragment pending or dropped bad frame (§7.2a)
        };
        let plaintext = self.e2ee.open(&sealed).map_err(|e| e.to_string())?;
        // Never silently drop: backpressure/disconnect kills the peer with
        // an explicit reason instead of losing terminal input bytes.
        self.bridge.push_inbound(&plaintext).map_err(|e| e.to_string())
    }

    fn drain_outputs(&mut self) {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Transmit(t)) => {
                    let _ = self.socket.send_to(&t.contents, t.destination);
                }
                Ok(Output::Timeout(t)) => {
                    self.next_timeout = t;
                    return;
                }
                Ok(Output::Event(event)) => match event {
                    Event::ChannelOpen(cid, label) => {
                        if label == "ridge" || self.channel.is_none() {
                            self.channel = Some(cid);
                            if !self.handshake_sent {
                                let frame = self.e2ee.handshake_frame();
                                if self.channel_write(&frame).is_ok() {
                                    self.handshake_sent = true;
                                }
                            }
                        }
                    }
                    Event::ChannelData(data) => {
                        if let Err(reason) = self.on_channel_data(&data.data) {
                            self.dead = Some(reason);
                            return;
                        }
                    }
                    Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                        self.dead = Some("ice disconnected".to_string());
                        return;
                    }
                    _ => {}
                },
                Err(e) => {
                    self.dead = Some(format!("rtc poll: {e:?}"));
                    return;
                }
            }
        }
    }

    fn poll(&mut self, now: Instant) {
        if self.dead.is_some() {
            return;
        }
        // Inbound UDP.
        let mut buf = [0u8; 2048];
        loop {
            match self.socket.recv_from(&mut buf) {
                Ok((n, source)) => {
                    let input = Input::Receive(
                        now,
                        Receive {
                            proto: Protocol::Udp,
                            source,
                            destination: self.local_addr,
                            contents: (&buf[..n]).try_into().expect("datagram fits"),
                        },
                    );
                    if let Err(e) = self.rtc.handle_input(input) {
                        self.dead = Some(format!("rtc input: {e:?}"));
                        return;
                    }
                    self.drain_outputs();
                    if self.dead.is_some() {
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => {
                    self.dead = Some(format!("udp recv: {e}"));
                    return;
                }
            }
        }
        if now >= self.next_timeout {
            if let Err(e) = self.rtc.handle_input(Input::Timeout(now)) {
                self.dead = Some(format!("rtc timeout: {e:?}"));
                return;
            }
            self.drain_outputs();
        }
        // Outbound plaintext from the terminal bridge: seal + fragment.
        if self.channel.is_some() && self.e2ee.is_established() {
            for chunk in self.bridge.drain_outbound() {
                let sealed = match self.e2ee.seal(&chunk) {
                    Ok(s) => s,
                    Err(e) => {
                        self.dead = Some(e.to_string());
                        return;
                    }
                };
                self.next_msg_id = self.next_msg_id.wrapping_add(1);
                for wire in fragment(&sealed, self.next_msg_id) {
                    if let Err(reason) = self.channel_write(&wire) {
                        self.dead = Some(reason);
                        return;
                    }
                }
                self.drain_outputs();
            }
        }
    }
}

/// Host-side peer manager: one PeerConnection per controller cid (§5.3).
pub struct RtcHost {
    peers: HashMap<String, Peer>,
    ice_servers: Vec<IceServer>,
    bridge_factory: BridgeFactory,
}

impl RtcHost {
    pub fn new(ice_servers: Vec<IceServer>, bridge_factory: BridgeFactory) -> Self {
        Self { peers: HashMap::new(), ice_servers, bridge_factory }
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    /// TURN entries present but relay allocation unimplemented (v1 cloud
    /// deploys none, §5.2). Surfaced honestly instead of silently dropped.
    pub fn turn_unsupported(&self) -> bool {
        self.ice_servers
            .iter()
            .flat_map(|s| &s.urls)
            .any(|u| u.starts_with("turn:") || u.starts_with("turns:"))
    }

    fn stun_servers(&self) -> Vec<String> {
        self.ice_servers
            .iter()
            .flat_map(|s| &s.urls)
            .filter(|u| u.starts_with("stun:"))
            .cloned()
            .collect()
    }

    /// Feed one signaling message; returns outbound signaling frames (JSON
    /// text) to send back over the WS, cid-addressed per §5.3.
    pub fn handle_signal(&mut self, msg: &SignalMsg) -> Vec<String> {
        match msg {
            SignalMsg::Offer { sdp, cid: Some(cid) } => match self.accept_offer(cid, sdp) {
                Ok(frames) => frames,
                Err(reason) => {
                    self.remove_peer(cid, &reason);
                    vec![kick_frame(cid)]
                }
            },
            SignalMsg::Ice { candidate: Some(candidate), cid: Some(cid) } => {
                if let Some(peer) = self.peers.get_mut(cid)
                    && let Ok(c) = Candidate::from_sdp_string(candidate)
                {
                    peer.rtc.add_remote_candidate(c);
                    peer.drain_outputs();
                }
                Vec::new()
            }
            SignalMsg::E2eePubkey { pubkey, cid: Some(cid) } => {
                if let Some(peer) = self.peers.get_mut(cid) {
                    peer.signaled_pub = decode_pubkey_b64(pubkey);
                    // §7.3: key arriving after the handshake still binds.
                    if let (Some(signaled), Some(channel_pub)) =
                        (peer.signaled_pub, peer.e2ee.peer_public_key())
                        && signaled != channel_pub
                    {
                        let cid = cid.clone();
                        self.remove_peer(&cid, "e2ee key binding mismatch (possible MITM)");
                        return vec![kick_frame(&cid)];
                    }
                }
                Vec::new()
            }
            SignalMsg::PeerLeave { role, cid: Some(cid) } if role == "controller" => {
                self.remove_peer(cid, "peer-leave");
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn accept_offer(&mut self, cid: &str, sdp: &str) -> Result<Vec<String>, String> {
        // Re-offer from the same cid replaces the old peer (§5.3 reconnect).
        self.remove_peer(cid, "replaced by new offer");
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("udp bind: {e}"))?;
        socket.set_nonblocking(true).map_err(|e| format!("udp nonblocking: {e}"))?;
        let bound = socket.local_addr().map_err(|e| e.to_string())?;
        let local_ip = outbound_ip().unwrap_or(bound.ip());
        let local_addr = SocketAddr::new(local_ip, bound.port());

        let mut rtc = Rtc::builder()
            .set_crypto_provider(if cfg!(windows) {
                str0m::config::CryptoProvider::WinCrypto
            } else {
                str0m::config::CryptoProvider::OpenSsl
            })
            .build();
        if let Ok(c) = Candidate::host(local_addr, "udp") {
            rtc.add_local_candidate(c);
        }
        for stun in self.stun_servers() {
            if let Some(srflx) = stun_srflx(&socket, &stun)
                && let Ok(c) = Candidate::server_reflexive(srflx, local_addr, "udp")
            {
                rtc.add_local_candidate(c);
            }
        }
        let offer = str0m::change::SdpOffer::from_sdp_string(sdp)
            .map_err(|e| format!("offer sdp parse: {e:?}"))?;
        let answer =
            rtc.sdp_api().accept_offer(offer).map_err(|e| format!("accept offer: {e:?}"))?;

        let e2ee = E2eeSession::new(Role::Host).map_err(|e| e.to_string())?;
        let pubkey_frame = e2ee_pubkey_frame(&e2ee.public_key_b64(), cid);
        let bridge = (self.bridge_factory)(cid)?;
        let mut peer = Peer {
            rtc,
            socket,
            local_addr,
            channel: None,
            e2ee,
            reassembler: Reassembler::new(),
            signaled_pub: None,
            handshake_sent: false,
            bridge,
            next_msg_id: 0,
            next_timeout: Instant::now(),
            dead: None,
        };
        peer.drain_outputs();
        self.peers.insert(cid.to_string(), peer);
        Ok(vec![answer_frame(&answer.to_sdp_string(), cid), pubkey_frame])
    }

    fn remove_peer(&mut self, cid: &str, reason: &str) {
        if let Some(mut peer) = self.peers.remove(cid) {
            peer.bridge.on_disconnect(reason);
            peer.rtc.disconnect();
        }
    }

    /// Drive all peers (UDP in, timeouts, bridge out). Call regularly from
    /// the signaling loop tick; dead peers are torn down with their bridge
    /// notified. Returns cids disconnected during this poll with reasons.
    pub fn poll(&mut self) -> Vec<(String, String)> {
        let now = Instant::now();
        let mut dead = Vec::new();
        for (cid, peer) in self.peers.iter_mut() {
            peer.poll(now);
            if let Some(reason) = &peer.dead {
                dead.push((cid.clone(), reason.clone()));
            }
        }
        for (cid, reason) in &dead {
            self.remove_peer(cid, reason);
        }
        dead
    }
}

/// Best-effort outbound local IP (no packet sent): connect a probe UDP
/// socket and read its local address.
pub(crate) fn outbound_ip() -> Option<std::net::IpAddr> {
    let probe = UdpSocket::bind("0.0.0.0:0").ok()?;
    probe.connect("8.8.8.8:53").ok()?;
    probe.local_addr().ok().map(|a| a.ip())
}

/// Minimal STUN binding exchange (RFC 5389) for a server-reflexive
/// candidate. Runs on the peer socket before the Rtc loop starts.
pub(crate) fn stun_srflx(socket: &UdpSocket, stun_url: &str) -> Option<SocketAddr> {
    let host_port = stun_url.strip_prefix("stun:")?;
    let server: SocketAddr = host_port.to_socket_addrs().ok()?.next()?;
    let mut txn = [0u8; 12];
    getrandom::fill(&mut txn).ok()?;
    let mut request = [0u8; 20];
    request[0..2].copy_from_slice(&0x0001u16.to_be_bytes()); // binding request
    request[4..8].copy_from_slice(&0x2112_A442u32.to_be_bytes());
    request[8..20].copy_from_slice(&txn);
    socket.set_nonblocking(false).ok()?;
    socket.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let result = (|| {
        socket.send_to(&request, server).ok()?;
        let mut buf = [0u8; 512];
        let (n, _) = socket.recv_from(&mut buf).ok()?;
        parse_stun_response(&buf[..n], &txn)
    })();
    let _ = socket.set_nonblocking(true);
    result
}

/// Parse XOR-MAPPED-ADDRESS (0x0020) or MAPPED-ADDRESS (0x0001) from a STUN
/// binding success response. Pure; unit-tested with crafted packets.
pub fn parse_stun_response(buf: &[u8], txn: &[u8; 12]) -> Option<SocketAddr> {
    if buf.len() < 20 || buf[0..2] != 0x0101u16.to_be_bytes() {
        return None;
    }
    if buf[8..20] != txn[..] {
        return None;
    }
    let len = u16::from_be_bytes(buf[2..4].try_into().ok()?) as usize;
    let mut offset = 20;
    let end = (20 + len).min(buf.len());
    while offset + 4 <= end {
        let attr_type = u16::from_be_bytes(buf[offset..offset + 2].try_into().ok()?);
        let attr_len = u16::from_be_bytes(buf[offset + 2..offset + 4].try_into().ok()?) as usize;
        let value = buf.get(offset + 4..offset + 4 + attr_len)?;
        if (attr_type == 0x0020 || attr_type == 0x0001) && value.len() >= 8 && value[1] == 0x01 {
            let mut port = u16::from_be_bytes(value[2..4].try_into().ok()?);
            let mut ip = [value[4], value[5], value[6], value[7]];
            if attr_type == 0x0020 {
                port ^= 0x2112;
                for (i, b) in ip.iter_mut().enumerate() {
                    *b ^= [0x21, 0x12, 0xA4, 0x42][i];
                }
            }
            return Some(SocketAddr::from((ip, port)));
        }
        offset += 4 + attr_len.div_ceil(4) * 4;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::MemoryBridge;

    #[test]
    fn stun_response_xor_mapped_parse() {
        let txn = [9u8; 12];
        // 203.0.113.7:54321 xor-mapped with magic cookie.
        let ip = [203 ^ 0x21, 0x12, 113 ^ 0xA4, 7 ^ 0x42];
        let port = 54321u16 ^ 0x2112;
        let mut buf = Vec::new();
        buf.extend_from_slice(&0x0101u16.to_be_bytes());
        buf.extend_from_slice(&12u16.to_be_bytes());
        buf.extend_from_slice(&0x2112_A442u32.to_be_bytes());
        buf.extend_from_slice(&txn);
        buf.extend_from_slice(&0x0020u16.to_be_bytes());
        buf.extend_from_slice(&8u16.to_be_bytes());
        buf.push(0);
        buf.push(0x01);
        buf.extend_from_slice(&port.to_be_bytes());
        buf.extend_from_slice(&ip);
        assert_eq!(
            parse_stun_response(&buf, &txn),
            Some(SocketAddr::from(([203, 0, 113, 7], 54321)))
        );
        assert_eq!(parse_stun_response(&buf, &[1u8; 12]), None);
        assert_eq!(parse_stun_response(&[0u8; 10], &txn), None);
    }

    #[test]
    fn ice_servers_parse_and_turn_flag() {
        let body = r#"{"ok":true,"data":{"iceServers":[{"urls":["stun:stun.l.google.com:19302"]},{"urls":["turn:turn.example.com:3478"],"username":"u","credential":"c"}]}}"#;
        let servers = crate::cloud::parse_ice_servers(body).unwrap();
        assert_eq!(servers.len(), 2);
        let host = RtcHost::new(
            servers,
            Box::new(|_| Ok(Box::new(MemoryBridge::default()) as Box<dyn TerminalBridge>)),
        );
        assert!(host.turn_unsupported());
        assert_eq!(host.stun_servers(), vec!["stun:stun.l.google.com:19302"]);
        assert_eq!(host.peer_count(), 0);
    }

    #[test]
    fn bad_offer_kicks_and_peer_leave_is_quiet() {
        let mut host = RtcHost::new(
            Vec::new(),
            Box::new(|_| Ok(Box::new(MemoryBridge::default()) as Box<dyn TerminalBridge>)),
        );
        let frames = host
            .handle_signal(&SignalMsg::Offer { sdp: "not an sdp".into(), cid: Some("c1".into()) });
        assert_eq!(frames.len(), 1);
        assert!(frames[0].contains("\"kick\""));
        assert_eq!(host.peer_count(), 0);
        let frames = host.handle_signal(&SignalMsg::PeerLeave {
            role: "controller".into(),
            cid: Some("c1".into()),
        });
        assert!(frames.is_empty());
        assert!(host.poll().is_empty());
    }
    #[test]
    fn loopback_p2p_datachannel_e2ee_bridge_roundtrip() {
        use crate::bridge::BridgeError;
        use crate::e2ee::{E2eeSession, Reassembler, Role, fragment};
        use std::sync::{Arc, Mutex};

        // Shared memory bridge the test can inspect (host side).
        struct SharedBridge(Arc<Mutex<MemoryBridge>>);
        impl TerminalBridge for SharedBridge {
            fn push_inbound(&mut self, bytes: &[u8]) -> Result<(), BridgeError> {
                self.0.lock().unwrap().push_inbound(bytes)
            }
            fn drain_outbound(&mut self) -> Vec<Vec<u8>> {
                self.0.lock().unwrap().drain_outbound()
            }
            fn on_disconnect(&mut self, reason: &str) {
                self.0.lock().unwrap().on_disconnect(reason)
            }
            fn is_disconnected(&self) -> bool {
                self.0.lock().unwrap().is_disconnected()
            }
        }
        let shared = Arc::new(Mutex::new(MemoryBridge::default()));
        let shared2 = shared.clone();
        let mut host = RtcHost::new(
            Vec::new(),
            Box::new(move |_| {
                Ok(Box::new(SharedBridge(shared2.clone())) as Box<dyn TerminalBridge>)
            }),
        );

        // Controller peer (str0m active side, like a browser would drive).
        let ctrl_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        ctrl_socket.set_nonblocking(true).unwrap();
        let ctrl_addr = ctrl_socket.local_addr().unwrap();
        let mut ctrl = Rtc::builder()
            .set_crypto_provider(if cfg!(windows) {
                str0m::config::CryptoProvider::WinCrypto
            } else {
                str0m::config::CryptoProvider::OpenSsl
            })
            .build();
        ctrl.add_local_candidate(Candidate::host(ctrl_addr, "udp").unwrap());
        let mut change = ctrl.sdp_api();
        let ctrl_channel = change.add_channel("ridge".to_string());
        let (offer, pending) = change.apply().unwrap();

        // Offer -> host answer + e2ee-pubkey frames.
        let frames = host.handle_signal(&SignalMsg::Offer {
            sdp: offer.to_sdp_string(),
            cid: Some("c1".into()),
        });
        assert_eq!(frames.len(), 2);
        let answer_json: serde_json::Value = serde_json::from_str(&frames[0]).unwrap();
        let answer =
            str0m::change::SdpAnswer::from_sdp_string(answer_json["sdp"].as_str().unwrap())
                .unwrap();
        ctrl.sdp_api().accept_answer(pending, answer).unwrap();
        let pubkey_json: serde_json::Value = serde_json::from_str(&frames[1]).unwrap();
        let host_signaled_pub =
            crate::e2ee::decode_pubkey_b64(pubkey_json["pubkey"].as_str().unwrap()).unwrap();

        // Controller E2EE session + signaling-side key to host.
        let mut ctrl_e2ee = E2eeSession::from_secret_bytes(Role::Controller, [21u8; 32]);
        host.handle_signal(&SignalMsg::E2eePubkey {
            pubkey: ctrl_e2ee.public_key_b64(),
            cid: Some("c1".into()),
        });

        let mut ctrl_reassembler = Reassembler::new();
        let mut ctrl_open = false;
        let mut handshake_sent = false;
        let mut received: Vec<u8> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut input_sent = false;
        while Instant::now() < deadline {
            // Controller UDP in.
            let mut buf = [0u8; 2048];
            while let Ok((n, source)) = ctrl_socket.recv_from(&mut buf) {
                let input = Input::Receive(
                    Instant::now(),
                    Receive {
                        proto: Protocol::Udp,
                        source,
                        destination: ctrl_addr,
                        contents: (&buf[..n]).try_into().unwrap(),
                    },
                );
                let _ = ctrl.handle_input(input);
            }
            let _ = ctrl.handle_input(Input::Timeout(Instant::now()));
            // Controller outputs.
            loop {
                match ctrl.poll_output() {
                    Ok(Output::Transmit(t)) => {
                        let _ = ctrl_socket.send_to(&t.contents, t.destination);
                    }
                    Ok(Output::Timeout(_)) => break,
                    Ok(Output::Event(Event::ChannelOpen(cid, _))) => {
                        assert_eq!(cid, ctrl_channel);
                        ctrl_open = true;
                    }
                    Ok(Output::Event(Event::ChannelData(data))) => {
                        if !ctrl_e2ee.is_established() {
                            ctrl_e2ee
                                .accept_handshake(&data.data, Some(host_signaled_pub))
                                .unwrap();
                        } else if let Some(sealed) = ctrl_reassembler.push(&data.data) {
                            received.extend_from_slice(&ctrl_e2ee.open(&sealed).unwrap());
                        }
                    }
                    Ok(Output::Event(_)) => {}
                    Err(_) => break,
                }
            }
            if ctrl_open && !handshake_sent {
                let frame = ctrl_e2ee.handshake_frame();
                ctrl.channel(ctrl_channel).unwrap().write(true, &frame).unwrap();
                handshake_sent = true;
            }
            if ctrl_e2ee.is_established() && !input_sent {
                // Wait until host side also established (bridge gets input
                // only then); send once, host queues via bridge.
                let sealed = ctrl_e2ee.seal(b"echo hello\r").unwrap();
                for wire in fragment(&sealed, 1) {
                    ctrl.channel(ctrl_channel).unwrap().write(true, &wire).unwrap();
                }
                input_sent = true;
            }
            // Host drive.
            let dead = host.poll();
            assert!(dead.is_empty(), "host peer died: {dead:?}");
            if shared.lock().unwrap().take_inbound() == b"echo hello\r" {
                shared.lock().unwrap().queue_outbound(b"hello\r\n".to_vec());
                // Give the reply a chance to arrive.
                for _ in 0..200 {
                    host.poll();
                    let mut buf = [0u8; 2048];
                    while let Ok((n, source)) = ctrl_socket.recv_from(&mut buf) {
                        let input = Input::Receive(
                            Instant::now(),
                            Receive {
                                proto: Protocol::Udp,
                                source,
                                destination: ctrl_addr,
                                contents: (&buf[..n]).try_into().unwrap(),
                            },
                        );
                        let _ = ctrl.handle_input(input);
                    }
                    let _ = ctrl.handle_input(Input::Timeout(Instant::now()));
                    loop {
                        match ctrl.poll_output() {
                            Ok(Output::Transmit(t)) => {
                                let _ = ctrl_socket.send_to(&t.contents, t.destination);
                            }
                            Ok(Output::Timeout(_)) => break,
                            Ok(Output::Event(Event::ChannelData(data))) => {
                                if let Some(sealed) = ctrl_reassembler.push(&data.data) {
                                    received.extend_from_slice(&ctrl_e2ee.open(&sealed).unwrap());
                                }
                            }
                            Ok(Output::Event(_)) => {}
                            Err(_) => break,
                        }
                    }
                    if received == b"hello\r\n" {
                        return; // full roundtrip verified
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                panic!("reply not received, got {received:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!(
            "loopback timed out: open={ctrl_open} established={} input_sent={input_sent}",
            ctrl_e2ee.is_established()
        );
    }
}
