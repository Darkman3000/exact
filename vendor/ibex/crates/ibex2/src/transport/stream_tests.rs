//! Exercise both socket transports against real HTTP peers, not mock readers.
use super::{dev_tcp::DevTcpTransport, rustls_http::RustlsHttpTransport};
use crate::stdlib::abort::{AbortController, AbortSignal};
use crate::stdlib::fetch::{Request, Transport};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{mpsc, Arc};
use std::time::Duration;

fn transports() -> Vec<Arc<dyn Transport>> {
    vec![
        Arc::new(DevTcpTransport::new()),
        Arc::new(RustlsHttpTransport::new()),
    ]
}
pub(super) fn request_head(socket: &mut TcpStream) -> String {
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
        assert!(head.len() < 64 * 1024);
    }
    String::from_utf8(head).unwrap().to_ascii_lowercase()
}
pub(super) fn server(
    work: impl FnOnce(TcpStream) + Send + 'static,
) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        request_head(&mut socket);
        work(socket);
    });
    (url, thread)
}

#[test]
fn headers_arrive_before_body_and_reads_decode_chunked_framing() {
    for transport in transports() {
        let (release, released) = mpsc::channel();
        let (url, peer) = server(move |mut socket| {
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                .unwrap();
            released.recv_timeout(Duration::from_secs(3)).unwrap();
            socket
                .write_all(b"3\r\none\r\n3;extension=yes\r\ntwo\r\n0\r\nX-End: yes\r\n\r\n")
                .unwrap();
        });
        let response = transport
            .open(&Request::get(&url), &AbortSignal::default())
            .unwrap();
        assert_eq!(response.status, 200);
        release.send(()).unwrap();
        assert_eq!(response.body.collect().unwrap(), b"onetwo");
        peer.join().unwrap();
    }
}

#[test]
fn abort_interrupts_waiting_for_headers_and_closes_the_socket() {
    for transport in transports() {
        let (arrived, arrival) = mpsc::channel();
        let (url, peer) = server(move |mut socket| {
            arrived.send(()).unwrap();
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let control = AbortController::new();
        let signal = control.signal();
        let (done, completion) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            done.send(transport.open(&Request::get(&url), &signal).map(|_| ()))
                .unwrap();
        });
        arrival.recv_timeout(Duration::from_secs(3)).unwrap();
        control.abort();
        assert!(completion
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .is_err());
        worker.join().unwrap();
        peer.join().unwrap();
    }
}

#[test]
fn abort_interrupts_body_reads_and_drop_closes_an_unread_body() {
    for transport in transports() {
        for (abort, event_stream) in [(true, false), (false, false), (true, true), (false, true)] {
            let (url, peer) = server(move |mut socket| {
                let content_type = if event_stream {
                    "text/event-stream"
                } else {
                    "text/plain"
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: 10\r\n\r\n"
                )
                .unwrap();
                assert_eq!(socket.read(&mut [0]).unwrap(), 0);
            });
            let control = AbortController::new();
            let response = transport
                .open(&Request::get(&url), &control.signal())
                .unwrap();
            if abort {
                let (entered, entry) = mpsc::channel();
                let (done, completion) = mpsc::channel();
                let worker = std::thread::spawn(move || {
                    let mut body = response.body;
                    entered.send(()).unwrap();
                    done.send(body.read(&mut [0; 10])).unwrap();
                });
                entry.recv_timeout(Duration::from_secs(3)).unwrap();
                control.abort();
                assert_eq!(
                    completion
                        .recv_timeout(Duration::from_secs(1))
                        .unwrap()
                        .unwrap_err(),
                    control.signal().check().unwrap_err()
                );
                worker.join().unwrap();
            } else {
                drop(response);
            }
            peer.join().unwrap();
        }
    }
}

#[test]
fn truncated_length_and_chunked_bodies_fail_instead_of_clean_eof() {
    for transport in transports() {
        for wire in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nshort"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\nshort"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nyes\r\n"[..],
        ] {
            let (url, peer) = server(move |mut socket| {
                socket.write_all(wire).unwrap();
            });
            let response = transport
                .open(&Request::get(&url), &AbortSignal::default())
                .unwrap();
            assert!(response.body.collect().is_err());
            peer.join().unwrap();
        }
    }
}

