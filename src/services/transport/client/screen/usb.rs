use super::mobile;
use crate::runtime::platform::{Context, Result};
use crate::{
    application::{DeviceField, DeviceFlow},
    services::transport::client::store::output,
};
use std::process::Command;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::services::transport::client) struct Phone {
    pub serial: String,
    model: String,
    transport: String,
}

pub(in crate::services::transport::client) fn select(
    list: &str,
    requested: Option<&str>,
    usb_serial: Option<&str>,
) -> Result<Phone> {
    let mut choices = Vec::new();
    let mut unavailable = false;
    for line in list.lines() {
        let mut words = line.split_whitespace();
        let (Some(serial), Some(state)) = (words.next(), words.next()) else {
            continue;
        };
        if serial.contains(':')
            || serial.starts_with("emulator-")
            || serial.contains("_adb-tls-")
            || serial.starts_with('-')
        {
            continue;
        }
        let fields: Vec<_> = words.collect();
        let field = |key: &str| {
            fields
                .iter()
                .find_map(|s| s.strip_prefix(key))
                .unwrap_or("")
        };
        if field("usb:").is_empty() && usb_serial != Some(serial) {
            if state == "unauthorized" {
                unavailable = true
            }
            continue;
        }
        if requested.is_some_and(|s| s != serial) {
            continue;
        }
        if state != "device" {
            unavailable = true;
            continue;
        }
        let transport = field("transport_id:");
        if transport.is_empty() {
            return Err(std::io::Error::other(
                "ADB is too old. Update the platform tools on this computer.",
            )
            .into());
        }
        choices.push(Phone {
            serial: serial.into(),
            model: field("model:").replace('_', " "),
            transport: transport.into(),
        });
    }
    if !(!choices.is_empty() || !unavailable) {
        return Err(std::io::Error::other(
            "Unlock the phone, allow USB debugging on this computer, then run /usb again.",
        )
        .into());
    }
    if choices.len() > 1 {
        return Err(std::io::Error::other(format!("Multiple USB devices. Use /usb control SERIAL or /usb screen SERIAL. Available devices · {}",
        choices
            .iter()
            .map(|p| p.serial.as_str())
            .collect::<Vec<_>>()
            .join(", "))).into());
    }
    choices.pop().context("No authorized USB phone. Connect a data cable, enable USB debugging and accept the prompt on your phone. Run /usb again.")
}
fn detect(serial: Option<&str>) -> Result<Phone> {
    let list = output(Command::new("adb").args(["devices", "-l"]))?;
    // Some libusb backends omit the physical USB path in the device listing.
    let usb = output(Command::new("adb").args(["-d", "get-serialno"])).ok();
    select(&list, serial, usb.as_deref())
}
struct Usb {
    phone: Phone,
    control: bool,
}
pub(super) fn start(args: &[String]) -> Result<Box<dyn DeviceFlow>> {
    let (control, serial) = match args {
        [] => (true, None),
        [mode, rest @ ..] if rest.len() <= 1 && matches!(mode.as_str(), "screen" | "control") => {
            (mode == "control", rest.first().map(String::as_str))
        }
        _ => {
            return Err(
                std::io::Error::other("Use /usb, /usb screen or /usb control SERIAL").into(),
            );
        }
    };
    Ok(Box::new(Usb {
        phone: detect(serial)?,
        control,
    }))
}
impl DeviceFlow for Usb {
    fn question(&self) -> (String, &'static str, DeviceField) {
        (
            format!("USB · {} · {}", self.phone.model, self.phone.serial),
            if self.control {
                "View and control this phone with the keyboard and mouse?\nClose the window or unplug the cable to stop."
            } else {
                "View this phone without controlling it?\nUSB debugging permissions still apply."
            },
            DeviceField::Confirm,
        )
    }
    fn submit(&mut self, _: &str) -> Result<bool> {
        if !(detect(Some(&self.phone.serial))? == self.phone) {
            return Err(std::io::Error::other("USB device changed. Run /usb again.").into());
        }
        mobile::project(
            &self.phone.serial,
            &format!("USB · {}", self.phone.model),
            self.control,
            || Ok(()),
        )?;
        Ok(true)
    }
}
