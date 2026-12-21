#![cfg(feature = "local-chat")]

#[path = "../chat/service.rs"]
mod service;
use exact_windows::{Display, Held, Input, LocalForm, LocalGet, Program};
use service::Session;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

const UI: &str = include_str!("../../../apps/local-chat/app.contract");
const ORIGIN: &str = "http://127.0.0.1:11434";

fn service(origin: &str) -> LocalForm {
    LocalForm {
        post: format!("{origin}/api/chat"),
        read: LocalGet {
            url: format!("{origin}/api/tags"),
            manifest: include_str!("../../../apps/local-chat/app.json").replace(ORIGIN, origin),
        },
    }
}

#[test]
fn seeded_only_the_declared_origin_and_path_can_connect() {
    let plan = contract::compile(UI).unwrap();
    let refused = |endpoint| {
        let local = Session::new(&plan, endpoint).unwrap();
        Display::with_calls(plan.clone(), local, (440, 360), 96, || {}).is_err()
    };
    assert!(refused(service("http://127.0.0.1:1")));
    for grant in ["net.fetch", "clipboard.write", "fs.write doc:/"] {
        let mut missing = service(ORIGIN);
        missing.read.manifest = missing.read.manifest.replace(grant, "unrelated");
        assert!(refused(missing), "{grant}");
    }
    for url in [
        "http://localhost:11434/api/tags",
        "http://127.0.0.1:0/api/tags",
        "http://user@127.0.0.1:11434/api/tags",
        "http://127.0.0.1:11434/api/tags?q=x",
        "http://127.0.0.1:11434/api/tags#fragment",
        "http://127.0.0.1:11434/api/../tags",
    ] {
        assert!(display::Loopback::origin(url).is_err(), "{url}");
    }
    let mut wrong = service(ORIGIN);
    wrong.read.url.push_str("/other");
    assert!(refused(wrong));
    for url in [
        "http://127.0.0.1:11434/api/pull",
        "http://127.0.0.1:1/api/chat",
    ] {
        assert!(refused(LocalForm {
            post: url.into(),
            ..service(ORIGIN)
        }));
    }
    for manifest in ["{}", r#"{"grants":["net.fetch http:"]}"#] {
        let mut missing = service(ORIGIN);
        missing.read.manifest = manifest.into();
        assert!(refused(missing));
    }
}

#[test]
fn seeded_key_handler_cannot_spend_a_press() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let key_handler = r#"  action key(k: string, event: KeyboardEvent):
    if k == "F5":
      connect()
  view:
    column keydown=key "#;
    let source = UI
        .replace(ORIGIN, &origin)
        .replace("  view:\n    column ", key_handler);
    let plan = contract::compile(&source).unwrap();
    let local = Session::new(&plan, service(&origin)).unwrap();
    let mut window = Display::with_calls(plan, local, (440, 360), 96, || {}).unwrap();
    window.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
    window
        .dispatch(Input::Stroke("F5", Held::default(), false), |f, _| Ok(f))
        .unwrap();
    assert!(window.host.find("failed").is_some());
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

fn request(listener: &TcpListener, first: &str) -> (std::net::TcpStream, Vec<u8>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let peer = loop {
        assert!(std::time::Instant::now() < deadline, "missing connection");
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::yield_now(),
            Err(e) => panic!("{e}"),
        }
    };
    peer.set_nonblocking(false).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    peer.set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(&peer);
    let request = reader
        .by_ref()
        .lines()
        .map(Result::unwrap)
        .take_while(|s| !s.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(request[0], first);
    let length = request
        .iter()
        .find_map(|line| {
            line.to_lowercase()
                .strip_prefix("content-length: ")?
                .parse::<usize>()
                .ok()
        })
        .unwrap_or_default();
    assert!(length <= 65536);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (peer, body)
}

fn receive(listener: &TcpListener) -> std::net::TcpStream {
    let (peer, body) = request(listener, "GET /api/tags HTTP/1.1");
    assert!(body.is_empty());
    peer
}