#[test]
fn quota_applies_to_declared_and_streamed_bytes_but_not_head_metadata() {
    for transport in transports() {
        for wire in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n1234\r\n4\r\n5678\r\n0\r\n\r\n"[..],
        ] {
            let (url, peer) = server(move |mut socket| { socket.write_all(wire).unwrap(); });
            let mut request = Request::get(&url);
            request.max_body = Some(4);
            let result = transport.open(&request, &AbortSignal::default()).and_then(|r| r.collect());
            assert!(result.unwrap_err().to_string().contains("4-byte limit"));
            peer.join().unwrap();
        }
        let (url, peer) = server(move |mut socket| {
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100000\r\n\r\n")
                .unwrap();
        });
        let mut request = Request::get(&url);
        request.method = "HEAD".into();
        request.max_body = Some(0);
        assert!(transport.send(&request).unwrap().body.is_empty());
        peer.join().unwrap();
    }
}

#[test]
fn pooled_connection_refreshes_cancellation_and_old_signal_cannot_close_new_request() {
    let transport = RustlsHttpTransport::new();
    let (release, released) = mpsc::channel();
    let (url, peer) = server(move |mut socket| {
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\none")
            .unwrap();
        request_head(&mut socket); // A second TCP connection would leave this blocked.
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n")
            .unwrap();
        released.recv_timeout(Duration::from_secs(3)).unwrap();
        socket.write_all(b"two").unwrap();
        request_head(&mut socket);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n")
            .unwrap();
        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
    });
    let first = AbortController::new();
    assert_eq!(
        transport
            .open(&Request::get(&url), &first.signal())
            .unwrap()
            .body
            .collect()
            .unwrap(),
        b"one"
    );
    let second = AbortController::new();
    let response = transport
        .open(&Request::get(&url), &second.signal())
        .unwrap();
    first.abort();
    release.send(()).unwrap();
    assert_eq!(response.body.collect().unwrap(), b"two");
    let third = AbortController::new();
    let mut response = transport
        .open(&Request::get(&url), &third.signal())
        .unwrap();
    second.abort();
    third.abort();
    assert!(response.body.read(&mut [0; 3]).is_err());
    peer.join().unwrap();
}

#[test]
fn an_unread_response_does_not_hold_up_another_request() {
    for transport in transports() {
        let (url, peer) = server(move |mut socket| {
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n")
                .unwrap();
            // No producer is installed to collect this body in the background.
            // Dropping an unread response may close gracefully or reset the
            // connection (observed with Windows sockets). Both mean the peer
            // released it; data and every other error still fail the fixture.
            match socket.read(&mut [0]) {
                Ok(0) => {}
                Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
                outcome => panic!("unread response was not closed: {outcome:?}"),
            }
        });
        let response = transport
            .open(&Request::get(&url), &AbortSignal::default())
            .unwrap();
        let (other_url, other_peer) = server(move |mut socket| {
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
        });
        assert_eq!(
            transport.send(&Request::get(&other_url)).unwrap().body,
            b"ok"
        );
        drop(response);
        other_peer.join().unwrap();
        peer.join().unwrap();
    }
}

#[test]
fn portable_request_timeout_bounds_waiting_for_headers_and_body() {
    for content_type in [None, Some("text/plain"), Some("text/event-stream")] {
        let (url, peer) = server(move |mut socket| {
            if let Some(content_type) = content_type {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: 2\r\n\r\nx"
                )
                .unwrap();
            }
            // The configured attempt timeout closes the stalled request.
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let mut request = Request::get(&url);
        request.timeout = Some(Duration::from_millis(100));
        let result = RustlsHttpTransport::new().send(&request);
        assert!(result.is_err(), "stalled response unexpectedly completed");
        peer.join().unwrap();
    }
}

fn event(body: &mut crate::stdlib::fetch::Body) -> Result<Vec<u8>, crate::boundary::HostError> {
    let mut event = Vec::new();
    while !event.ends_with(b"\n\n") {
        let mut byte = [0];
        if body.read(&mut byte)? == 0 {
            break;
        }
        event.push(byte[0]);
        assert!(event.len() < 1024);
    }
    Ok(event)
}

#[test]
fn a_portable_event_stream_delivers_later_events_and_closes_when_released() {
    let (release, released) = mpsc::channel();
    let (url, peer) = server(move |mut socket| {
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: Text/Event-Stream; charset=utf-8\r\n\r\ndata: first\n\n",
            )
            .unwrap();
        for event in [b"data: later\n\n".as_slice(), b"data: final\n\n"] {
            released.recv_timeout(Duration::from_secs(3)).unwrap();
            socket.write_all(event).unwrap();
        }
        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
    });
    let control = AbortController::new();
    let mut body = RustlsHttpTransport::new()
        .open(&Request::get(&url), &control.signal())
        .unwrap()
        .body;
    assert_eq!(event(&mut body).unwrap(), b"data: first\n\n");
    release.send(()).unwrap();
    assert_eq!(event(&mut body).unwrap(), b"data: later\n\n");
    release.send(()).unwrap();
    assert_eq!(event(&mut body).unwrap(), b"data: final\n\n");
    drop(body);
    peer.join().unwrap();
}

