use pam_client2::{Context, ErrorCode, Flag, conv_mock, conv_null};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use zeroize::{Zeroize, Zeroizing};

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthOutcome {
    Authenticated,
    Denied,
    Unavailable,
    Error,
}

#[allow(dead_code)]
impl AuthOutcome {
    pub fn is_authenticated(self) -> bool {
        matches!(self, Self::Authenticated)
    }
}

#[allow(dead_code)]
pub fn classify_pam_error(code: ErrorCode) -> AuthOutcome {
    match code {
        ErrorCode::AUTH_ERR
        | ErrorCode::MAXTRIES
        | ErrorCode::PERM_DENIED
        | ErrorCode::USER_UNKNOWN
        | ErrorCode::CRED_INSUFFICIENT
        | ErrorCode::ACCT_EXPIRED
        | ErrorCode::AUTHTOK_EXPIRED
        | ErrorCode::NEW_AUTHTOK_REQD => AuthOutcome::Denied,
        ErrorCode::AUTHINFO_UNAVAIL
        | ErrorCode::CRED_UNAVAIL
        | ErrorCode::MODULE_UNKNOWN
        | ErrorCode::SERVICE_ERR
        | ErrorCode::OPEN_ERR => AuthOutcome::Unavailable,
        _ => AuthOutcome::Error,
    }
}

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
    #[allow(dead_code)]
    pub fn password(&self, user: String, input: Zeroizing<String>) -> Receiver<bool> {
        let service = self.password;
        attempt(move || authenticate_password(service, &user, input).is_authenticated())
    }
    #[allow(dead_code)]
    pub fn password_outcome(
        &self,
        user: String,
        input: Zeroizing<String>,
    ) -> Receiver<AuthOutcome> {
        let service = self.password;
        attempt(move || authenticate_password(service, &user, input))
    }
    #[allow(dead_code)]
    pub fn fingerprint(&self, user: String) -> Option<Receiver<bool>> {
        let service = self.fingerprint?;
        Some(attempt(move || {
            authenticate_fingerprint(service, &user).is_authenticated()
        }))
    }
    #[allow(dead_code)]
    pub fn fingerprint_outcome(&self, user: String) -> Option<Receiver<AuthOutcome>> {
        let service = self.fingerprint?;
        Some(attempt(move || authenticate_fingerprint(service, &user)))
    }
    pub fn supports_fingerprint(&self) -> bool {
        self.fingerprint.is_some()
    }
}

fn authenticate_password(service: &str, user: &str, mut input: Zeroizing<String>) -> AuthOutcome {
    let mut pam = match Context::new(service, Some(user), conv_mock::Conversation::new()) {
        Ok(pam) => pam,
        Err(err) => {
            input.zeroize();
            return classify_pam_error(err.code());
        }
    };
    pam.conversation_mut().password = std::mem::take(&mut *input);
    let result = pam
        .authenticate(Flag::DISALLOW_NULL_AUTHTOK)
        .and_then(|_| pam.acct_mgmt(Flag::NONE));
    pam.conversation_mut().password.zeroize();
    match result {
        Ok(()) => AuthOutcome::Authenticated,
        Err(err) => classify_pam_error(err.code()),
    }
}

fn authenticate_fingerprint(service: &str, user: &str) -> AuthOutcome {
    let mut pam = match Context::new(service, Some(user), conv_null::Conversation::new()) {
        Ok(pam) => pam,
        Err(err) => return classify_pam_error(err.code()),
    };
    match pam
        .authenticate(Flag::DISALLOW_NULL_AUTHTOK)
        .and_then(|_| pam.acct_mgmt(Flag::NONE))
    {
        Ok(()) => AuthOutcome::Authenticated,
        Err(err) => classify_pam_error(err.code()),
    }
}

fn attempt<T: Send + 'static>(check: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(check());
    });
    rx
}

#[allow(dead_code)]
pub fn poll(attempt: &mut Option<Receiver<bool>>) -> Option<bool> {
    let value = match attempt.as_ref()?.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => false,
    };
    *attempt = None;
    Some(value)
}

#[allow(dead_code)]
pub fn poll_outcome(attempt: &mut Option<Receiver<AuthOutcome>>) -> Option<AuthOutcome> {
    let value = match attempt.as_ref()?.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => AuthOutcome::Error,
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
        let (_, rx_outcome) = mpsc::channel();
        assert_eq!(
            poll_outcome(&mut Some(rx_outcome)),
            Some(AuthOutcome::Error)
        );
    }
    #[test]
    fn classifies_pam_error_codes() {
        assert_eq!(classify_pam_error(ErrorCode::AUTH_ERR), AuthOutcome::Denied);
        assert_eq!(classify_pam_error(ErrorCode::MAXTRIES), AuthOutcome::Denied);
        assert_eq!(
            classify_pam_error(ErrorCode::AUTHINFO_UNAVAIL),
            AuthOutcome::Unavailable
        );
        assert_eq!(
            classify_pam_error(ErrorCode::SERVICE_ERR),
            AuthOutcome::Unavailable
        );
        assert_eq!(
            classify_pam_error(ErrorCode::SYSTEM_ERR),
            AuthOutcome::Error
        );
        assert!(AuthOutcome::Authenticated.is_authenticated());
        assert!(!AuthOutcome::Denied.is_authenticated());
        assert!(!AuthOutcome::Unavailable.is_authenticated());
        assert!(!AuthOutcome::Error.is_authenticated());
    }
}
