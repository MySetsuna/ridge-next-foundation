//! M3/M4: WSS relay controller reusing ridge-kernel E2EE wire code.
//! Sans-IO state machine mirrors kernel WssController semantics:
//! e2ee-pubkey + relay-open, first relay-data = handshake, then
//! fragment(seal(plain)) with seq/ack/retransmit (CHG-077).

use std::collections::{BTreeMap, VecDeque};

use base64::Engine;
use ridge_kernel::e2ee::{
    decode_pubkey_b64, fragment, resize_frame, E2eeSession, Reassembler, Role,
};

pub fn signaling_url(host: &str, token: &str) -> String {
    if token.is_empty() {
        format!("wss://{host}/ws?role=controller")
    } else {
        format!("wss://{host}/ws?token={token}&role=controller")
    }
}

pub fn frame_kind(frame: &str) -> &str {
    for kind in ["relay-open-ack", "relay-data", "relay-ack", "relay-close",
                 "e2ee-pubkey", "offer", "answer", "ice", "error", "ping"] {
        if frame.contains(&format!("\"{kind}\"")) { return kind; }
    }
    "unknown"
}

const WINDOW: usize = 32;
const RETRANSMIT_MS: u64 = 1000;

pub struct RelayController {
    e2ee: E2eeSession,
    reassembler: Reassembler,
    signaled_pub: Option<[u8; 32]>,
    opened: bool,
    handshake_queued: bool,
    next_seq: u64,
    unacked: BTreeMap<u64, (Vec<u8>, u64)>,
    queued: VecDeque<Vec<u8>>,
    recv_expected: u64,
    recv_buffer: BTreeMap<u64, Vec<u8>>,
    outbound_plain: VecDeque<Vec<u8>>,
    next_msg_id: u32,
    dead: Option<String>,
}

impl RelayController {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            e2ee: E2eeSession::new(Role::Controller).map_err(|e| e.to_string())?,
            reassembler: Reassembler::new(),
            signaled_pub: None,
            opened: false,
            handshake_queued: false,
            next_seq: 0,
            unacked: BTreeMap::new(),
            queued: VecDeque::new(),
            recv_expected: 0,
            recv_buffer: BTreeMap::new(),
            outbound_plain: VecDeque::new(),
            next_msg_id: 0,
            dead: None,
        })
    }

    pub fn open_frames(&self) -> Vec<String> {
        vec![
            serde_json::json!({"t":"e2ee-pubkey","pubkey":self.e2ee.public_key_b64()}).to_string(),
            serde_json::json!({"t":"relay-open","v":1,"caps":{"terminal-bare":true,"e2ee-v1":true}}).to_string(),
        ]
    }

    pub fn is_connected(&self) -> bool {
        self.opened && self.e2ee.is_established() && self.dead.is_none()
    }
    pub fn dead_reason(&self) -> Option<&str> { self.dead.as_deref() }

    /// Queue a pane-size report. It rides as its own plaintext chunk so
    /// the host can tell it apart from typing; queued before the E2EE
    /// handshake finishes, it flushes right after, ahead of later input.
    pub fn send_resize(&mut self, cols: u16, rows: u16, now_ms: u64) -> Vec<String> {
        self.send_input(&resize_frame(cols, rows), now_ms)
    }

    pub fn send_input(&mut self, bytes: &[u8], now_ms: u64) -> Vec<String> {
        if self.dead.is_some() { return Vec::new(); }
        self.outbound_plain.push_back(bytes.to_vec());
        self.flush(now_ms)
    }

    fn flush(&mut self, now_ms: u64) -> Vec<String> {
        if self.opened && self.handshake_queued && self.e2ee.is_established() {
            while self.queued.is_empty() {
                let Some(chunk) = self.outbound_plain.pop_front() else { break };
                match self.e2ee.seal(&chunk) {
                    Ok(sealed) => {
                        self.next_msg_id = self.next_msg_id.wrapping_add(1);
                        for wire in fragment(&sealed, self.next_msg_id) {
                            self.queued.push_back(wire);
                        }
                    }
                    Err(e) => { self.dead = Some(e.to_string()); break; }
                }
            }
        }
        let mut frames = Vec::new();
        while self.unacked.len() < WINDOW {
            let Some(wire) = self.queued.pop_front() else { break };
            let seq = self.next_seq;
            self.next_seq += 1;
            frames.push(data_frame(seq, &wire));
            self.unacked.insert(seq, (wire, now_ms));
        }
        frames
    }

    pub fn poll(&mut self, now_ms: u64) -> Vec<String> {
        let mut frames = Vec::new();
        for (seq, (wire, last)) in self.unacked.iter_mut() {
            if now_ms.saturating_sub(*last) >= RETRANSMIT_MS {
                *last = now_ms;
                frames.push(data_frame(*seq, wire));
            }
        }
        frames.extend(self.flush(now_ms));
        frames
    }

    fn on_payload(&mut self, payload: &[u8], out: &mut Vec<Vec<u8>>) -> Result<(), String> {
        if !self.e2ee.is_established() {
            self.e2ee.accept_handshake(payload, self.signaled_pub)
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if let Some(sealed) = self.reassembler.push(payload) {
            out.push(self.e2ee.open(&sealed).map_err(|e| e.to_string())?);
        }
        Ok(())
    }

    /// Feed one inbound text frame; returns (outbound frames, plaintexts).
    pub fn handle_text(&mut self, text: &str, now_ms: u64) -> (Vec<String>, Vec<Vec<u8>>) {
        let mut plain = Vec::new();
        if self.dead.is_some() { return (Vec::new(), plain); }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return (Vec::new(), plain);
        };
        match v.get("t").and_then(|t| t.as_str()).unwrap_or("") {
            "relay-open-ack" => {
                self.opened = true;
                if !self.handshake_queued {
                    self.queued.push_back(self.e2ee.handshake_frame());
                    self.handshake_queued = true;
                }
                (self.flush(now_ms), plain)
            }
            "relay-data" => {
                let (Some(seq), Some(data)) = (
                    v.get("seq").and_then(|s| s.as_u64()),
                    v.get("data").and_then(|d| d.as_str()),
                ) else { return (Vec::new(), plain) };
                let Ok(wire) = base64::engine::general_purpose::STANDARD.decode(data)
                else { return (Vec::new(), plain) };
                if seq >= self.recv_expected && seq < self.recv_expected + WINDOW as u64 {
                    self.recv_buffer.entry(seq).or_insert(wire);
                }
                while let Some(payload) = self.recv_buffer.remove(&self.recv_expected) {
                    self.recv_expected += 1;
                    if let Err(e) = self.on_payload(&payload, &mut plain) {
                        self.dead = Some(e);
                        break;
                    }
                }
                let mut frames = vec![serde_json::json!(
                    {"t":"relay-ack","ack":self.recv_expected}).to_string()];
                frames.extend(self.flush(now_ms));
                (frames, plain)
            }
            "relay-ack" => {
                if let Some(ack) = v.get("ack").and_then(|a| a.as_u64()) {
                    self.unacked.retain(|seq, _| *seq >= ack);
                }
                (self.flush(now_ms), plain)
            }
            "e2ee-pubkey" => {
                if let Some(pk) = v.get("pubkey").and_then(|p| p.as_str()) {
                    self.signaled_pub = decode_pubkey_b64(pk);
                    if let (Some(s), Some(c)) =
                        (self.signaled_pub, self.e2ee.peer_public_key())
                        && s != c
                    {
                        self.dead = Some("e2ee key binding mismatch".into());
                    }
                }
                (Vec::new(), plain)
            }
            "relay-close" => {
                self.dead = Some(v.get("reason").and_then(|r| r.as_str())
                    .unwrap_or("host closed relay").to_string());
                (Vec::new(), plain)
            }
            _ => (Vec::new(), plain),
        }
    }
}

