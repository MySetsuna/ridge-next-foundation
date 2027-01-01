//! Terminal byte bridge (CHG-067, remote increment 4).
//!
//! The bridge is the seam between decrypted DataChannel plaintext and a
//! kernel PTY session. The UI never holds the connection (product-ux §3.8);
//! increment 5 mounts a real PTY session behind this trait. The contract
//! here is about honesty under pressure: bytes are never silently dropped —
//! a full inbound queue is an explicit [`BridgeError::Backpressure`] the
//! caller must surface (pause reads or disconnect with reason), and
//! disconnect is a first-class event, not an EOF guess.

use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    /// Inbound queue is at capacity; the chunk was NOT accepted.
    Backpressure { queued_bytes: usize, capacity: usize },
    /// Bridge already disconnected; nothing is accepted anymore.
    Disconnected,
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BridgeError::Backpressure { queued_bytes, capacity } => {
                write!(f, "terminal bridge backpressure: {queued_bytes}/{capacity} bytes queued")
            }
            BridgeError::Disconnected => write!(f, "terminal bridge disconnected"),
        }
    }
}

impl std::error::Error for BridgeError {}

/// Plaintext byte seam between one E2EE session and one terminal session.
/// Inbound = controller input toward the PTY; outbound = PTY output toward
/// the controller.
pub trait TerminalBridge {
    /// Accept decrypted controller bytes. Must not silently drop: either
    /// the whole chunk is queued/written or an error is returned.
    fn push_inbound(&mut self, bytes: &[u8]) -> Result<(), BridgeError>;
    /// Take pending PTY output chunks to seal and send. Empty = nothing due.
    fn drain_outbound(&mut self) -> Vec<Vec<u8>>;
    /// The E2EE session ended (peer leave, kick, ICE failure, MITM reject).
    /// Implementations stop accepting inbound; already-queued outbound may
    /// still be drained by the caller before teardown.
    fn on_disconnect(&mut self, reason: &str);
    fn is_disconnected(&self) -> bool;
    /// The controller's pane changed size: resize the PTY grid to match.
    /// Default is an honest no-op for bridges with no grid (tests); the
    /// real PTY bridge forwards to the pseudoconsole.
    fn resize(&mut self, _cols: u16, _rows: u16) -> Result<(), BridgeError> {
        Ok(())
    }
}

/// Default inbound capacity: 1 MiB of controller input is far beyond human
/// typing/paste bursts; hitting it means a stuck PTY or a flooding peer.
pub const DEFAULT_BRIDGE_CAPACITY: usize = 1024 * 1024;

/// In-memory bridge: loopback for tests and the queue discipline the real
/// PTY mount inherits in increment 5.
pub struct MemoryBridge {
    /// Last resize asked for (test evidence; no grid behind it).
    pub last_resize: Option<(u16, u16)>,
    inbound: VecDeque<Vec<u8>>,
    inbound_bytes: usize,
    outbound: VecDeque<Vec<u8>>,
    capacity: usize,
    disconnect_reason: Option<String>,
}

impl MemoryBridge {
    pub fn new(capacity: usize) -> Self {
        Self {
            last_resize: None,
            inbound: VecDeque::new(),
            inbound_bytes: 0,
            outbound: VecDeque::new(),
            capacity,
            disconnect_reason: None,
        }
    }

    /// Test/PTY side: queue output toward the controller.
    pub fn queue_outbound(&mut self, bytes: Vec<u8>) {
        self.outbound.push_back(bytes);
    }

    /// Test/PTY side: take everything the controller sent, in order.
    pub fn take_inbound(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.inbound_bytes);
        while let Some(chunk) = self.inbound.pop_front() {
            out.extend_from_slice(&chunk);
        }
        self.inbound_bytes = 0;
        out
    }

    pub fn disconnect_reason(&self) -> Option<&str> {
        self.disconnect_reason.as_deref()
    }
}

impl Default for MemoryBridge {
    fn default() -> Self {
        Self::new(DEFAULT_BRIDGE_CAPACITY)
    }
}

impl TerminalBridge for MemoryBridge {
    fn push_inbound(&mut self, bytes: &[u8]) -> Result<(), BridgeError> {
        if self.disconnect_reason.is_some() {
            return Err(BridgeError::Disconnected);
        }
        if self.inbound_bytes + bytes.len() > self.capacity {
            return Err(BridgeError::Backpressure {
                queued_bytes: self.inbound_bytes,
                capacity: self.capacity,
            });
        }
        self.inbound_bytes += bytes.len();
        self.inbound.push_back(bytes.to_vec());
        Ok(())
    }

