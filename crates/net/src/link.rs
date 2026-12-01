//! The streams of one peer connection.
//!
//! - Control: one bidirectional stream opened by the dialing side; the first
//!   frame written makes it visible to the other side.
//! - Input: a unidirectional stream per direction, opened lazily, tagged
//!   [`STREAM_INPUT`]. Highest priority, frames are tiny.
//! - Clipboard: one unidirectional stream per item, tagged
//!   [`STREAM_CLIPBOARD`], lowest priority.

use std::net::SocketAddr;
use std::time::Duration;

use baton_core::protocol::{
    self, ClipboardItem, Control, Input, MAX_CLIPBOARD_FRAME, MAX_CONTROL_FRAME, MAX_INPUT_FRAME,
    STREAM_CLIPBOARD, STREAM_INPUT,
};
use quinn::{RecvStream, SendStream};
use tokio::sync::mpsc;

use crate::Link;

/// Forwarded input goes straight to the injector thread through this sink,
/// bypassing the engine for the lowest latency.
pub type InputSink = std::sync::mpsc::Sender<Input>;

#[derive(Debug)]
pub enum LinkEvent {
    Control(Control),
    /// Only when no input sink was given.
    Input(Input),
    Clipboard(ClipboardItem),
    Closed(String),
}

/// Handle used by the engine to talk to one peer.
#[derive(Clone)]
pub struct LinkHandle {
    pub id: u64,
    pub fingerprint: String,
    pub remote: SocketAddr,
    pub outbound: bool,
    conn: quinn::Connection,
    ctrl_tx: mpsc::UnboundedSender<Control>,
    input_tx: mpsc::UnboundedSender<Input>,
}

impl LinkHandle {
    pub fn send(&self, msg: Control) -> bool {
        self.ctrl_tx.send(msg).is_ok()
    }

    pub fn send_input(&self, input: Input) -> bool {
        self.input_tx.send(input).is_ok()
    }

    pub fn send_clipboard(&self, item: ClipboardItem) {
        let conn = self.conn.clone();
        tokio::spawn(async move {
            let res: Result<(), String> = async {
                let mut s = conn.open_uni().await.map_err(|e| e.to_string())?;
                let _ = s.set_priority(-10);
                s.write_all(&[STREAM_CLIPBOARD])
                    .await
                    .map_err(|e| e.to_string())?;
                s.write_all(&protocol::frame(&item))
                    .await
                    .map_err(|e| e.to_string())?;
                s.finish().map_err(|e| e.to_string())?;
                Ok(())
            }
            .await;
            if let Err(e) = res {
                tracing::debug!("clipboard send failed: {e}");
            }
        });
    }

    pub fn rtt(&self) -> Duration {
        self.conn.rtt()
    }

    pub fn close(&self, reason: &str) {
        self.conn.close(0u32.into(), reason.as_bytes());
    }

    pub fn is_closed(&self) -> bool {
        self.conn.close_reason().is_some()
    }
}

async fn read_frame(recv: &mut RecvStream, max: usize) -> Result<Option<Vec<u8>>, String> {
    let mut len = [0u8; 4];
    match recv.read_exact(&mut len).await {
        Ok(()) => {}
        Err(quinn::ReadExactError::FinishedEarly(0)) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    }
    let n = u32::from_le_bytes(len) as usize;
    if n > max {
        return Err(format!("frame of {n} bytes exceeds {max}"));
    }
    let mut buf = vec![0u8; n];
    recv.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
    Ok(Some(buf))
}

async fn write_frame(send: &mut SendStream, bytes: &[u8]) -> Result<(), String> {
    send.write_all(bytes).await.map_err(|e| e.to_string())
}

