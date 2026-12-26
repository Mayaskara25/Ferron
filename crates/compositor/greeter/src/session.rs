use greetd_ipc::{AuthMessageType, Request, Response, codec::SyncCodec};
use std::{os::unix::net::UnixStream, sync::mpsc::Receiver};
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

fn exchange(socket: &mut UnixStream, mut request: Request) -> Result<Response, ()> {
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
    mut socket: UnixStream,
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
        let mut request = Request::CreateSession { username };
        loop {
            request = match exchange(&mut socket, request)? {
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
                                Input::Reply(value) => Some(value),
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
    #[test]
    fn session_waits_for_success_and_defaults_to_ferron() {
        let (client, mut server) = UnixStream::pair().unwrap();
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
        Response::Success.write_to(&mut server).unwrap();
        let Request::StartSession { cmd, .. } = Request::read_from(&mut server).unwrap() else {
            panic!()
        };
        assert_eq!(cmd, ["/usr/local/bin/ferron-session"]);
        Response::Success.write_to(&mut server).unwrap();
        assert!(matches!(events.recv().unwrap(), Event::Started));
        worker.join().unwrap().unwrap();
    }

    #[test]
    fn selecting_another_desktop_during_sign_in_changes_the_started_session() {
        let (client, mut server) = UnixStream::pair().unwrap();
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
        let (client, mut server) = UnixStream::pair().unwrap();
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
