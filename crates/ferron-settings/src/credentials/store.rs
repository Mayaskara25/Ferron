use oo7::{
    Secret,
    dbus::{Item, Service},
};
use std::{collections::HashMap, sync::Arc};
use zeroize::Zeroizing;

pub struct Entry {
    pub title: String,
    pub app: String,
    pub id: String,
    pub item: Arc<Item>,
}

pub struct Ring {
    pub path: String,
    pub name: String,
    pub locked: bool,
    pub entries: Vec<Entry>,
}

pub async fn list(unlock: Option<String>) -> anyhow::Result<Vec<Ring>> {
    let service = Service::encrypted().await?;
    let mut rings = Vec::new();
    for collection in service.collections().await? {
        let path = collection.path().to_string();
        if path.ends_with("/session") {
            continue;
        }
        if unlock.as_ref() == Some(&path) {
            collection.unlock(None).await?;
        }
        let locked = collection.is_locked().await?;
        let mut entries = Vec::new();
        if !locked {
            for item in collection.items().await? {
                let Ok(title) = item.label().await else {
                    continue;
                };
                let attrs = item.attributes().await.unwrap_or_default();
                let hint = ["application", "app_id", "service", "xdg:schema"]
                    .iter()
                    .find_map(|k| attrs.get(*k).filter(|s| !s.is_empty()))
                    .map(String::as_str)
                    .unwrap_or_default();
                let (app, id) = super::icons::identity(hint, &title);
                entries.push(Entry {
                    title,
                    app,
                    id,
                    item: Arc::new(item),
                });
            }
            entries.sort_by(|a, b| (&a.app, &a.title).cmp(&(&b.app, &b.title)));
        }
        let name = if path.ends_with("/login") {
            "Login".into()
        } else if path.ends_with("/kdewallet") {
            "Imported passwords".into()
        } else {
            collection
                .label()
                .await
                .unwrap_or_else(|_| "Passwords".into())
        };
        rings.push(Ring {
            path,
            name,
            locked,
            entries,
        });
    }
    rings.sort_by_key(|ring| !ring.path.ends_with("/login"));
    Ok(rings)
}

pub async fn save(title: String, password: Zeroizing<String>) -> anyhow::Result<Item> {
    let service = Service::encrypted().await?;
    let collection = service.default_collection().await?;
    let attrs = HashMap::from([("application", "ferron-settings"), ("name", title.as_str())]);
    let item = collection
        .create_item(&title, &attrs, Secret::text(password.as_str()), false, None)
        .await?;
    Ok(item)
}

// The UI passes one selected item here only after a successful PAM check.
pub async fn reveal(item: Arc<Item>, title: String) -> Result<Zeroizing<String>, &'static str> {
    if item.label().await.as_deref().ok() != Some(title.as_str())
        || item.is_locked().await.unwrap_or(true)
    {
        return Err("This item changed or locked. Refresh the list and try again.");
    }
    let secret = item
        .secret()
        .await
        .map_err(|_| "Unable to open this item.")?;
    display_value(secret.as_bytes())
}
fn display_value(bytes: &[u8]) -> Result<Zeroizing<String>, &'static str> {
    let text = std::str::from_utf8(bytes)
        .ok()
        .filter(|v| !v.is_empty() && v.len() <= 4096 && !v.contains('\0'))
        .ok_or("This is app data, not a displayable password.")?;
    Ok(Zeroizing::new(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_password_whitespace_and_rejects_binary() {
        assert_eq!(display_value(b"  sample ").unwrap().as_str(), "  sample ");
        assert!(display_value(&[0xff, 0x00]).is_err());
    }
    #[test]
    #[ignore = "creates and removes a unique synthetic entry in an unlocked login keyring"]
    fn encrypted_roundtrip() {
        futures::executor::block_on(async {
            let title = format!(
                "Ferron test {}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let item = save(title.clone(), Zeroizing::new("synthetic".into()))
                .await
                .unwrap();
            let result = async {
                let rings = list(None).await.ok()?;
                let entry = rings
                    .iter()
                    .flat_map(|r| &r.entries)
                    .find(|e| e.title == title && e.item.path() == item.path())?;
                reveal(Arc::clone(&entry.item), title).await.ok()
            }
            .await;
            item.delete(None).await.unwrap();
            assert!(result.is_some_and(|s| s.as_str() == "synthetic"));
        });
    }

    #[test]
    #[ignore = "requires an active Secret Service"]
    fn live_metadata_only() {
        let rings = futures::executor::block_on(list(None)).unwrap();
        assert!(!rings.is_empty());
        println!(
            "{} items",
            rings.iter().map(|r| r.entries.len()).sum::<usize>()
        );
    }
}
