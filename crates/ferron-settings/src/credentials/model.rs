#[derive(Debug, Clone, Default)]
pub struct UserProfile {
    pub uid: u64,
    pub username: String,
    pub full_name: String,
    pub email: String,
    pub icon_file: String,
    pub home_directory: String,
    pub administrator: bool,
}

impl UserProfile {
    pub fn display_name(&self) -> &str {
        if self.full_name.is_empty() {
            &self.username
        } else {
            &self.full_name
        }
    }

    pub fn account_type(&self) -> &'static str {
        if self.administrator {
            "Administrator"
        } else {
            "Standard"
        }
    }
}