fn data_frame(seq: u64, wire: &[u8]) -> String {
    serde_json::json!({"t":"relay-data","seq":seq,
        "data":base64::engine::general_purpose::STANDARD.encode(wire)}).to_string()
}

#[cfg(target_arch = "wasm32")]
pub mod browser {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    pub struct Connection {
        ws: web_sys::WebSocket,
        ctrl: Rc<RefCell<RelayController>>,
    }
    impl Connection {
        pub fn send_input(&self, bytes: &[u8]) {
            for f in self.ctrl.borrow_mut().send_input(bytes, now_ms()) {
                let _ = self.ws.send_with_str(&f);
            }
        }
        pub fn send_resize(&self, cols: u16, rows: u16) {
            for f in self.ctrl.borrow_mut().send_resize(cols, rows, now_ms()) {
                let _ = self.ws.send_with_str(&f);
            }
        }
        pub fn is_connected(&self) -> bool { self.ctrl.borrow().is_connected() }
    }

    fn now_ms() -> u64 { js_sys::Date::now() as u64 }

    pub fn connect(
        host: &str,
        token: &str,
        on_status: impl Fn(String) + 'static,
        on_plain: impl Fn(Vec<u8>) + 'static,
    ) -> Result<Connection, JsValue> {
        let ctrl = Rc::new(RefCell::new(
            RelayController::new().map_err(|e| JsValue::from_str(&e))?));
        let ws = web_sys::WebSocket::new(&signaling_url(host, token))?;
        ws.set_binary_type(web_sys::BinaryType::Arraybuffer);
        let status = Rc::new(on_status);
        let plain = Rc::new(on_plain);

        let (ws1, c1, s1) = (ws.clone(), ctrl.clone(), status.clone());
        let onopen = Closure::<dyn FnMut()>::new(move || {
            for f in c1.borrow().open_frames() { let _ = ws1.send_with_str(&f); }
            s1("Connected · relay-open sent, E2EE handshake…".into());
        });
        ws.set_onopen(Some(onopen.as_ref().unchecked_ref()));
        onopen.forget();

        let (ws2, c2, s2, p2) = (ws.clone(), ctrl.clone(), status.clone(), plain.clone());
        let onmessage = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
            move |ev: web_sys::MessageEvent| {
                if let Some(text) = ev.data().as_string() {
                    let was = c2.borrow().is_connected();
                    let (frames, plains) = c2.borrow_mut().handle_text(&text, now_ms());
                    for f in frames { let _ = ws2.send_with_str(&f); }
                    if !was && c2.borrow().is_connected() {
                        s2("E2EE established · relay echo ready".into());
                    }
                    if let Some(d) = c2.borrow().dead_reason() {
                        s2(format!("Relay dead: {d}"));
                    }
                    for p in plains { p2(p); }
                }
            });
        ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
        onmessage.forget();