#[test]
fn seeded_loopback_requires_a_press_and_refuses_a_redirect() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let plan = contract::compile(&UI.replace(ORIGIN, &origin)).unwrap();
    assert!(Program::admit(plan.clone(), "/").is_err());
    let (tx, rx) = mpsc::channel();
    let local = Session::new(&plan, service(&origin)).unwrap();
    let mut display = Display::with_calls(plan, local, (440, 360), 96, move || {
        let _ = tx.send(());
    })
    .unwrap();
    let mut input = |i| display.dispatch(i, |frame, _| Ok(frame)).unwrap();
    input(Input::Expose);
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    input(Input::Stroke("Tab", Held::default(), false));
    let large = format!(r#"{{"models":[]{}}}"#, " ".repeat(8 << 20));
    for (response, expected) in [
        (
            format!("200 OK\r\nContent-Length: {}\r\n\r\n{large}", large.len()),
            "failed",
        ),
        (
            format!("302 Found\r\nLocation: {origin}/other\r\nContent-Length: 0\r\n\r\n"),
            "failed",
        ),
        (
            String::from(
                "200 OK\r\nContent-Type: application/json\r\nContent-Type: Application/X-NDJSON; charset=utf-8\r\n\r\n{\"models\":[]}\n",
            ),
            "failed",
        ),
        (
            String::from(
                "200 OK\r\nContent-Type: application/json\r\n\r\n{\"models\":[{\"name\":\"one\",\"size\":1500000000,\"details\":{} }]}",
            ),
            "count",
        ),
    ] {
        display
            .dispatch(Input::Stroke("Enter", Held::default(), false), |f, _| Ok(f))
            .unwrap();
        let mut peer = receive(&listener);
        if let Err(e) = write!(peer, "HTTP/1.1 {response}") {
            assert!(response.len() > 8 << 20 && matches!(e.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted), "{e}");
        }
        drop(peer);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        display.dispatch(Input::Tick, |f, _| Ok(f)).unwrap();
        assert!(display.host.find(expected).is_some(), "missing {expected}");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    assert_eq!(display.host.text("count").as_deref(), Some("1"));
    assert_eq!(display.host.text("name-0").as_deref(), Some("one"));
    assert_eq!(display.host.text("size-0").as_deref(), Some("1.5 GB"));

    // A stream can stay silent. Refuse it while the server still holds the body.
    for media in [
        "text/event-stream",
        "application/ndjson",
        "application/json-seq",
    ] {
        display
            .dispatch(Input::Stroke("Enter", Held::default(), false), |f, _| Ok(f))
            .unwrap();
        let mut stream = receive(&listener);
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {media}\r\n\r\n").unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        display.dispatch(Input::Tick, |f, _| Ok(f)).unwrap();
        assert!(display.host.find("failed").is_some(), "{media}");
    }

    display
        .dispatch(Input::Stroke("Enter", Held::default(), false), |f, _| Ok(f))
        .unwrap();
    let mut peer = receive(&listener);
    peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n{")
        .unwrap();
    drop(display);
    match peer.read(&mut [0]) {
        Ok(0) => (),
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
        result => panic!("closing the window left the read open: {result:?}"),
    }
}

fn point(app: &Display<Session>, name: &str) -> (i32, i32) {
    let node = app.host.find(name).unwrap();
    let rect = app
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|control| control.node == node)
        .unwrap()
        .rect;
    (rect.x + 8, rect.y + 8)
}

#[test]
fn seeded_send_posts_one_confirmed_draft_and_keeps_the_next_edit() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let plan = contract::compile(&UI.replace(ORIGIN, &origin)).unwrap();
    let (tx, rx) = mpsc::channel();
    let local = Session::new(&plan, service(&origin)).unwrap();
    let mut app = Display::with_calls(plan, local, (640, 480), 96, move || {
        let _ = tx.send(());
    })
    .unwrap();
    let (copy, copied) = mpsc::channel();
    let (save, saved) = mpsc::channel();
    app.host
        .on_copy(move |text| copy.send(text.to_owned()).unwrap());
    app.host.on_text_export(move |name, text| {
        save.send((name.to_owned(), text.to_owned())).unwrap();
    });
    let press = |app: &mut Display<Session>, name: &str| {
        let target = app
            .host
            .find(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        app.host.press(target).unwrap();
        app.dispatch(Input::Tick, |f, _| Ok(f)).unwrap();
    };
    let wait = |app: &mut Display<Session>, ready: &dyn Fn(&Display<Session>) -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !ready(app) {
            rx.recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
                .unwrap();
            app.dispatch(Input::Tick, |f, _| Ok(f)).unwrap();
        }
    };
    let reply = |app: &mut Display<Session>, mut peer: std::net::TcpStream, json: &str| {
        write!(
            peer,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{json}"
        )
        .unwrap();
        drop(peer);
        wait(app, &|app| {
            app.host.find("waiting").is_none() && app.host.find("pending").is_none()
        });
    };
    app.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
    press(&mut app, "connect");
    reply(
        &mut app,
        receive(&listener),
        r#"{"models":[{"name":"cedar","size":32000000},{"name":"tea","size":12000000}]}"#,
    );
    press(&mut app, "model-1");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let first = draft.replace(0..0, "old").unwrap().unwrap();
    app.deliver(app.targets().edit(first), |f, _| Ok(f))
        .unwrap();
    press(&mut app, "review");
    let question = "How do you say “tea”?\nお茶";
    let edit = draft.replace(0..3, question).unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    assert!(app.host.find("send").is_none());
    press(&mut app, "review");
    assert_eq!(app.host.text("outgoing").as_deref(), Some(question));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let button = app.host.find("send").unwrap();
    let (send_x, send_y) = point(&app, "send");
    press(&mut app, "send");
    app.host.press(button).unwrap();
    assert!(app.host.find("send").is_none());
    let (peer, body) = request(&listener, "POST /api/chat HTTP/1.1");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({
            "model":"tea","messages":[{"role":"user","content":question}],"stream":false
        })
    );
    let edit = draft
        .replace(0..question.encode_utf16().count(), "another question")
        .unwrap()
        .unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    reply(
        &mut app,
        peer,
        r#"{"done":true,"message":{"role":"assistant","content":"Ocha"}}"#,
    );
    assert_eq!(app.host.text("reply").as_deref(), Some("Ocha"));
    assert!(
        app.host.find("new-message").is_none(),
        "keep the next draft"
    );
    assert!(app.host.find("copy-reply").is_some());
    assert!(app.host.find("save-reply").is_some());
    // A fast reply may arrive between two clicks at the Send position.
    for input in [Input::Down(send_x, send_y), Input::Up(send_x, send_y)] {
        app.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert!(copied.try_recv().is_err() && saved.try_recv().is_err());
    assert_eq!(app.host.field_text(face.field.node), "another question");
    press(&mut app, "review");
    assert!(app.host.find("copy-reply").is_none());
    assert!(app.host.find("save-reply").is_none());
    assert!(app.host.find("previous").is_none());
    press(&mut app, "include");
    assert_eq!(app.host.text("previous").as_deref(), Some(question));
    assert_eq!(app.host.text("context").as_deref(), Some("Ocha"));
    press(&mut app, "include");
    assert!(app.host.find("previous").is_none());
    assert!(app.host.find("context").is_none());
    press(&mut app, "include");
    let edit = draft
        .replace(0..draft.units(), "Say more")
        .unwrap()
        .unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    assert!(app.host.find("send").is_none());
    press(&mut app, "review");
    assert!(app.host.find("previous").is_none());
    press(&mut app, "include");
    assert_eq!(app.host.text("outgoing").as_deref(), Some("Say more"));
    assert_eq!(app.host.text("destination").as_deref(), Some("Model: tea"));
    let review = &app.host.presented().unwrap().scrollers[0];
    assert!(
        review.content <= review.port.h as f32 + 1.,
        "short follow-up needs {} pixels in a {} pixel review",
        review.content,
        review.port.h
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let button = app.host.find("send").unwrap();
    press(&mut app, "send");
    app.host.press(button).unwrap();
    let (peer, body) = request(&listener, "POST /api/chat HTTP/1.1");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({
            "model":"tea","stream":false,"messages":[
                {"role":"user","content":question},
                {"role":"assistant","content":"Ocha"},
                {"role":"user","content":"Say more"}
            ]
        })
    );
    let edit = draft.replace(0..draft.units(), "Third").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    reply(
        &mut app,
        peer,
        r#"{"done":true,"message":{"role":"assistant","content":"Green tea"}}"#,
    );
    press(&mut app, "older");
    assert_eq!(app.host.text("question").as_deref(), Some(question));
    assert_eq!(app.host.text("reply").as_deref(), Some("Ocha"));
    press(&mut app, "switch-part");
    assert!(app.host.find("reply").is_none());
    assert!(app.host.find("save-reply").is_none());
    press(&mut app, "latest");
    assert_eq!(app.host.text("reply").as_deref(), Some("Green tea"));
    press(&mut app, "older");
    for name in ["copy-reply", "save-reply"] {
        let (x, y) = point(&app, name);
        app.dispatch(Input::Down(x, y), |f, _| Ok(f)).unwrap();
        press(&mut app, "latest");
        assert_eq!(point(&app, name), (x, y));
        app.dispatch(Input::Up(x, y), |f, _| Ok(f)).unwrap();
        assert!(copied.try_recv().is_err() && saved.try_recv().is_err());
        press(&mut app, "older");
    }
    let keep = |app: &mut Display<Session>, expected: &str| {
        for name in ["copy-reply", "save-reply"] {
            let (x, y) = point(app, name);
            for event in [Input::Down(x, y), Input::Up(x, y)] {
                app.dispatch(event, |f, _| Ok(f)).unwrap();
            }
        }
        assert_eq!(copied.try_recv().unwrap(), expected);
        assert_eq!(
            saved.try_recv().unwrap(),
            ("Model reply.md".into(), expected.into())
        );
        assert!(copied.try_recv().is_err() && saved.try_recv().is_err());
    };
    keep(&mut app, "Ocha");
    press(&mut app, "latest");
    keep(&mut app, "Green tea");
    let preview = |app: &mut Display<Session>, expected: &str| {
        press(app, "export-chat");
        assert!(app.host.find("older").is_none());
        assert!(app.host.find("review").is_none());
        wait(app, &|app| app.host.find(expected).is_some());
        assert!(saved.try_recv().is_err());
    };
    preview(&mut app, "save-chat");
    assert_eq!(app.host.text("prompt-0").as_deref(), Some(question));
    assert_eq!(app.host.text("answer-1").as_deref(), Some("Green tea"));
    let (x, y) = point(&app, "save-chat");
    app.dispatch(Input::Down(x, y), |f, _| Ok(f)).unwrap();
    press(&mut app, "cancel-export");
    app.dispatch(Input::Up(x, y), |f, _| Ok(f)).unwrap();
    let save_preview = |app: &mut Display<Session>| {
        preview(app, "save-chat");
        let (x, y) = point(app, "save-chat");
        for event in [Input::Down(x, y), Input::Up(x, y)] {
            app.dispatch(event, |f, _| Ok(f)).unwrap();
        }
        let (name, text) = saved.try_recv().unwrap();
        assert_eq!(name, "Conversation.json");
        text
    };
    let text = save_preview(&mut app);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text).unwrap(),
        serde_json::json!({
            "messages": [
                {"role":"user", "content": question},
                {"role":"assistant", "content":"Ocha"},
                {"role":"user", "content":"Say more"},
                {"role":"assistant", "content":"Green tea"}
            ]
        })
    );
    press(&mut app, "cancel-export");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(app.host.field_text(face.field.node), "Third");
    assert_eq!(app.host.text("reply").as_deref(), Some("Green tea"));
    press(&mut app, "older");
    press(&mut app, "review");
    assert!(app.host.find("older").is_none());
    assert_eq!(app.host.text("outgoing").as_deref(), Some("Third"));
    assert!(app.host.find("previous").is_none());
    press(&mut app, "include");
    assert_eq!(app.host.text("previous").as_deref(), Some("Say more"));
    assert_eq!(app.host.text("context").as_deref(), Some("Green tea"));
    press(&mut app, "back");
    press(&mut app, "model-1");
    assert!(app.host.find("older").is_none());

    let prompt = "Which leaves should I pick?\n".repeat(100);
    let edit = draft.replace(0..draft.units(), &prompt).unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    press(&mut app, "review");
    assert_eq!(app.host.text("outgoing").unwrap(), prompt);
    press(&mut app, "send");
    let (peer, body) = request(&listener, "POST /api/chat HTTP/1.1");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["messages"][0]["content"],
        prompt
    );
    let pane = |app: &Display<Session>| app.host.presented().unwrap().scrollers[0];
    let port = pane(&app).port;
    app.dispatch(Input::Wheel(port.x + 10, port.y + 10, 96.), |f, _| Ok(f))
        .unwrap();
    assert_eq!(pane(&app).offset, 96.);
    let edit = draft.replace(0..draft.units(), "Third").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    let focus = app.host.focus();
    reply(
        &mut app,
        peer,
        r#"{"done":true,"message":{"role":"assistant","content":"The newest two."}}"#,
    );
    assert_eq!(app.host.focus(), focus);
    assert_eq!(app.host.text("reply").as_deref(), Some("The newest two."));
    assert!(
        pane(&app).content <= pane(&app).port.h as f32 + 1.,
        "short answer below the fold"
    );
    assert_eq!(pane(&app).offset, 0.);
    press(&mut app, "switch-part");
    assert_eq!(app.host.text("question").unwrap(), prompt);
    assert!(app.host.find("copy-reply").is_none());
    app.dispatch(Input::Stroke("PageDown", Held::default(), false), |f, _| {
        Ok(f)
    })
    .unwrap();
    assert!(pane(&app).offset > 0.);
    press(&mut app, "switch-part");
    assert_eq!(pane(&app).offset, 0.);
    assert_eq!(app.host.text("reply").as_deref(), Some("The newest two."));
    assert_eq!(app.host.field_text(face.field.node), "Third");
    press(&mut app, "back");
    press(&mut app, "model-1");

    let envelope = serde_json::json!({"messages": [
        {"role":"user","content":"Third"},
        {"role":"assistant","content":""}
    ]})
    .to_string()
    .len();
    let prefix = format!("茶🦊\"\\{}", "\u{1}".repeat(10900));
    let fill = 65536 - envelope - (serde_json::to_string(&prefix).unwrap().len() - 2);
    for extra in [0, 1] {
        press(&mut app, "review");
        press(&mut app, "send");
        let (peer, _) = request(&listener, "POST /api/chat HTTP/1.1");
        let content = format!("{prefix}{}", "a".repeat(fill + extra));
        let data =
            serde_json::json!({"done":true,"message":{"role":"assistant","content":content}});
        reply(&mut app, peer, &data.to_string());
        if extra == 0 {
            let text = save_preview(&mut app);
            assert_eq!(text.len(), 65536);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&text).unwrap()["messages"][1]["content"],
                content
            );
        } else {
            preview(&mut app, "export-limit");
            assert!(app.host.find("save-chat").is_none());
        }
        press(&mut app, "cancel-export");
    }
    press(&mut app, "review");
    assert!(app.host.find("include").is_none());
    press(&mut app, "send");
    let (peer, body) = request(&listener, "POST /api/chat HTTP/1.1");
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        json["messages"],
        serde_json::json!([{"role":"user","content":"Third"}])
    );
    let long = "A".repeat(70000);
    reply(
        &mut app,
        peer,
        &format!(r#"{{"done":true,"message":{{"role":"assistant","content":"{long}"}}}}"#),
    );
    assert!(app.host.find("history-limit").is_some());
    assert!(app.host.find("output-limit").is_some());
    assert!(app.host.find("copy-reply").is_none());
    assert!(app.host.find("save-reply").is_none());
    preview(&mut app, "export-limit");
    assert!(app.host.find("save-chat").is_none());
    press(&mut app, "cancel-export");
    press(&mut app, "review");
    assert!(app.host.find("context-limit").is_some());
    assert!(app.host.find("include").is_none());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    press(&mut app, "revise");
    press(&mut app, "review");
    press(&mut app, "send");
    let (mut stream, _) = request(&listener, "POST /api/chat HTTP/1.1");
    writeln!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n{}",
        r#"{"done":true,"message":{"role":"assistant","content":"one row"}}"#,
    )
    .unwrap();
    drop(stream);
    wait(&mut app, &|app| app.host.find("waiting").is_none());
    assert!(app.host.find("uncertain").is_some());
    assert!(app.host.find("reply").is_none());
    assert!(app.host.find("copy-reply").is_none());
    assert!(app.host.find("older").is_none());

    for invalid in [
        r#"{"done":false,"message":{"role":"assistant","content":"partial"}}"#,
        r#"{"done":true,"message":{"role":"user","content":"echo"}}"#,
        "not JSON",
    ] {
        press(&mut app, "review");
        assert!(app.host.find("include").is_none());
        press(&mut app, "send");
        let (peer, _) = request(&listener, "POST /api/chat HTTP/1.1");
        reply(&mut app, peer, invalid);
        assert!(app.host.find("uncertain").is_some());
        assert!(app.host.find("copy-reply").is_none());
        assert!(app.host.find("save-reply").is_none());
        assert!(app.host.find("older").is_none());
        assert!(app.host.find("reply").is_none());
        assert!(app.host.find("send").is_none());
    }

    press(&mut app, "review");
    press(&mut app, "send");
    let (peer, _) = request(&listener, "POST /api/chat HTTP/1.1");
    reply(
        &mut app,
        peer,
        r#"{"done":true,"message":{"role":"assistant","content":"a\u0000b"}}"#,
    );
    assert!(app.host.find("output-limit").is_some());
    assert!(app.host.find("copy-reply").is_none());
    assert!(app.host.find("save-reply").is_none());

    preview(&mut app, "export-limit");
    assert!(app.host.find("save-chat").is_none());
    press(&mut app, "cancel-export");

    // Fill the history, then lose the reply that displaces its oldest pair.
    for i in 1..=9 {
        press(&mut app, "review");
        press(&mut app, "send");
        let (peer, _) = request(&listener, "POST /api/chat HTTP/1.1");
        reply(
            &mut app,
            peer,
            &format!(r#"{{"done":true,"message":{{"role":"assistant","content":"reply {i}"}}}}"#),
        );
        assert!(
            app.host.find("new-message").is_some(),
            "offer a fresh draft"
        );
        if i == 2 {
            press(&mut app, "older");
            assert!(app.host.find("new-message").is_none());
            press(&mut app, "latest");
            press(&mut app, "new-message");
            let (revision, clear) = app.take_replacement().unwrap();
            assert_eq!(revision, draft.revision());
            assert_eq!(clear.range, Some([0, 4096]));
            assert!(clear.text.is_empty());
            assert!(!app.host.field_text(face.field.node).is_empty());
            let edit = draft.replace(0..draft.units(), "").unwrap().unwrap();
            app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
            assert!(app.host.find("new-message").is_none());
            assert_eq!(app.host.text("reply").as_deref(), Some("reply 2"));
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            let edit = draft.replace(0..0, "Next").unwrap().unwrap();
            app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
        }
    }
    press(&mut app, "review");
    press(&mut app, "send");
    let (peer, _) = request(&listener, "POST /api/chat HTTP/1.1");
    assert!(app.host.find("older").is_none());
    reply(&mut app, peer, "not JSON");
    assert!(app.host.find("new-message").is_none());
    preview(&mut app, "save-chat");
    assert!(app.host.find("omissions").is_some());
    assert_eq!(app.host.text("answer-0").as_deref(), Some("reply 2"));
    assert_eq!(app.host.text("answer-7").as_deref(), Some("reply 9"));
    assert!(app.host.find("answer-8").is_none());
    press(&mut app, "cancel-export");
    for i in (2..=9).rev() {
        press(&mut app, "older");
        assert_eq!(app.host.text("reply").unwrap(), format!("reply {i}"));
    }
    assert_eq!(
        app.host.text("position").as_deref(),
        Some("Earlier · 8 of 8")
    );
    press(&mut app, "newer");
    assert_eq!(app.host.text("reply").as_deref(), Some("reply 3"));
    let edit = draft.replace(0..draft.units(), "Fresh").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.text("reply").as_deref(), Some("reply 3"));
    assert!(app.host.find("uncertain").is_some());
    press(&mut app, "review");
    assert!(app.host.find("uncertain").is_some());
    assert!(app.host.find("include").is_none());
    assert_eq!(app.host.text("outgoing").as_deref(), Some("Fresh"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    press(&mut app, "send");
    let (_, body) = request(&listener, "POST /api/chat HTTP/1.1");
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        json["messages"],
        serde_json::json!([{"role":"user","content":"Fresh"}])
    );
}
