//! `fetch(url, {exactBodyFrom})` from TypeScript (LLP 1108 D6 R2): Hermes
//! and the prelude send the path and optional byte range. The native executor (the
//! one the Apple, Linux and render hosts share, here the render host's)
//! reads the file into the body when it runs the request. The bytes never
//! cross the module.
#![cfg(all(exact_js_engine, unix))]
use super::storage::{args, text, Root};
use exact_runner::{Answer, DataSource, FailureKind, FileRange, Outcome, RequestOut, Store};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::FileExt;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// What a server on 127.0.0.1 received: each request's head and body.
struct Server {
    port: u16,
    received: Receiver<(String, Vec<u8>)>,
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    let mut values = head.lines().filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    });
    let value = values.next()?;
    assert!(values.next().is_none(), "duplicate {name} in {head}");
    Some(value)
}

impl Server {
    fn start(requests: usize, max_body: usize) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, received) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(requests) {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push_str(&line);
                }
                let length = header(&head, "content-length")
                    .unwrap_or("0")
                    .parse()
                    .unwrap();
                assert!(
                    length <= max_body,
                    "expected at most {max_body} bytes, got {head}"
                );
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-length: 8\r\nconnection: close\r\n\r\nreceived",
                );
                let _ = tx.send((head, body));
            }
        });
        Server { port, received }
    }
}

/// The executor core under the module's file grant and this server's origin,
/// with the app's files at `root` (or none).
fn executor(port: u16, root: Option<&Root>) -> exact_render::Executor {
    let grants = format!("fs.read app:/data\nnet.fetch http://127.0.0.1:{port}");
    let executor = exact_render::Executor::start(&grants);
    if let Some(root) = root {
        executor.set_app_roots([
            root.0.join("data"),
            root.0.join("cache"),
            root.0.join("tmp"),
        ]);
    }
    executor
}

/// Run `request` on loopback in place of the fixture's origin and
/// wait for its outcome.
fn run(
    executor: &exact_render::Executor,
    port: u16,
    mut request: exact_runner::Request,
) -> Outcome {
    request.url = format!("http://127.0.0.1:{port}/upload");
    executor
        .run(
            RequestOut {
                completion: None,
                class: exact_runner::RequestClass::Ordered,
                ticket: 1,
                target: "upload".into(),
                request,
                forced: false,
            },
            None,
        )
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some((_, outcome, _)) = executor.drain().pop() {
            return outcome;
        }
        assert!(Instant::now() < until, "no outcome");
        executor.wait(until);
    }
}

/// A pattern that changes with the offset.
pub(super) fn photo(size: u32) -> Vec<u8> {
    (0..size)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect()
}

#[test]
fn a_two_megabyte_body_from_a_file_arrives_byte_for_byte_and_only_its_path_crosses() {
    let root = Root::new();
    let mut m = root.module();
    m.activate().unwrap();
    let mut s = Store::new(super::storage::GRANTS, Vec::<(String, Vec<u8>)>::new());
    let bytes = photo(2_000_000);
    std::fs::write(root.0.join("data/photo.jpg"), &bytes).unwrap();
    let a = args("upload", "app:/data/photo.jpg");
    let answer = m.answer(&mut s, "work", &a).unwrap();
    let Answer::Later(request) = answer else {
        panic!("the upload is a request")
    };
    // The path alone crossed: no bytes, and no Content-Type but the author's.
    let file = request.body_from.as_ref().unwrap();
    assert_eq!(file.path, "app:/data/photo.jpg");
    assert!(file.range.is_none() && request.body.is_empty());
    assert_eq!(
        request.headers,
        [("content-type".to_string(), "image/jpeg".to_string())]
    );
    let server = Server::start(1, bytes.len());
    let outcome = run(&executor(server.port, Some(&root)), server.port, request);
    let (head, body) = server
        .received
        .recv_timeout(Duration::from_secs(30))
        .unwrap();
    assert!(head.starts_with("POST /upload "), "{head}");
    assert_eq!(body.len(), bytes.len());
    assert!(body == bytes, "the body differs from the file");
    assert_eq!(header(&head, "content-type"), Some("image/jpeg"), "{head}");
    let Answer::Now(value) = m.parse(&mut s, "work", &a, outcome).unwrap() else {
        panic!("the reply answers")
    };
    assert_eq!(text(value), "200 received");
}

