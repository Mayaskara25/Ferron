use std::collections::HashMap;

use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant, proxy::CacheProperties};

use super::model::BluetoothAdapterState;

const BLUEZ_SERVICE: &str = "org.bluez";
const OBJECT_MANAGER_PATH: &str = "/";
const OBJECT_MANAGER_INTERFACE: &str = "org.freedesktop.DBus.ObjectManager";
const ADAPTER_INTERFACE: &str = "org.bluez.Adapter1";

type RawManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;
pub(crate) type ManagedObjects = HashMap<String, HashMap<String, HashMap<String, OwnedVariant>>>;

pub struct BluetoothManager {
    system_bus: Connection,
}

impl BluetoothManager {
    pub async fn new() -> zbus::Result<Self> {
        Ok(Self {
            system_bus: Connection::system().await?,
        })
    }

    pub async fn get_status(&self) -> Result<BluetoothAdapterState, String> {
        let objects = self.managed_objects().await?;
        select_adapter_state(&objects)
    }

    pub async fn set_powered(&self, enabled: bool) -> Result<bool, String> {
        let objects = self.managed_objects().await?;
        let Some((path, _)) = select_adapter(&objects)? else {
            return Err("No Bluetooth adapter available".into());
        };

        let proxy = self.proxy(path.as_str(), ADAPTER_INTERFACE).await?;
        proxy
            .set_property("Powered", enabled)
            .await
            .map_err(|error| format!("Failed to set Bluetooth power state: {error}"))?;

        proxy
            .get_property::<bool>("Powered")
            .await
            .map_err(|error| format!("Failed to confirm Bluetooth power state: {error}"))
    }

    async fn managed_objects(&self) -> Result<ManagedObjects, String> {
        let proxy = self
            .proxy(OBJECT_MANAGER_PATH, OBJECT_MANAGER_INTERFACE)
            .await?;
        let raw: RawManagedObjects = proxy
            .call("GetManagedObjects", &())
            .await
            .map_err(|error| format!("Failed to read BlueZ objects: {error}"))?;

        Ok(raw
            .into_iter()
            .map(|(path, interfaces)| (path.as_str().to_owned(), interfaces))
            .collect())
    }

    async fn proxy<'a>(&self, path: &'a str, interface: &'a str) -> Result<Proxy<'a>, String> {
        zbus::proxy::Builder::new(&self.system_bus)
            .destination(BLUEZ_SERVICE)
            .path(path)
            .interface(interface)
            .cache_properties(CacheProperties::No)
            .build()
            .await
            .map_err(|error| format!("Failed to create BlueZ proxy for {interface}: {error}"))
    }
}

pub(crate) fn select_adapter_state(
    objects: &ManagedObjects,
) -> Result<BluetoothAdapterState, String> {
    Ok(select_adapter(objects)?
        .map(|(_, state)| state)
        .unwrap_or(BluetoothAdapterState::NoAdapter))
}

fn select_adapter(
    objects: &ManagedObjects,
) -> Result<Option<(String, BluetoothAdapterState)>, String> {
    let mut paths: Vec<&str> = objects
        .iter()
        .filter(|(_, interfaces)| interfaces.contains_key(ADAPTER_INTERFACE))
        .map(|(path, _)| path.as_str())
        .collect();
    paths.sort_unstable();

    let Some(path) = paths.into_iter().next() else {
        return Ok(None);
    };

    let props = &objects[path][ADAPTER_INTERFACE];
    let Some(raw_powered) = props.get("Powered") else {
        return Err(format!(
            "Bluetooth adapter {path} is missing Powered property"
        ));
    };
    let Some(powered) = variant_bool(raw_powered) else {
        return Err(format!(
            "Bluetooth adapter {path} has non-boolean Powered property"
        ));
    };

    let state = if powered {
        BluetoothAdapterState::On
    } else {
        BluetoothAdapterState::Off
    };
    Ok(Some((path.to_owned(), state)))
}

fn variant_bool(raw: &OwnedVariant) -> Option<bool> {
    let mut value: &Variant<'_> = raw;
    while let Variant::Variant(inner) = value {
        value = inner;
    }
    match value {
        Variant::Bool(powered) => Some(*powered),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(value: Variant<'static>) -> OwnedVariant {
        OwnedVariant::try_from(value).expect("owned variant")
    }

    fn adapter(
        powered: Option<Variant<'static>>,
    ) -> HashMap<String, HashMap<String, OwnedVariant>> {
        let mut props = HashMap::new();
        if let Some(value) = powered {
            props.insert("Powered".to_owned(), owned(value));
        }
        let mut interfaces = HashMap::new();
        interfaces.insert(ADAPTER_INTERFACE.to_owned(), props);
        interfaces
    }

    #[test]
    fn single_powered_on_and_off_adapters() {
        let mut on = ManagedObjects::new();
        on.insert(
            "/org/bluez/hci0".to_owned(),
            adapter(Some(Variant::Bool(true))),
        );
        assert_eq!(select_adapter_state(&on), Ok(BluetoothAdapterState::On));

        let mut off = ManagedObjects::new();
        off.insert(
            "/org/bluez/hci0".to_owned(),
            adapter(Some(Variant::Bool(false))),
        );
        assert_eq!(select_adapter_state(&off), Ok(BluetoothAdapterState::Off));
    }

    #[test]
    fn empty_or_device_only_objects_report_no_adapter() {
        assert_eq!(
            select_adapter_state(&ManagedObjects::new()),
            Ok(BluetoothAdapterState::NoAdapter)
        );

        let mut device_only = ManagedObjects::new();
        let mut interfaces = HashMap::new();
        interfaces.insert("org.bluez.Device1".to_owned(), HashMap::new());
        device_only.insert(
            "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF".to_owned(),
            interfaces,
        );

        assert_eq!(
            select_adapter_state(&device_only),
            Ok(BluetoothAdapterState::NoAdapter)
        );
    }

    #[test]
    fn multiple_adapters_select_sorted_path_deterministically() {
        let mut objects = ManagedObjects::new();
        objects.insert(
            "/org/bluez/hci1".to_owned(),
            adapter(Some(Variant::Bool(true))),
        );
        objects.insert(
            "/org/bluez/hci0".to_owned(),
            adapter(Some(Variant::Bool(false))),
        );

        assert_eq!(
            select_adapter(&objects),
            Ok(Some((
                "/org/bluez/hci0".to_owned(),
                BluetoothAdapterState::Off
            )))
        );
        assert_eq!(
            select_adapter_state(&objects),
            Ok(BluetoothAdapterState::Off)
        );
    }

    #[test]
    fn variant_wrapped_powered_property_is_unwrapped() {
        let mut objects = ManagedObjects::new();
        objects.insert(
            "/org/bluez/hci2".to_owned(),
            adapter(Some(Variant::Variant(Box::new(Variant::Bool(true))))),
        );

        assert_eq!(
            select_adapter_state(&objects),
            Ok(BluetoothAdapterState::On)
        );
    }

    #[test]
    fn missing_or_non_boolean_powered_property_returns_error() {
        let mut missing = ManagedObjects::new();
        missing.insert("/org/bluez/hci0".to_owned(), adapter(None));
        assert!(select_adapter_state(&missing).is_err());

        let mut wrong_type = ManagedObjects::new();
        wrong_type.insert(
            "/org/bluez/hci0".to_owned(),
            adapter(Some(Variant::Str("yes".into()))),
        );
        assert!(select_adapter_state(&wrong_type).is_err());
    }
}