    fn drain_outbound(&mut self) -> Vec<Vec<u8>> {
        self.outbound.drain(..).collect()
    }

    fn on_disconnect(&mut self, reason: &str) {
        if self.disconnect_reason.is_none() {
            self.disconnect_reason = Some(reason.to_string());
        }
    }

    fn is_disconnected(&self) -> bool {
        self.disconnect_reason.is_some()
    }

    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), BridgeError> {
        if self.disconnect_reason.is_some() {
            return Err(BridgeError::Disconnected);
        }
        self.last_resize = Some((cols, rows));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_preserves_order_and_bytes() {
        let mut bridge = MemoryBridge::new(1024);
        bridge.push_inbound(b"ls -la\r").unwrap();
        bridge.push_inbound("中文输入".as_bytes()).unwrap();
        assert_eq!(bridge.take_inbound(), "ls -la\r中文输入".as_bytes());
        assert!(bridge.take_inbound().is_empty());

        bridge.queue_outbound(b"out1".to_vec());
        bridge.queue_outbound(b"out2".to_vec());
        assert_eq!(bridge.drain_outbound(), vec![b"out1".to_vec(), b"out2".to_vec()]);
        assert!(bridge.drain_outbound().is_empty());
    }

    #[test]
    fn backpressure_is_explicit_never_silent_drop() {
        let mut bridge = MemoryBridge::new(8);
        bridge.push_inbound(b"12345678").unwrap();
        let err = bridge.push_inbound(b"x").unwrap_err();
        assert_eq!(err, BridgeError::Backpressure { queued_bytes: 8, capacity: 8 });
        // The rejected chunk is not half-queued; queued bytes are intact.
        assert_eq!(bridge.take_inbound(), b"12345678");
        bridge.push_inbound(b"x").unwrap();
    }

    #[test]
    fn disconnect_stops_inbound_and_records_reason() {
        let mut bridge = MemoryBridge::default();
        bridge.queue_outbound(b"bye".to_vec());
        bridge.on_disconnect("peer-leave");
        assert!(bridge.is_disconnected());
        assert_eq!(bridge.disconnect_reason(), Some("peer-leave"));
        assert_eq!(bridge.push_inbound(b"x"), Err(BridgeError::Disconnected));
        // Already-queued outbound can still be drained before teardown.
        assert_eq!(bridge.drain_outbound(), vec![b"bye".to_vec()]);
        bridge.on_disconnect("second reason ignored");
        assert_eq!(bridge.disconnect_reason(), Some("peer-leave"));
    }
}

// ---- Increment 5 (CHG-068): real PTY mount behind the bridge ----
//
// Boundary found by inspection: the desktop pane session (zgx `Terminal`)
// exposes only `input(String)` and events without raw output bytes, and
// zgx-terminal `Session` exposes `write(bytes)` while its output is parsed
// into the grid with no raw tap. Neither can carry the raw bidirectional
// byte stream a remote controller needs, so the kernel mounts its own PTY
// session (see `pty.rs`) behind this bridge. Pane-session reuse waits for a
// zgx raw-output tap; nothing here fabricates that attachment.

use std::io::{Read, Write};
use std::sync::{Arc, Condvar, Mutex};

type ResizeHandler = Arc<dyn Fn(u16, u16) + Send + Sync>;

struct PtyShared {
    /// Set by the PTY session owner (`pty.rs`): applies a controller
    /// resize to the real pseudoconsole. Shared across reattach handles.
    resize_handler: Mutex<Option<ResizeHandler>>,
    inbound: Mutex<(VecDeque<Vec<u8>>, usize, bool)>, // queue, bytes, writer_dead
    inbound_cv: Condvar,
    outbound: Mutex<(VecDeque<Vec<u8>>, usize, bool)>, // queue, bytes, reader_eof
    outbound_cv: Condvar,
    capacity: usize,
}

/// A bridge over a real PTY (or any duplex byte stream in tests).
///
/// - Inbound: bounded queue drained by a writer thread into the PTY. A full
///   queue is explicit [`BridgeError::Backpressure`]; bytes are never
///   silently dropped or half-queued.
/// - Outbound: a reader thread buffers PTY output up to the same capacity;
///   when full it stops reading (the PTY's own buffer then applies
///   backpressure to the program) instead of dropping output.
/// - Disconnect ≠ kill: [`TerminalBridge::on_disconnect`] only stops this
///   bridge accepting input. The PTY session (reader/writer threads and the
///   child kept by the session registry in `pty.rs`) stays alive; output
///   keeps buffering for a future reattach.
pub struct PtyBridge {
    shared: Arc<PtyShared>,
    disconnect_reason: Option<String>,
}

