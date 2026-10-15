//! Modbus RTU framing for the two function codes the device needs.

use crate::error::{Error, Result};

pub const FN_READ_HOLDING: u8 = 0x03;
pub const FN_WRITE_SINGLE: u8 = 0x06;

/// Largest register count of one read request allowed by Modbus.
pub const MAX_READ_COUNT: u16 = 125;

/// Length of a Modbus exception response (address, function, code, CRC).
pub const EXCEPTION_LEN: usize = 5;

/// Length of the response to a single register write (an echo of the request).
pub const WRITE_RESPONSE_LEN: usize = 8;

/// CRC-16/MODBUS (polynomial 0xA001 reflected, initial value 0xFFFF).
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

fn with_crc(mut frame: Vec<u8>) -> Vec<u8> {
    let crc = crc16(&frame);
    frame.push((crc & 0xFF) as u8);
    frame.push((crc >> 8) as u8);
    frame
}

/// Request frame for "read `count` holding registers starting at `start`".
pub fn read_request(address: u8, start: u16, count: u16) -> Vec<u8> {
    let [sh, sl] = start.to_be_bytes();
    let [ch, cl] = count.to_be_bytes();
    with_crc(vec![address, FN_READ_HOLDING, sh, sl, ch, cl])
}

/// Request frame for "write `value` to holding register `register`".
pub fn write_request(address: u8, register: u16, value: u16) -> Vec<u8> {
    let [rh, rl] = register.to_be_bytes();
    let [vh, vl] = value.to_be_bytes();
    with_crc(vec![address, FN_WRITE_SINGLE, rh, rl, vh, vl])
}

/// Length of the normal response to a read of `count` registers.
pub fn read_response_len(count: u16) -> usize {
    5 + 2 * usize::from(count)
}

/// Checks length, CRC, address and exception status common to all responses.
fn check_frame(address: u8, function: u8, frame: &[u8]) -> Result<()> {
    if frame.len() < EXCEPTION_LEN {
        return Err(Error::Protocol(format!(
            "response too short ({} bytes)",
            frame.len()
        )));
    }
    let (body, crc) = frame.split_at(frame.len() - 2);
    if crc16(body).to_le_bytes() != [crc[0], crc[1]] {
        return Err(Error::Protocol("CRC mismatch".into()));
    }
    if frame[0] != address {
        return Err(Error::Protocol(format!(
            "response from address {}, expected {address}",
            frame[0]
        )));
    }
    if frame[1] == function | 0x80 {
        if frame.len() != EXCEPTION_LEN {
            return Err(Error::Protocol("malformed exception response".into()));
        }
        return Err(Error::Exception(frame[2]));
    }
    if frame[1] != function {
        return Err(Error::Protocol(format!(
            "function code {:#04x} in response, expected {function:#04x}",
            frame[1]
        )));
    }
    Ok(())
}

/// Validates the response to a read request and returns the register values.
pub fn parse_read_response(address: u8, count: u16, frame: &[u8]) -> Result<Vec<u16>> {
    check_frame(address, FN_READ_HOLDING, frame)?;
    let expected = read_response_len(count);
    if frame.len() != expected || usize::from(frame[2]) != 2 * usize::from(count) {
        return Err(Error::Protocol(format!(
            "expected {expected} bytes for {count} registers, got {}",
            frame.len()
        )));
    }
    Ok(frame[3..frame.len() - 2]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_be_bytes(*pair))
        .collect())
}

