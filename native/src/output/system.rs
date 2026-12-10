//! The devices the app offers (ADR-0001, D8): the platform's devices, plus
//! the device-less `"null"` output in debug builds (Flutter integration
//! tests and machines without a sound card).

use super::backend::{DeviceProvider, OutputDevice, OutputDeviceInfo};
#[cfg(debug_assertions)]
use super::null_device::{NullConfig, NullProvider};
use crate::error::EngineResult;

/// Id of the debug-only null device.
pub const NULL_DEVICE_ID: &str = "null";

pub struct SystemDevices {
    #[cfg(debug_assertions)]
    null: NullProvider,
}

impl SystemDevices {
    pub fn new() -> Self {
        Self {
            #[cfg(debug_assertions)]
            null: NullProvider::new(NullConfig::default()).0,
        }
    }
}

/// Lists the devices the app offers (slow: probes the system).
pub fn list_devices() -> EngineResult<Vec<OutputDeviceInfo>> {
    SystemDevices::new().list()
}

impl Default for SystemDevices {
    fn default() -> Self {
        Self::new()
    }
}

impl DeviceProvider for SystemDevices {
    fn list(&self) -> EngineResult<Vec<OutputDeviceInfo>> {
        #[allow(unused_mut)]
        let mut devices = platform::list()?;
        #[cfg(debug_assertions)]
        devices.extend(self.null.list()?);
        Ok(devices)
    }

    fn open(&self, id: Option<&str>) -> EngineResult<Box<dyn OutputDevice>> {
        #[cfg(debug_assertions)]
        if id == Some(NULL_DEVICE_ID) {
            return self.null.open(id);
        }
        platform::open(id)
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use crate::error::EngineResult;
    use crate::output::backend::{DeviceProvider, OutputDevice, OutputDeviceInfo};
    use crate::output::cpal_backend::CpalProvider;

    pub fn list() -> EngineResult<Vec<OutputDeviceInfo>> {
        CpalProvider {}.list()
    }

    pub fn open(id: Option<&str>) -> EngineResult<Box<dyn OutputDevice>> {
        CpalProvider {}.open(id)
    }
}

/// Android output arrives with step 9 (AAudio through cpal).
#[cfg(target_os = "android")]
mod platform {
    use crate::error::{EngineError, EngineErrorKind, EngineResult};
    use crate::output::backend::{OutputDevice, OutputDeviceInfo};

    pub fn list() -> EngineResult<Vec<OutputDeviceInfo>> {
        Ok(Vec::new())
    }

    pub fn open(_id: Option<&str>) -> EngineResult<Box<dyn OutputDevice>> {
        Err(EngineError::new(
            EngineErrorKind::DeviceUnavailable,
            "audio output is not available on Android yet",
        ))
    }
}