/// What `fetch` refuses itself, before any request: each a TypeError.
#[test]
fn a_body_from_fetch_refuses_is_a_type_error_before_any_request() {
    let root = Root::new();
    let mut m = root.module();
    m.activate().unwrap();
    let mut s = Store::new(super::storage::GRANTS, Vec::<(String, Vec<u8>)>::new());
    let refused = super::storage::call(&mut m, &mut s, "upload-refusals", "");
    assert_eq!(
        refused.lines().collect::<Vec<_>>(),
        [
            "TypeError: exactBodyFrom must be an app:/ path",
            "TypeError: exactBodyFrom must be an app:/ path",
            "TypeError: exactBodyFrom: an app:/ path has no . or .. segment",
            "TypeError: fetch: a request has one body: body or exactBodyFrom",
            "TypeError: fetch: a GET request cannot have a body",
            "TypeError: fetch: a HEAD request cannot have a body",
            "TypeError: exactBodyFrom: a path is at most 4096 bytes",
        ],
        "{refused}"
    );
    assert_eq!(m.in_flight(), 0);
}

/// A file over the 64 MiB the body was once read whole within is streamed
/// from disk, its length the `Content-Length`, and arrives byte for byte
/// (LLP 1133.008.000 D4).
#[cfg(unix)]
#[test]
fn a_body_from_a_file_over_64_mib_is_streamed_whole() {
    let root = Root::new();
    let mut m = root.module();
    m.activate().unwrap();
    let mut s = Store::new(super::storage::GRANTS, Vec::<(String, Vec<u8>)>::new());
    // Sparse but for marks at the start, across each chunk edge near the old
    // bound, and at the end, so a skipped, repeated or short chunk shows.
    let len: u64 = (64 << 20) + 3;
    let big = std::fs::File::create(root.0.join("data/big.mov")).unwrap();
    big.set_len(len).unwrap();
    for at in [0, (64 << 20) - 2, len - 7] {
        big.write_all_at(&photo(5), at).unwrap();
    }
    drop(big);
    let expected = std::fs::read(root.0.join("data/big.mov")).unwrap();
    let a = args("upload", "app:/data/big.mov");
    let Answer::Later(request) = m.answer(&mut s, "work", &a).unwrap() else {
        panic!("the upload is a request")
    };
    let server = Server::start(1, expected.len());
    let outcome = run(&executor(server.port, Some(&root)), server.port, request);
    let (head, body) = server
        .received
        .recv_timeout(Duration::from_secs(30))
        .unwrap();
    assert_eq!(header(&head, "content-length").unwrap(), len.to_string());
    assert_eq!(body.len() as u64, len);
    assert!(body == expected, "the body differs from the file");
    let Answer::Now(value) = m.parse(&mut s, "work", &a, outcome).unwrap() else {
        panic!("the reply answers")
    };
    assert_eq!(text(value), "200 received");
}

/// The host must refuse a bad file or range before it even connects.
#[test]
fn the_host_refuses_a_file_it_may_not_or_cannot_send_before_sending() {
    let root = Root::new();
    let mut m = root.module();
    m.activate().unwrap();
    let mut s = Store::new(super::storage::GRANTS, Vec::<(String, Vec<u8>)>::new());
    std::fs::create_dir_all(root.0.join("tmp")).unwrap();
    std::fs::write(root.0.join("tmp/secret.jpg"), b"secret").unwrap();
    std::fs::write(root.0.join("data/photo.jpg"), b"photo").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let host = executor(port, Some(&root));
    let no_files = executor(port, None);
    let denied = "denied: fs.read app:/tmp/secret.jpg";
    let refused = FailureKind::Refused;
    for (executor, value, kind, says) in [
        (
            &no_files,
            "app:/data/photo.jpg",
            FailureKind::Unsupported,
            "this host has no app files",
        ),
        (&host, "app:/data/absent.jpg", refused, "No such file"),
        (&host, "app:/tmp/secret.jpg", refused, denied),
        (&host, "app:/tmp/secret.jpg 0 1", refused, denied),
        (
            &host,
            "app:/data/photo.jpg 6",
            refused,
            "start 6 exceeds the file size of 5 bytes",
        ),
        (
            &host,
            "app:/data/photo.jpg 1 6",
            refused,
            "end 6 exceeds the file size of 5 bytes",
        ),
    ] {
        let (op, path) = match value.split_once(' ') {
            Some((path, _)) => ("upload-part", path),
            None => ("upload", value),
        };
        let a = args(op, value);
        let Answer::Later(request) = m.answer(&mut s, "work", &a).unwrap() else {
            panic!("{path}: a request")
        };
        let outcome = run(executor, port, request);
        match &outcome {
            Outcome::Failed { kind: k, message } => {
                assert_eq!(*k, kind, "{path}: {message}");
                assert!(
                    message.contains(&format!("exactBodyFrom {path}: ")),
                    "{message}"
                );
                assert!(message.contains(says), "{path}: {message}");
            }
            other => panic!("{path}: {other:?}"),
        }
        let Answer::Now(value) = m.parse(&mut s, "work", &a, outcome).unwrap() else {
            panic!("{path}: the refusal answers")
        };
        let said = text(value);
        assert!(said.starts_with("FetchError "), "{said}");
        assert!(said.contains(says), "{said}");
    }
    assert!(
        matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "a refused upload opened a connection"
    );
}

