#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
    KeyboardMouse,
    Storage,
    Audio,
    Camera,
    Phone,
    Network,
    Usb,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Keyboard => "Keyboard",
            Self::Mouse => "Mouse",
            Self::KeyboardMouse => "Keyboard and mouse",
            Self::Storage => "USB storage",
            Self::Audio => "USB audio device",
            Self::Camera => "Camera",
            Self::Phone => "Phone",
            Self::Network => "USB network device",
            Self::Usb => "USB device",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Keyboard => "input-keyboard",
            Self::Mouse => "input-mouse",
            Self::KeyboardMouse => "input-keyboard",
            Self::Storage => "drive-removable-media",
            Self::Audio => "audio-headphones",
            Self::Camera => "camera-web",
            Self::Phone => "phone",
            Self::Network => "network-wired",
            Self::Usb => "drive-removable-media-usb",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HardwareDevice {
    pub name: String,
    pub kind: DeviceKind,
}

#[derive(Debug, Clone)]
pub enum HardwareEvent {
    Connected(HardwareDevice),
    Disconnected(HardwareDevice),
}