/// Start the tasks that drive `link` and return the handle to use it.
pub fn spawn_link(
    link: Link,
    events: mpsc::UnboundedSender<(u64, LinkEvent)>,
    input_sink: Option<InputSink>,
) -> LinkHandle {
    let Link {
        id,
        conn,
        fingerprint,
        remote,
        outbound,
    } = link;
    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<Control>();
    let (input_tx, mut input_rx) = mpsc::unbounded_channel::<Input>();

    // Connection close watcher: reports Closed exactly once.
    {
        let conn = conn.clone();
        let events = events.clone();
        tokio::spawn(async move {
            let reason = conn.closed().await;
            let _ = events.send((id, LinkEvent::Closed(reason.to_string())));
        });
    }

    // Control stream.
    {
        let conn = conn.clone();
        let events = events.clone();
        tokio::spawn(async move {
            let streams = if outbound {
                conn.open_bi().await
            } else {
                conn.accept_bi().await
            };
            let (mut send, mut recv) = match streams {
                Ok(s) => s,
                Err(e) => {
                    tracing::debug!("control stream failed: {e}");
                    return;
                }
            };
            let _ = send.set_priority(5);
            let reader_events = events.clone();
            let reader_conn = conn.clone();
            tokio::spawn(async move {
                loop {
                    match read_frame(&mut recv, MAX_CONTROL_FRAME).await {
                        Ok(Some(buf)) => match protocol::decode::<Control>(&buf) {
                            Ok(msg) => {
                                if reader_events.send((id, LinkEvent::Control(msg))).is_err() {
                                    break;
                                }
                            }
                            Err(e) => tracing::warn!("undecodable control message: {e}"),
                        },
                        Ok(None) => break,
                        Err(e) => {
                            tracing::debug!("control stream read: {e}");
                            reader_conn.close(2u32.into(), b"control stream error");
                            break;
                        }
                    }
                }
            });
            while let Some(msg) = ctrl_rx.recv().await {
                if let Err(e) = write_frame(&mut send, &protocol::frame(&msg)).await {
                    tracing::debug!("control write: {e}");
                    break;
                }
            }
        });
    }

    // Outgoing input stream.
    {
        let conn = conn.clone();
        tokio::spawn(async move {
            let mut stream: Option<SendStream> = None;
            while let Some(input) = input_rx.recv().await {
                if stream.is_none() {
                    match conn.open_uni().await {
                        Ok(mut s) => {
                            let _ = s.set_priority(10);
                            if s.write_all(&[STREAM_INPUT]).await.is_err() {
                                continue;
                            }
                            stream = Some(s);
                        }
                        Err(_) => break,
                    }
                }
                if let Some(s) = stream.as_mut() {
                    if write_frame(s, &protocol::frame(&input)).await.is_err() {
                        stream = None;
                    }
                }
            }
        });
    }

    // Incoming unidirectional streams.
    {
        let conn = conn.clone();
        let events = events.clone();
        tokio::spawn(async move {
            loop {
                let mut recv = match conn.accept_uni().await {
                    Ok(r) => r,
                    Err(_) => break,
                };
                let events = events.clone();
                let sink = input_sink.clone();
                tokio::spawn(async move {
                    let mut tag = [0u8; 1];
                    if recv.read_exact(&mut tag).await.is_err() {
                        return;
                    }
                    match tag[0] {
                        STREAM_INPUT => loop {
                            match read_frame(&mut recv, MAX_INPUT_FRAME).await {
                                Ok(Some(buf)) => {
                                    let Ok(input) = protocol::decode::<Input>(&buf) else {
                                        continue;
                                    };
                                    match &sink {
                                        Some(s) => {
                                            if s.send(input).is_err() {
                                                break;
                                            }
                                        }
                                        None => {
                                            if events.send((id, LinkEvent::Input(input))).is_err() {
                                                break;
                                            }
                                        }
                                    }
                                }
                                _ => break,
                            }
                        },
                        STREAM_CLIPBOARD => {
                            if let Ok(Some(buf)) = read_frame(&mut recv, MAX_CLIPBOARD_FRAME).await
                            {
                                match protocol::decode::<ClipboardItem>(&buf) {
                                    Ok(item) => {
                                        let _ = events.send((id, LinkEvent::Clipboard(item)));
                                    }
                                    Err(e) => tracing::warn!("bad clipboard item: {e}"),
                                }
                            }
                        }
                        other => tracing::debug!("unknown stream tag {other}"),
                    }
                });
            }
        });
    }

    LinkHandle {
        id,
        fingerprint,
        remote,
        outbound,
        conn,
        ctrl_tx,
        input_tx,
    }
}