/// A file body held in memory, read from its first byte for each attempt.
struct MemoryFile(Arc<[u8]>);
impl crate::stdlib::fetch::FileBody for MemoryFile {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn reader(&self) -> std::io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(std::io::Cursor::new(self.0.clone())))
    }
}

type Progress = Arc<std::sync::Mutex<Vec<(u64, u64)>>>;

fn upload(url: &str, bytes: Vec<u8>, file: bool) -> (Request, Progress) {
    use crate::stdlib::fetch::{BodyFile, Sent};
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = told.clone();
    let mut request = Request::get(url);
    request.method = "POST".into();
    if file {
        request.body_file = Some(BodyFile(Arc::new(MemoryFile(bytes.into()))));
    } else {
        request.body = Some(bytes);
    }
    request.sent = Some(Sent(
        Arc::new(move |loaded, total| seen.lock().unwrap().push((loaded, total))),
        None,
    ));
    (request, told)
}

#[test]
fn uploads_send_the_declared_bytes_and_report_progress() {
    for transport in transports() {
        let part = (0..3_000_000u32)
            .map(|i| (i * 31 + i / 977) as u8)
            .collect();
        check_upload(&*transport, part, true);
        check_upload(&*transport, Vec::new(), true);
        check_upload(&*transport, vec![7; 1 << 20], false);
    }
}

fn check_upload(transport: &dyn Transport, bytes: Vec<u8>, file: bool) {
    let len = bytes.len() as u64;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/up", listener.local_addr().unwrap());
    let (request, told) = upload(&url, bytes.clone(), file);
    let peer = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let head = request_head(&mut socket);
        let expected = format!("content-length: {len}");
        assert!(head.lines().any(|line| line == expected), "{head}");
        assert!(!head.contains("transfer-encoding"), "{head}");
        let mut body = vec![0; bytes.len()];
        socket.read_exact(&mut body).unwrap();
        assert!(body == bytes, "upload bytes differ");
        socket
            .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .unwrap();
    });
    let response = transport.send(&request);
    peer.join().unwrap();
    let response = response.unwrap();
    assert_eq!(
        (response.status, response.body.as_slice()),
        (201, &b"ok"[..])
    );
    let told = told.lock().unwrap();
    if len == 0 {
        assert!(told.is_empty());
        return;
    }
    assert!(told.len() > 1, "one report for the whole body: {told:?}");
    assert!(told.windows(2).all(|w| w[0].0 < w[1].0), "{told:?}");
    assert!(told.iter().all(|&(_, total)| total == len), "{told:?}");
    assert_eq!(told.last(), Some(&(len, len)));
}

/// A server that answers before it has read the body: progress stops at
/// the bytes written, never `total` (LLP 1133.008.000 D4). The portable
/// transport may read the 413 or fail on the closed connection; either way
/// it tells no byte it did not write.
#[test]
fn an_early_reply_leaves_progress_at_the_bytes_written() {
    let total = 32u64 << 20;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/up", listener.local_addr().unwrap());
    let peer = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        request_head(&mut socket);
        let mut some = vec![0; 64 << 10];
        socket.read_exact(&mut some).unwrap();
        let _ = socket.write_all(
            b"HTTP/1.1 413 Content Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        let _ = socket.shutdown(std::net::Shutdown::Both);
    });
    let (request, told) = upload(&url, vec![1; total as usize], true);
    let result = RustlsHttpTransport::new().send(&request);
    peer.join().unwrap();
    if let Ok(response) = &result {
        assert_eq!(response.status, 413);
    }
    let told = told.lock().unwrap();
    let last = told.last().map_or(0, |&(loaded, _)| loaded);
    assert!(last < total, "told {last} of {total}: {result:?}");
}