impl PtyBridge {
    pub fn new<R, W>(reader: R, writer: W, capacity: usize) -> Self
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        let shared = Arc::new(PtyShared {
            resize_handler: Mutex::new(None),
            inbound: Mutex::new((VecDeque::new(), 0, false)),
            inbound_cv: Condvar::new(),
            outbound: Mutex::new((VecDeque::new(), 0, false)),
            outbound_cv: Condvar::new(),
            capacity,
        });
        // Writer thread: inbound queue -> PTY, in order, whole chunks.
        {
            let shared = shared.clone();
            let mut writer = writer;
            std::thread::Builder::new()
                .name("ridge-pty-writer".into())
                .spawn(move || {
                    loop {
                        let chunk = {
                            let mut guard = shared.inbound.lock().unwrap();
                            loop {
                                if let Some(chunk) = guard.0.pop_front() {
                                    guard.1 -= chunk.len();
                                    break Some(chunk);
                                }
                                if guard.2 {
                                    break None;
                                }
                                guard = shared.inbound_cv.wait(guard).unwrap();
                            }
                        };
                        let Some(chunk) = chunk else { return };
                        if writer.write_all(&chunk).and_then(|()| writer.flush()).is_err() {
                            let mut guard = shared.inbound.lock().unwrap();
                            guard.2 = true;
                            shared.inbound_cv.notify_all();
                            return;
                        }
                    }
                })
                .expect("spawn pty writer thread");
        }
        // Reader thread: PTY -> outbound buffer, pausing at capacity.
        {
            let shared = shared.clone();
            let mut reader = reader;
            std::thread::Builder::new()
                .name("ridge-pty-reader".into())
                .spawn(move || {
                    let mut buf = [0u8; 8192];
                    loop {
                        // Wait for room before reading so output is never
                        // read-and-dropped.
                        {
                            let mut guard = shared.outbound.lock().unwrap();
                            while guard.1 >= shared.capacity && !guard.2 {
                                guard = shared.outbound_cv.wait(guard).unwrap();
                            }
                            if guard.2 {
                                return;
                            }
                        }
                        match reader.read(&mut buf) {
                            Ok(0) | Err(_) => {
                                let mut guard = shared.outbound.lock().unwrap();
                                guard.2 = true;
                                shared.outbound_cv.notify_all();
                                return;
                            }
                            Ok(n) => {
                                let chunk = buf[..n].to_vec();
                                // ConPTY opens with a DSR cursor-position
                                // query and stalls output until answered; a
                                // terminal-emulator controller would answer
                                // too, but the kernel byte stream must not
                                // deadlock before one attaches.
                                let dsr = chunk.windows(4).any(|w| w == b"[6n");
                                let mut guard = shared.outbound.lock().unwrap();
                                guard.1 += n;
                                guard.0.push_back(chunk);
                                shared.outbound_cv.notify_all();
                                drop(guard);
                                if dsr {
                                    let mut inbound = shared.inbound.lock().unwrap();
                                    if !inbound.2 {
                                        inbound.1 += 6;
                                        inbound.0.push_back(b"[1;1R".to_vec());
                                        shared.inbound_cv.notify_all();
                                    }
                                }
                            }
                        }
                    }
                })
                .expect("spawn pty reader thread");
        }
        Self { shared, disconnect_reason: None }
    }

    /// Whether the PTY side ended (reader EOF / writer failure).
    pub fn pty_ended(&self) -> bool {
        self.shared.outbound.lock().unwrap().2 || self.shared.inbound.lock().unwrap().2
    }

    pub fn disconnect_reason(&self) -> Option<&str> {
        self.disconnect_reason.as_deref()
    }

    /// A fresh bridge handle over the same PTY session (CHG-070 reattach):
    /// reader/writer threads and the buffered outbound queue are shared, so
    /// output produced while disconnected is replayed by the new handle's
    /// first `drain_outbound`. The old handle stays disconnected.
    /// Wire the session's resize sink (the pseudoconsole). Called once by
    /// the registry right after spawn; reattach handles share it.
    pub fn set_resize_handler(&self, handler: ResizeHandler) {
        *self.shared.resize_handler.lock().unwrap() = Some(handler);
    }

    pub fn reattach_handle(&self) -> PtyBridge {
        PtyBridge { shared: self.shared.clone(), disconnect_reason: None }
    }
}

