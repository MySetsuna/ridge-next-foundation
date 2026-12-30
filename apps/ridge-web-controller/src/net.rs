//! M4 network adapter: signaling WSS + CHG-077 relay frames.
//! Frame shapes mirror ridge-kernel signaling/wss (relay-open etc.).

pub fn signaling_url(host: &str, token: &str) -> String {
    if token.is_empty() {
        format!("wss://{host}/ws?role=controller")
    } else {
        format!("wss://{host}/ws?token={token}&role=controller")
    }
}

pub fn relay_open_frame() -> &'static str {
    r#"{"t":"relay-open","v":1,"caps":{"terminal-bare":true,"e2ee-v1":true}}"#
}

pub fn relay_data_frame(cid: &str, seq: u64, data_b64: &str) -> String {
    format!(r#"{{"t":"relay-data","cid":"{cid}","seq":{seq},"data":"{data_b64}"}}"#)
}

/// Classify an inbound signaling frame by its `t` field (no JSON dep).
pub fn frame_kind(frame: &str) -> &str {
    for kind in ["relay-open-ack", "relay-data", "relay-ack", "relay-close",
                 "offer", "answer", "ice", "error", "ping"] {
        if frame.contains(&format!("\"{kind}\"")) { return kind; }
    }
    "unknown"
}

#[cfg(target_arch = "wasm32")]
pub mod browser {
    use super::*;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    pub struct Connection {
        pub ws: web_sys::WebSocket,
    }

    pub fn connect(
        host: &str,
        token: &str,
        on_status: impl Fn(String) + 'static,
        on_frame: impl Fn(String) + 'static,
    ) -> Result<Connection, JsValue> {
        let ws = web_sys::WebSocket::new(&signaling_url(host, token))?;
        ws.set_binary_type(web_sys::BinaryType::Arraybuffer);
        let ws_open = ws.clone();
        let status_open = std::rc::Rc::new(on_status);
        let s1 = status_open.clone();
        let onopen = Closure::<dyn FnMut()>::new(move || {
            let _ = ws_open.send_with_str(relay_open_frame());
            s1("Connected · wss-relay · relay-open sent".into());
        });
        ws.set_onopen(Some(onopen.as_ref().unchecked_ref()));
        onopen.forget();
        let onmessage = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
            move |ev: web_sys::MessageEvent| {
                if let Some(text) = ev.data().as_string() {
                    on_frame(text);
                }
            },
        );
        ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
        onmessage.forget();
        let s2 = status_open.clone();
        let onerror = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            s2("WebSocket error (check token / host online)".into());
        });
        ws.set_onerror(Some(onerror.as_ref().unchecked_ref()));
        onerror.forget();
        let s3 = status_open;
        let onclose = Closure::<dyn FnMut(web_sys::CloseEvent)>::new(
            move |ev: web_sys::CloseEvent| {
                s3(format!("Closed · code {}", ev.code()));
            },
        );
        ws.set_onclose(Some(onclose.as_ref().unchecked_ref()));
        onclose.forget();
        Ok(Connection { ws })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url_and_frames() {
        assert_eq!(signaling_url("home2-jack2.9527127.xyz", "tok"),
            "wss://home2-jack2.9527127.xyz/ws?token=tok&role=controller");
        assert_eq!(frame_kind(relay_open_frame()), "unknown"); // outbound
        assert_eq!(frame_kind(r#"{"t":"relay-open-ack","cid":"c1"}"#),
            "relay-open-ack");
        assert!(relay_data_frame("c1", 0, "aGk=").contains("\"seq\":0"));
    }
}
