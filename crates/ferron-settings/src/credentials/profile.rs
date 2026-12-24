use anyhow::Result;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedObjectPath,
};

use super::model::UserProfile;

const DESTINATION: &str = "org.freedesktop.Accounts";
const MANAGER_PATH: &str = "/org/freedesktop/Accounts";
const MANAGER_INTERFACE: &str = "org.freedesktop.Accounts";
const USER_INTERFACE: &str = "org.freedesktop.Accounts.User";

pub struct ProfileService {
    connection: Connection,
    user_path: OwnedObjectPath,
}

impl ProfileService {
    pub fn new() -> Result<Self> {
        let connection = Connection::system()?;

        let uid = unsafe { libc::getuid() } as i64;

        let manager = Proxy::new(
            &connection,
            DESTINATION,
            MANAGER_PATH,
            MANAGER_INTERFACE,
        )?;

        let user_path: OwnedObjectPath =
            manager.call("FindUserById", &(uid,))?;

        Ok(Self {
            connection,
            user_path,
        })
    }

    fn proxy(&self) -> Result<Proxy<'_>> {
        Ok(Proxy::new(
            &self.connection,
            DESTINATION,
            self.user_path.as_str(),
            USER_INTERFACE,
        )?)
    }

    pub fn fetch(&self) -> Result<UserProfile> {
        let proxy = self.proxy()?;

        let account_type: i32 =
            proxy.get_property("AccountType")?;

        Ok(UserProfile {
            uid: proxy.get_property("Uid")?,
            username: proxy.get_property("UserName")?,
            full_name: proxy.get_property("RealName")?,
            email: proxy.get_property("Email")?,
            icon_file: proxy.get_property("IconFile")?,
            home_directory: proxy.get_property("HomeDirectory")?,
            administrator: account_type == 1,
        })
    }

    pub fn set_full_name(&self, name: &str) -> Result<()> {
        let proxy = self.proxy()?;

        proxy.call::<_, _, ()>("SetRealName", &(name,))?;

        Ok(())
    }

    pub fn set_email(&self, email: &str) -> Result<()> {
        let proxy = self.proxy()?;

        proxy.call::<_, _, ()>("SetEmail", &(email,))?;

        Ok(())
    }

    pub fn set_profile_picture(&self, path: &str) -> Result<()> {
        let proxy = self.proxy()?;

        proxy.call::<_, _, ()>("SetIconFile", &(path,))?;

        Ok(())
    }
}