        // Retransmit poll (CHG-077 reliability).
        let (ws3, c3) = (ws.clone(), ctrl.clone());
        let tick = Closure::<dyn FnMut()>::new(move || {
            for f in c3.borrow_mut().poll(now_ms()) {
                let _ = ws3.send_with_str(&f);
            }
        });
        if let Some(win) = web_sys::window() {
            let _ = win.set_interval_with_callback_and_timeout_and_arguments_0(
                tick.as_ref().unchecked_ref(), 1000);
        }
        tick.forget();

        let s4 = status.clone();
        let onerror = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            s4("WebSocket error (check token / host online)".into());
        });
        ws.set_onerror(Some(onerror.as_ref().unchecked_ref()));
        onerror.forget();
        let onclose = Closure::<dyn FnMut(web_sys::CloseEvent)>::new(
            move |ev: web_sys::CloseEvent| {
                status(format!("Closed · code {}", ev.code()));
            });
        ws.set_onclose(Some(onclose.as_ref().unchecked_ref()));
        onclose.forget();
        Ok(Connection { ws, ctrl })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_data(frame: &str) -> (u64, Vec<u8>) {
        let v: serde_json::Value = serde_json::from_str(frame).unwrap();
        (v["seq"].as_u64().unwrap(),
         base64::engine::general_purpose::STANDARD
            .decode(v["data"].as_str().unwrap()).unwrap())
    }

    #[test]
    fn e2ee_echo_loopback() {
        // Host side: raw kernel E2EE session, as WssHost does.
        let mut host = E2eeSession::new(Role::Host).unwrap();
        let mut ctrl = RelayController::new().unwrap();
        assert_eq!(ctrl.open_frames().len(), 2);
        let (frames, _) = ctrl.handle_text(
            r#"{"t":"relay-open-ack","cid":"c1","v":1,"caps":{"e2ee-v1":true}}"#, 0);
        assert_eq!(frames.len(), 1);
        let (seq, wire) = parse_data(&frames[0]);
        assert_eq!(seq, 0);
        host.accept_handshake(&wire, None).unwrap();
        // Host handshake back (seq 0) + pubkey binding.
        let pk = serde_json::json!({"t":"e2ee-pubkey","pubkey":host.public_key_b64()});
        ctrl.handle_text(&pk.to_string(), 0);
        let hs = data_frame(0, &host.handshake_frame());
        let (_, plain) = ctrl.handle_text(&hs, 0);
        assert!(plain.is_empty());
        assert!(ctrl.is_connected());
        // Controller -> host echo request.
        let frames = ctrl.send_input(b"echo RIDGE_E2EE_OK\r", 0);
        assert_eq!(frames.len(), 1);
        let (_, wire) = parse_data(&frames[0]);
        let mut re = Reassembler::new();
        let sealed = re.push(&wire).unwrap();
        assert_eq!(host.open(&sealed).unwrap(), b"echo RIDGE_E2EE_OK\r");
        // Resize rides as its own chunk the host parses, not as typing.
        let frames = ctrl.send_resize(64, 20, 0);
        assert_eq!(frames.len(), 1);
        let (_, wire) = parse_data(&frames[0]);
        let mut re = Reassembler::new();
        let sealed = re.push(&wire).unwrap();
        assert_eq!(
            ridge_kernel::e2ee::parse_resize_frame(&host.open(&sealed).unwrap()),
            Some((64, 20))
        );
        // Host -> controller reply.
        let sealed = host.seal(b"RIDGE_E2EE_OK\r\n").unwrap();
        let wire = fragment(&sealed, 1).remove(0);
        let (_, plain) = ctrl.handle_text(&data_frame(1, &wire), 0);
        assert_eq!(plain, vec![b"RIDGE_E2EE_OK\r\n".to_vec()]);
    }

    #[test]
    fn url_and_kind() {
        assert!(signaling_url("h.example", "t").contains("role=controller"));
        assert_eq!(frame_kind(r#"{"t":"relay-data"}"#), "relay-data");
    }
}
