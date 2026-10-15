use std::io::ErrorKind;

/// What went wrong, as far as a script is concerned. Each kind has its own
/// exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Internal,
    Usage,
    DeviceNotFound,
    PortBusy,
    NoResponse,
    DeviceError,
    SafetyRefused,
    VerifyFailed,
    ProtectionTripped,
}

impl Kind {
    pub fn exit_code(self) -> u8 {
        match self {
            Kind::Internal => 1,
            Kind::Usage => 2,
            Kind::DeviceNotFound => 3,
            Kind::PortBusy => 4,
            Kind::NoResponse => 5,
            Kind::DeviceError => 6,
            Kind::SafetyRefused => 7,
            Kind::VerifyFailed => 8,
            Kind::ProtectionTripped => 9,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Internal => "internal",
            Kind::Usage => "usage",
            Kind::DeviceNotFound => "device_not_found",
            Kind::PortBusy => "port_busy",
            Kind::NoResponse => "no_response",
            Kind::DeviceError => "device_error",
            Kind::SafetyRefused => "safety_refused",
            Kind::VerifyFailed => "verify_failed",
            Kind::ProtectionTripped => "protection_tripped",
        }
    }
}

#[derive(Debug)]
pub struct AppError {
    pub kind: Kind,
    pub message: String,
}

impl AppError {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        AppError {
            kind,
            message: message.into(),
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(Kind::Usage, message)
    }
}

impl From<riden::Error> for AppError {
    fn from(err: riden::Error) -> Self {
        use riden::Error as E;
        let kind = match &err {
            E::Open { .. } | E::Io(_) => Kind::DeviceNotFound,
            E::Busy(_) => Kind::PortBusy,
            E::NoResponse => Kind::NoResponse,
            E::Protocol(_) | E::Exception(_) | E::UnsupportedModel(_) => Kind::DeviceError,
            E::VerifyFailed { .. } | E::OutputTurnedOff => Kind::VerifyFailed,
            E::ProtectionTripped(_) => Kind::ProtectionTripped,
            E::InvalidValue(_) => Kind::Usage,
        };
        let mut message = err.to_string();
        match &err {
            E::Open { source, .. } if source.kind() == ErrorKind::PermissionDenied => {
                message.push_str(
                    " (permission denied: is your user in the group that owns the port, \
                     usually uucp or dialout?)",
                );
            }
            E::NoResponse => message.push_str(
                " (check the port, the baud rate, and that the device's interface \
                 setting is set to USB/serial)",
            ),
            E::ProtectionTripped(_) => message.push_str(
                " (check the setpoints and the load against the OVP and OCP values \
                 on the front panel)",
            ),
            _ => {}
        }
        AppError::new(kind, message)
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// Writes the error to stderr, as text or as one JSON object.
pub fn report(err: &AppError, json: bool) {
    if json {
        let value = serde_json::json!({
            "error": { "kind": err.kind.name(), "message": err.message }
        });
        eprintln!("{value}");
    } else {
        eprintln!("error: {}", err.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_are_the_documented_ones() {
        let all = [
            (Kind::Internal, 1),
            (Kind::Usage, 2),
            (Kind::DeviceNotFound, 3),
            (Kind::PortBusy, 4),
            (Kind::NoResponse, 5),
            (Kind::DeviceError, 6),
            (Kind::SafetyRefused, 7),
            (Kind::VerifyFailed, 8),
            (Kind::ProtectionTripped, 9),
        ];
        for (kind, code) in all {
            assert_eq!(kind.exit_code(), code, "{kind:?}");
        }
    }

    #[test]
    fn library_errors_map_to_kinds() {
        use std::time::Duration;
        let kind = |e: riden::Error| AppError::from(e).kind;
        assert_eq!(kind(riden::Error::NoResponse), Kind::NoResponse);
        assert_eq!(kind(riden::Error::Busy(Duration::ZERO)), Kind::PortBusy);
        assert_eq!(kind(riden::Error::Exception(2)), Kind::DeviceError);
        assert_eq!(kind(riden::Error::UnsupportedModel(1)), Kind::DeviceError);
        assert_eq!(kind(riden::Error::Protocol("x".into())), Kind::DeviceError);
        assert_eq!(
            kind(riden::Error::VerifyFailed {
                register: 8,
                wrote: 1,
                read: 2
            }),
            Kind::VerifyFailed
        );
        assert_eq!(
            kind(riden::Error::ProtectionTripped(riden::Protection::Ocp)),
            Kind::ProtectionTripped
        );
        assert_eq!(kind(riden::Error::OutputTurnedOff), Kind::VerifyFailed);
        assert_eq!(kind(riden::Error::InvalidValue("x".into())), Kind::Usage);
    }

    #[test]
    fn permission_denied_is_explained() {
        let err = riden::Error::Open {
            port: "/dev/ttyUSB0".into(),
            source: std::io::Error::from(ErrorKind::PermissionDenied),
        };
        let app = AppError::from(err);
        assert_eq!(app.kind, Kind::DeviceNotFound);
        assert!(app.message.contains("permission denied"));
    }
}
