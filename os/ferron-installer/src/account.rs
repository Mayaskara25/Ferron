use super::Page;
use cpui::{Color, Style, Ui};
use zeroize::{Zeroize, Zeroizing};

#[derive(Default)]
pub struct Account {
    full_name: String,
    username: String,
    custom_username: bool,
    password: Zeroizing<String>,
    confirmation: Zeroizing<String>,
    submitted: bool,
    checked: bool,
}

fn suggest(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .skip_while(char::is_ascii_digit)
        .take(32)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

impl Account {
    fn validate(&self) -> Result<(), &'static str> {
        if self.full_name.trim().is_empty()
            || self.full_name.contains(':')
            || self.full_name.chars().any(char::is_control)
        {
            return Err("Enter a full name without colons.");
        }
        let username = self.username.as_bytes();
        if !username.first().is_some_and(u8::is_ascii_lowercase) {
            return Err("Start the username with a lowercase letter.");
        }
        if username.len() > 32
            || !username
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(*c, b'-' | b'_'))
        {
            return Err("Use up to 32 letters (a–z), digits, - or _.");
        }
        if matches!(
            self.username.as_str(),
            "root" | "nobody" | "daemon" | "bin" | "sys"
        ) {
            return Err("Choose a different username. This one is reserved.");
        }
        if self.password.chars().count() < 8 || self.password.trim().is_empty() {
            return Err("Use at least 8 characters for the password.");
        }
        if self.password.as_str() != self.confirmation.as_str() {
            return Err("Passwords don’t match.");
        }
        Ok(())
    }

    fn clear_passwords(&mut self) {
        self.password.zeroize();
        self.confirmation.zeroize();
        self.submitted = false;
    }

    fn fields(&mut self, ui: &mut Ui<'_>, compact: bool) {
        let label_width = if compact { 96 } else { 124 };
        let size = if compact { 13 } else { 14 };
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("Full name").w(label_width).text_size(size);
            if ui
                .text_input(&mut self.full_name)
                .max_length(64)
                .w_fill()
                .changed()
                && !self.custom_username
            {
                self.username = suggest(&self.full_name);
            }
        });
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("Username").w(label_width).text_size(size);
            if ui
                .text_input(&mut self.username)
                .max_length(32)
                .w_fill()
                .changed()
            {
                self.custom_username = !self.username.is_empty();
            }
        });
        ui.separator();
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("Password").w(label_width).text_size(size);
            ui.text_input(&mut self.password)
                .password()
                .revealable()
                .placeholder("8 characters minimum")
                .w_fill();
        });
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("Confirm").w(label_width).text_size(size);
            ui.text_input(&mut self.confirmation)
                .password()
                .placeholder("Repeat password")
                .w_fill();
        });
        if self.submitted {
            if let Err(message) = self.validate() {
                ui.text(message)
                    .text_size(13)
                    .text_color(Color::hex(0xb42318));
            }
        }
    }

    pub fn summary(&self) -> String {
        format!("{}  ·  {}", self.full_name.trim(), self.username)
    }

    pub(super) fn show(&mut self, ui: &mut Ui<'_>, compact: bool) -> Option<Page> {
        ui.container(
            Style::column()
                .w(if compact { 362 } else { 456 })
                .p(if compact { 12 } else { 20 })
                .gap(if compact { 8 } else { 14 })
                .rounded(16)
                .bg(Color::hex(0xf4f6fa))
                .border(1, Color::hex(0xe1e6ee)),
        )
        .children(|ui| {
            if self.checked {
                ui.text("Account details checked")
                    .font_medium()
                    .text_color(Color::hex(0x087944));
                ui.text(format!("Username: {}", self.username))
                    .text_size(14);
                ui.text("No account was created. Password fields cleared.")
                    .muted()
                    .text_size(13);
            } else {
                self.fields(ui, compact);
            }
        });
        let mut next = None;
        ui.row().gap(8).children(|ui| {
            if ui.button("Back").outline().w(90).clicked() {
                self.clear_passwords();
                next = Some(Page::Disk);
            }
            if self.checked && ui.button("Edit details").outline().w(110).clicked() {
                self.checked = false;
            }
            if ui.button("Continue").primary().w(124).clicked() {
                self.submitted = true;
                if self.checked || self.validate().is_ok() {
                    self.checked = true;
                    self.clear_passwords();
                    next = Some(Page::Appearance);
                }
            }
        });
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_use_portable_characters() {
        assert_eq!(suggest("42 Ada Lovelace"), "adalovelace");
        assert_eq!(suggest(&"A".repeat(50)).len(), 32);
    }

    #[test]
    fn checks_names_and_matching_passwords() {
        let mut account = Account {
            full_name: "Ada Lovelace".into(),
            username: "ada".into(),
            password: Zeroizing::new("test passphrase".to_owned()),
            ..Account::default()
        };
        assert!(account.validate().is_err());
        account.confirmation = account.password.clone();
        assert!(account.validate().is_ok());
        for invalid in ["root", "", "2ada", "ada:root", "Ada", "ada lovelace"] {
            account.username = invalid.into();
            assert!(account.validate().is_err());
        }
        account.clear_passwords();
        assert!(account.password.is_empty() && account.confirmation.is_empty());
        assert_eq!(account.full_name, "Ada Lovelace");
    }
}