impl TerminalBridge for PtyBridge {
    fn push_inbound(&mut self, bytes: &[u8]) -> Result<(), BridgeError> {
        if self.disconnect_reason.is_some() {
            return Err(BridgeError::Disconnected);
        }
        let mut guard = self.shared.inbound.lock().unwrap();
        if guard.2 {
            return Err(BridgeError::Disconnected);
        }
        if guard.1 + bytes.len() > self.shared.capacity {
            return Err(BridgeError::Backpressure {
                queued_bytes: guard.1,
                capacity: self.shared.capacity,
            });
        }
        guard.1 += bytes.len();
        guard.0.push_back(bytes.to_vec());
        self.shared.inbound_cv.notify_all();
        Ok(())
    }

    fn drain_outbound(&mut self) -> Vec<Vec<u8>> {
        let mut guard = self.shared.outbound.lock().unwrap();
        let out: Vec<Vec<u8>> = guard.0.drain(..).collect();
        guard.1 = 0;
        self.shared.outbound_cv.notify_all();
        out
    }

    fn on_disconnect(&mut self, reason: &str) {
        // Disconnect ≠ kill: the PTY session and its threads keep running;
        // only this bridge stops accepting controller input.
        if self.disconnect_reason.is_none() {
            self.disconnect_reason = Some(reason.to_string());
        }
    }

    fn is_disconnected(&self) -> bool {
        self.disconnect_reason.is_some()
    }

    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), BridgeError> {
        if self.disconnect_reason.is_some() {
            return Err(BridgeError::Disconnected);
        }
        if let Some(handler) = self.shared.resize_handler.lock().unwrap().clone() {
            handler(cols, rows);
        }
        Ok(())
    }
}

#[cfg(test)]
mod pty_bridge_tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::mpsc;

    /// Fake PTY: writer captures controller input; reader is fed by the
    /// test through a channel-backed Read.
    struct ChanReader(mpsc::Receiver<Vec<u8>>, Cursor<Vec<u8>>);
    impl Read for ChanReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            loop {
                let n = self.1.read(buf)?;
                if n > 0 {
                    return Ok(n);
                }
                match self.0.recv() {
                    Ok(chunk) => self.1 = Cursor::new(chunk),
                    Err(_) => return Ok(0),
                }
            }
        }
    }
    struct ChanWriter(mpsc::Sender<Vec<u8>>);
    impl Write for ChanWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.send(buf.to_vec()).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn wait_outbound(bridge: &mut PtyBridge) -> Vec<u8> {
        for _ in 0..200 {
            let chunks = bridge.drain_outbound();
            if !chunks.is_empty() {
                return chunks.concat();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no outbound bytes");
    }

    #[test]
    fn fake_pty_roundtrip_and_disconnect_keeps_session() {
        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>();
        let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
        let mut bridge =
            PtyBridge::new(ChanReader(out_rx, Cursor::new(Vec::new())), ChanWriter(in_tx), 1024);
        // Controller input reaches the PTY verbatim (incl. control bytes).
        bridge.push_inbound(b"echo hi\r\x03").unwrap();
        assert_eq!(
            in_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(),
            b"echo hi\r\x03"
        );
        // PTY output reaches the controller side.
        out_tx.send(b"hi\r\n".to_vec()).unwrap();
        assert_eq!(wait_outbound(&mut bridge), b"hi\r\n");
        // Disconnect stops input but does not kill the session: output
        // produced afterwards is still buffered and drainable.
        bridge.on_disconnect("peer-leave");
        assert!(bridge.is_disconnected());
        assert_eq!(bridge.push_inbound(b"x"), Err(BridgeError::Disconnected));
        out_tx.send(b"still alive\r\n".to_vec()).unwrap();
        assert_eq!(wait_outbound(&mut bridge), b"still alive\r\n");
        assert!(!bridge.pty_ended());
    }

    #[test]
    fn fake_pty_inbound_backpressure_is_explicit() {
        // Writer that blocks forever: queue fills and push reports it.
        struct BlockWriter;
        impl Write for BlockWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                std::thread::sleep(std::time::Duration::from_secs(60));
                Ok(0)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (_tx, rx) = mpsc::channel::<Vec<u8>>();
        let mut bridge = PtyBridge::new(ChanReader(rx, Cursor::new(Vec::new())), BlockWriter, 8);
        // First chunk may be taken by the writer thread; fill until full.
        let mut accepted = 0;
        loop {
            match bridge.push_inbound(b"12345678") {
                Ok(()) => accepted += 1,
                Err(BridgeError::Backpressure { capacity, .. }) => {
                    assert_eq!(capacity, 8);
                    break;
                }
                Err(e) => panic!("unexpected {e}"),
            }
            assert!(accepted < 4, "queue never reported backpressure");
        }
    }
}
