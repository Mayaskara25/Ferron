use pam_client2::{Context, Flag, conv_mock, conv_null};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy)]
pub struct Profiles {
    password: &'static str,
    fingerprint: Option<&'static str>,
}

impl Profiles {
    pub fn local() -> Self {
        Self::select(|name| Path::new("/etc/pam.d").join(name).is_file())
    }
    fn select(has: impl Fn(&str) -> bool) -> Self {
        // Use paired system policies: a combined stack may wait for a
        // fingerprint before accepting a password, even on a separate thread.
        for (password, fingerprint) in [
            ("kde", "kde-fingerprint"),
            ("password-auth", "fingerprint-auth"),
        ] {
            if has(password) && has(fingerprint) {
                return Self {
                    password,
                    fingerprint: Some(fingerprint),
                };
            }
        }
        Self {
            password: if has("vlock") { "vlock" } else { "login" },
            fingerprint: None,
        }
    }
    pub fn check(&self, user: &str) -> pam_client2::Result<()> {
        Context::new(self.password, Some(user), conv_mock::Conversation::new()).map(drop)
    }
    pub fn password(&self, user: String, mut input: Zeroizing<String>) -> Receiver<bool> {
        let service = self.password;
        attempt(move || {
            Context::new(service, Some(&user), conv_mock::Conversation::new()).is_ok_and(
                |mut pam| {
                    pam.conversation_mut().password = std::mem::take(&mut *input);
                    let valid = pam
                        .authenticate(Flag::DISALLOW_NULL_AUTHTOK)
                        .and_then(|_| pam.acct_mgmt(Flag::NONE))
                        .is_ok();
                    pam.conversation_mut().password.zeroize();
                    valid
                },
            )
        })
    }
    pub fn fingerprint(&self, user: String) -> Option<Receiver<bool>> {
        let service = self.fingerprint?;
        Some(attempt(move || {
            Context::new(service, Some(&user), conv_null::Conversation::new()).is_ok_and(
                |mut pam| {
                    pam.authenticate(Flag::DISALLOW_NULL_AUTHTOK)
                        .and_then(|_| pam.acct_mgmt(Flag::NONE))
                        .is_ok()
                },
            )
        }))
    }
    pub fn supports_fingerprint(&self) -> bool {
        self.fingerprint.is_some()
    }
}

fn attempt(check: impl FnOnce() -> bool + Send + 'static) -> Receiver<bool> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(check());
    });
    rx
}

pub fn poll(attempt: &mut Option<Receiver<bool>>) -> Option<bool> {
    let value = match attempt.as_ref()?.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => false,
    };
    *attempt = None;
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_profiles_or_single_fallback() {
        let pair = Profiles::select(|_| true);
        assert_eq!(
            (pair.password, pair.fingerprint),
            ("kde", Some("kde-fingerprint"))
        );
        let fallback = Profiles::select(|s| s == "vlock");
        assert_eq!((fallback.password, fallback.fingerprint), ("vlock", None));
    }
    #[test]
    fn either_can_finish_first() {
        for success in [0, 1] {
            let (a, rx) = mpsc::channel();
            let (b, ry) = mpsc::channel();
            let mut pending = [Some(rx), Some(ry)];
            let senders = [a, b];
            senders[success].send(true).unwrap();
            assert!(pending.iter_mut().any(|p| poll(p) == Some(true)));
            assert!(pending[1 - success].is_some());
        }
    }
    #[test]
    fn disconnected_worker_fails_closed() {
        let (_, rx) = mpsc::channel();
        assert_eq!(poll(&mut Some(rx)), Some(false));
    }
}