/// Validates the response to a write request, which must echo the request.
pub fn parse_write_response(request: &[u8], frame: &[u8]) -> Result<()> {
    check_frame(request[0], FN_WRITE_SINGLE, frame)?;
    if frame != request {
        return Err(Error::Protocol(
            "write response does not echo the request".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    // Frames captured from a real RK6006 during exploration.
    const REQ_REG0: &str = "01 03 00 00 00 01 84 0a";
    const RSP_REG0: &str = "01 03 02 ea a2 76 9d";
    const REQ_0_19: &str = "01 03 00 00 00 14 45 c5";
    const RSP_0_19: &str = "01 03 28 ea a2 00 00 3b 13 00 6d 00 00 00 20 00 00 00 5a 05 76 17 d4 00 00 00 00 00 00 00 00 1a b2 00 00 00 00 00 00 00 00 00 00 2c 2e";
    const REQ_32_41: &str = "01 03 00 20 00 0a c4 07";
    const RSP_32_41: &str =
        "01 03 14 00 00 00 00 00 01 00 49 00 01 00 64 00 00 00 00 00 00 00 00 1f 50";

    #[test]
    fn crc_of_known_frames() {
        assert_eq!(crc16(&hex("01 03 00 00 00 01")).to_le_bytes(), [0x84, 0x0a]);
        assert_eq!(crc16(&hex("01 03 02 ea a2")).to_le_bytes(), [0x76, 0x9d]);
    }

    #[test]
    fn read_requests_match_captured_frames() {
        assert_eq!(read_request(1, 0, 1), hex(REQ_REG0));
        assert_eq!(read_request(1, 0, 20), hex(REQ_0_19));
        assert_eq!(read_request(1, 32, 10), hex(REQ_32_41));
    }

    #[test]
    fn write_request_layout() {
        let frame = write_request(1, 8, 1398);
        assert_eq!(&frame[..6], &[1, 6, 0, 8, 0x05, 0x76]);
        assert_eq!(
            crc16(&frame),
            0,
            "CRC over a frame including its CRC is zero"
        );
    }

    #[test]
    fn decodes_captured_responses() {
        assert_eq!(
            parse_read_response(1, 1, &hex(RSP_REG0)).unwrap(),
            vec![60066]
        );

        let regs = parse_read_response(1, 20, &hex(RSP_0_19)).unwrap();
        assert_eq!(regs.len(), 20);
        assert_eq!((regs[8], regs[9], regs[14]), (1398, 6100, 6834));

        let regs = parse_read_response(1, 10, &hex(RSP_32_41)).unwrap();
        assert_eq!((regs[2], regs[3]), (1, 73));
    }

    #[test]
    fn rejects_bad_crc() {
        let mut frame = hex(RSP_REG0);
        *frame.last_mut().unwrap() ^= 0xFF;
        assert!(
            matches!(parse_read_response(1, 1, &frame), Err(Error::Protocol(m)) if m.contains("CRC"))
        );
    }

    #[test]
    fn rejects_wrong_address() {
        let frame = with_crc(vec![2, 3, 2, 0xea, 0xa2]);
        assert!(matches!(
            parse_read_response(1, 1, &frame),
            Err(Error::Protocol(_))
        ));
    }

    #[test]
    fn rejects_wrong_function() {
        let frame = with_crc(vec![1, 4, 2, 0xea, 0xa2]);
        assert!(matches!(
            parse_read_response(1, 1, &frame),
            Err(Error::Protocol(_))
        ));
    }

    #[test]
    fn rejects_wrong_length() {
        // A correct frame for 1 register, but 2 were requested.
        assert!(matches!(
            parse_read_response(1, 2, &hex(RSP_REG0)),
            Err(Error::Protocol(_))
        ));
        // Truncated frame.
        assert!(matches!(
            parse_read_response(1, 1, &hex(RSP_REG0)[..4]),
            Err(Error::Protocol(_))
        ));
    }

    #[test]
    fn reports_exception_code() {
        let frame = with_crc(vec![1, 0x83, 0x02]);
        assert!(matches!(
            parse_read_response(1, 1, &frame),
            Err(Error::Exception(2))
        ));
    }

    #[test]
    fn write_response_must_echo_request() {
        let req = write_request(1, 18, 1);
        assert!(parse_write_response(&req, &req).is_ok());
        let other = write_request(1, 18, 0);
        assert!(matches!(
            parse_write_response(&req, &other),
            Err(Error::Protocol(_))
        ));
    }
}
