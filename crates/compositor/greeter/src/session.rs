use greetd_ipc::{AuthMessageType, Request, Response, codec::SyncCodec};
use std::{
    io::{Read, Write},
    sync::mpsc::Receiver,
};
use zeroize::Zeroize;

pub enum Input {
    Account(String),
    Reply(String),
    Cancel,
}
pub enum Event {
    Prompt(String, bool),
    Status(String),
    Reset(String),
    Started,
    Disconnected,
}

fn exchange(socket: &mut (impl Read + Write), mut request: Request) -> Result<Response, ()> {
    let sent = request.write_to(socket);
    if let Request::PostAuthMessageResponse {
        response: Some(value),
    } = &mut request
    {
        value.zeroize();
    }
    sent.map_err(|_| ())?;
    Response::read_from(socket).map_err(|_| ())
}

// Only greetd authenticates, opens PAM sessions and switches user IDs.
pub fn run(
    mut socket: impl Read + Write,
    selected: crate::desktop::Selection,
    input: Receiver<Input>,
    send: impl Fn(Event),
) -> Result<(), ()> {
    while let Ok(input_event) = input.recv() {
        let username = match input_event {
            Input::Account(name) => name,
            Input::Cancel => {
                send(Event::Reset(String::new()));
                continue;
            }
            Input::Reply(_) => return Err(()),
        };
        // Only a nonempty answer to a secret prompt in this attempt counts.
        // PAM remains responsible for checking the credential.
        let mut answered_secret = false;
        let mut request = Request::CreateSession { username };
        loop {
            request = match exchange(&mut socket, request)? {
                Response::Success if !answered_secret => {
                    exchange(&mut socket, Request::CancelSession)?;
                    send(Event::Reset("Password required. Try again.".into()));
                    break;
                }
                Response::Success => {
                    let start = selected.lock().unwrap().start();
                    if matches!(exchange(&mut socket, start)?, Response::Success) {
                        send(Event::Started);
                        return Ok(());
                    }
                    send(Event::Reset("Cannot start Ferron".into()));
                    break;
                }
                Response::Error { .. } => {
                    send(Event::Reset(
                        "Sign-in failed. Press Return to retry.".into(),
                    ));
                    break;
                }
                Response::AuthMessage {
                    auth_message_type,
                    auth_message,
                } => {
                    use AuthMessageType::*;
                    let response = match auth_message_type {
                        Info | Error => {
                            send(Event::Status(auth_message));
                            None
                        }
                        Secret | Visible => {
                            send(Event::Prompt(
                                auth_message,
                                matches!(auth_message_type, Secret),
                            ));
                            match input.recv().map_err(|_| ())? {
                                Input::Reply(value) => {
                                    answered_secret |=
                                        matches!(auth_message_type, Secret) && !value.is_empty();
                                    Some(value)
                                }
                                Input::Cancel => {
                                    exchange(&mut socket, Request::CancelSession)?;
                                    send(Event::Reset(String::new()));
                                    break;
                                }
                                _ => return Err(()),
                            }
                        }
                    };
                    Request::PostAuthMessageResponse { response }
                }
            };
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    // Exercise the real greetd frame codec over two anonymous pipes.
    struct Peer(std::io::PipeReader, std::io::PipeWriter);
    impl Read for Peer {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Write for Peer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.1.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.1.flush()
        }
    }

    fn pair() -> (Peer, Peer) {
        let (a, b) = std::io::pipe().unwrap();
        let (c, d) = std::io::pipe().unwrap();
        (Peer(a, d), Peer(c, b))
    }

    fn reply(server: &mut Peer, tx: &mpsc::Sender<Input>, kind: AuthMessageType, value: &str) {
        Response::AuthMessage {
            auth_message_type: kind,
            auth_message: "Prompt".into(),
        }
        .write_to(server)
        .unwrap();
        tx.send(Input::Reply(value.into())).unwrap();
        assert!(matches!(
            Request::read_from(server).unwrap(),
            Request::PostAuthMessageResponse { response: Some(_) }
        ));
    }

    #[test]
    fn success_without_a_secret_cannot_start_a_desktop() {
        let (client, mut server) = pair();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || run(client, Default::default(), rx, |_| {}));
        for attempt in 0..4 {
            tx.send(Input::Account("example".into())).unwrap();
            assert!(matches!(
                Request::read_from(&mut server).unwrap(),
                Request::CreateSession { .. }
            ));
            match attempt {
                0 => (),
                1 => {
                    Response::AuthMessage {
                        auth_message_type: AuthMessageType::Info,
                        auth_message: "Scan finger".into(),
                    }
                    .write_to(&mut server)
                    .unwrap();
                    assert!(matches!(
                        Request::read_from(&mut server).unwrap(),
                        Request::PostAuthMessageResponse { response: None }
                    ));
                }
                2 => reply(&mut server, &tx, AuthMessageType::Secret, ""),
                _ => reply(&mut server, &tx, AuthMessageType::Visible, "example"),
            }
            Response::Success.write_to(&mut server).unwrap();
            assert!(matches!(
                Request::read_from(&mut server).unwrap(),
                Request::CancelSession
            ));
            Response::Success.write_to(&mut server).unwrap();
        }
        drop(tx);
        worker.join().unwrap().unwrap();
    }

    #[test]
    fn session_waits_for_success_and_defaults_to_ferron() {
        let (client, mut server) = pair();
        let (tx, rx) = mpsc::channel();
        let (result, events) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            run(client, Default::default(), rx, |event| {
                result.send(event).unwrap()
            })
        });
        tx.send(Input::Account("example".into())).unwrap();
        assert!(matches!(
            Request::read_from(&mut server).unwrap(),
            Request::CreateSession { .. }
        ));
        Response::AuthMessage {
            auth_message_type: AuthMessageType::Secret,
            auth_message: "Password".into(),
        }
        .write_to(&mut server)
        .unwrap();
        assert!(matches!(events.recv().unwrap(), Event::Prompt(_, true)));
        tx.send(Input::Cancel).unwrap();
        assert!(matches!(
            Request::read_from(&mut server).unwrap(),
            Request::CancelSession
        ));
        Response::Success.write_to(&mut server).unwrap();
        assert!(matches!(events.recv().unwrap(), Event::Reset(_)));
        tx.send(Input::Account("example".into())).unwrap();
        assert!(matches!(
            Request::read_from(&mut server).unwrap(),
            Request::CreateSession { .. }
        ));
        reply(&mut server, &tx, AuthMessageType::Secret, "test");
        Response::Success.write_to(&mut server).unwrap();
        let Request::StartSession { cmd, .. } = Request::read_from(&mut server).unwrap() else {
            panic!()
        };
        assert_eq!(cmd, ["/usr/local/bin/ferron-session"]);
        Response::Success.write_to(&mut server).unwrap();
        assert!(matches!(events.recv().unwrap(), Event::Prompt(_, true)));
        assert!(matches!(events.recv().unwrap(), Event::Started));
        worker.join().unwrap().unwrap();
    }

    #[test]
    fn selecting_another_desktop_during_sign_in_changes_the_started_session() {
        let (client, mut server) = pair();
        let (tx, rx) = mpsc::channel();
        let selected = crate::desktop::Selection::default();
        let menu = selected.clone();
        let worker = std::thread::spawn(move || run(client, selected, rx, |_| {}));
        tx.send(Input::Account("example".into())).unwrap();
        assert!(matches!(
            Request::read_from(&mut server).unwrap(),
            Request::CreateSession { .. }
        ));
        *menu.lock().unwrap() = crate::desktop::Desktop {
            name: "Example".into(),
            id: "example".into(),
            desktop: "Example".into(),
            cmd: vec!["/usr/bin/example".into(), "--session".into()],
        };
        reply(&mut server, &tx, AuthMessageType::Secret, "test");
        Response::Success.write_to(&mut server).unwrap();
        let Request::StartSession { cmd, env } = Request::read_from(&mut server).unwrap() else {
            panic!()
        };
        assert_eq!(cmd, ["/usr/bin/example", "--session"]);
        assert!(env.contains(&"XDG_CURRENT_DESKTOP=Example".to_owned()));
        Response::Success.write_to(&mut server).unwrap();
        worker.join().unwrap().unwrap();
    }

    #[test]
    fn rejected_login_can_retry_without_starting_a_session() {
        let (client, mut server) = pair();
        let (tx, rx) = mpsc::channel();
        let (result, events) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            run(client, Default::default(), rx, |event| {
                result.send(event).unwrap()
            })
        });
        for _ in 0..2 {
            tx.send(Input::Account("example".into())).unwrap();
            assert!(matches!(
                Request::read_from(&mut server).unwrap(),
                Request::CreateSession { .. }
            ));
            Response::AuthMessage {
                auth_message_type: AuthMessageType::Secret,
                auth_message: "Password".into(),
            }
            .write_to(&mut server)
            .unwrap();
            assert!(matches!(events.recv().unwrap(), Event::Prompt(_, true)));
            tx.send(Input::Reply("test".into())).unwrap();
            assert!(matches!(
                Request::read_from(&mut server).unwrap(),
                Request::PostAuthMessageResponse { response: Some(_) }
            ));
            Response::Error {
                error_type: greetd_ipc::ErrorType::AuthError,
                description: "Denied".into(),
            }
            .write_to(&mut server)
            .unwrap();
            assert!(matches!(events.recv().unwrap(), Event::Reset(_)));
        }
        drop(tx);
        worker.join().unwrap().unwrap();
    }
}
