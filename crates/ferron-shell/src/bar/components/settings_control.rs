use calloop::channel::Sender;
use ferron_services::services::{
    audio::volume::{AudioBackend, AudioDevices, AudioState},
    display::brightness::BrightnessBackend,
};
use tokio::sync::mpsc::UnboundedReceiver;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlChange {
    Brightness(u8),
    Volume(u8),
    ReadVolume,
    ReadAudioDevices,
    SetDefaultAudioDevice(u32),
}

#[derive(Debug)]
pub struct ControlRequest {
    pub generation: u64,
    pub change: ControlChange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlValue {
    Brightness(u8),
    Volume(AudioState),
    AudioDevices(AudioDevices),
}

#[derive(Debug)]
pub struct ControlResult {
    pub generation: u64,
    pub result: Result<ControlValue, String>,
}

pub async fn control_service(
    mut requests: UnboundedReceiver<ControlRequest>,
    results: Sender<ControlResult>,
) {
    let mut pending = None;
    loop {
        let mut request = match pending.take() {
            Some(request) => request,
            None => match requests.recv().await {
                Some(request) => request,
                None => return,
            },
        };

        loop {
            match requests.try_recv() {
                Ok(next) if same_control(request.change, next.change) => request = next,
                Ok(next) => {
                    pending = Some(next);
                    break;
                }
                Err(_) => break,
            }
        }

        let change = request.change;
        let result = tokio::task::spawn_blocking(move || match change {
            ControlChange::Brightness(percent) => {
                BrightnessBackend::set(percent).map(|state| ControlValue::Brightness(state.percent))
            }
            ControlChange::ReadVolume => AudioBackend::get().map(ControlValue::Volume),
            ControlChange::Volume(percent) => {
                AudioBackend::set_volume(percent).map(ControlValue::Volume)
            }
            ControlChange::ReadAudioDevices => {
                AudioBackend::list_devices().map(ControlValue::AudioDevices)
            }
            ControlChange::SetDefaultAudioDevice(id) => {
                AudioBackend::set_default_device(id).map(ControlValue::AudioDevices)
            }
        })
        .await
        .map_err(|error| format!("settings control worker failed: {error}"))
        .and_then(|result| result);

        if results
            .send(ControlResult {
                generation: request.generation,
                result,
            })
            .is_err()
        {
            return;
        }
    }

    fn same_control(left: ControlChange, right: ControlChange) -> bool {
        matches!(
            (left, right),
            (ControlChange::Brightness(_), ControlChange::Brightness(_))
                | (ControlChange::Volume(_), ControlChange::Volume(_))
        )
    }
}