/// A 5 MiB part exceeds the native inline limit. Only its path and range
/// cross the module, and the server receives exactly the selected bytes.
#[test]
fn a_body_range_sends_that_part_of_the_file_and_only_its_path_and_range_cross() {
    let root = Root::new();
    let mut m = root.module();
    m.activate().unwrap();
    let mut s = Store::new(super::storage::GRANTS, Vec::<(String, Vec<u8>)>::new());
    let path = "app:/data/photo.jpg";
    let part = 5 << 20;
    let bytes = photo(part + 3);
    let marks = (1_u64 << 32) + 1;
    let eof = marks + bytes.len() as u64;
    std::fs::File::create(root.0.join("data/photo.jpg"))
        .unwrap()
        .write_all_at(&bytes, marks)
        .unwrap();
    let parts = [
        (marks, Some(eof - 3), &bytes[..part as usize]),
        (eof - 3, None, &bytes[part as usize..]),
        (marks, Some(marks), &[]),
        (eof, None, &[]),
    ];
    let server = Server::start(parts.len(), part as usize);
    let host = executor(server.port, Some(&root));
    for (start, end, expected) in parts {
        let value = match end {
            Some(end) => format!("{path} {start} {end}"),
            None => format!("{path} {start}"),
        };
        let a = args("upload-part", &value);
        let Answer::Later(request) = m.answer(&mut s, "work", &a).unwrap() else {
            panic!("expected a PUT for {value}")
        };
        let file = request.body_from.as_ref().unwrap();
        assert_eq!(file.path, path);
        assert_eq!(file.range, Some(FileRange { start, end }));
        assert!(request.body.is_empty());
        let outcome = run(&host, server.port, request);
        let (head, body) = server
            .received
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        assert!(head.starts_with("PUT /upload "), "{head}");
        assert_eq!(header(&head, "x-part").unwrap(), start.to_string());
        assert_eq!(
            header(&head, "content-length").unwrap(),
            expected.len().to_string()
        );
        assert!(body == expected, "server got different bytes for {value}");
        let Answer::Now(value) = m.parse(&mut s, "work", &a, outcome).unwrap() else {
            panic!("the reply answers")
        };
        assert_eq!(text(value), "200 received");
    }
}

/// A bad part rejects the fetch before the module asks the host to send it.
#[test]
fn a_bad_file_part_is_refused_before_any_request() {
    let root = Root::new();
    let mut m = root.module();
    m.activate().unwrap();
    let mut s = Store::new(super::storage::GRANTS, Vec::<(String, Vec<u8>)>::new());
    let refused = super::storage::call(&mut m, &mut s, "upload-range-refusals", "");
    let range = "TypeError: exactBodyFrom needs safe integer byte positions with 0 <= start <= end";
    assert_eq!(
        refused.lines().collect::<Vec<_>>(),
        [
            "TypeError: exactBodyFrom must be an app:/ path",
            range,
            range,
            range,
            range,
            range,
            range,
            "Error: no end",
        ],
        "{refused}"
    );
    assert_eq!(m.in_flight(), 0);
}
