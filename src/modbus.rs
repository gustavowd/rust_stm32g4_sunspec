use crc16::{State, MODBUS};
use heapless::Vec;
use rmodbus::{
    server::{ModbusFrame, Read, Write},
    ErrorKind, ModbusProto,
};
use sunspec_models::models::{Error as SunSpecError, Models};

pub const UNIT_ID: u8 = 1;
#[cfg(test)]
#[path = "modbus_tests.rs"]
mod tests;
const MAX_FRAME: usize = 256;
const MAX_READ_REGISTERS: usize = 125;
const MAX_WRITE_REGISTERS: usize = 123;
// Signature, model header, then the DA point at offset 64.
const DEVICE_ADDRESS_REGISTER: u16 = 40068;

fn map_error(error: SunSpecError) -> ErrorKind {
    match error {
        SunSpecError::InvalidAddress | SunSpecError::ReadOnlyPoint(_) => {
            ErrorKind::IllegalDataAddress
        }
        SunSpecError::PartialPoint | SunSpecError::InvalidString(_) => ErrorKind::IllegalDataValue,
        SunSpecError::LengthOverflow
        | SunSpecError::BufferTooSmall
        | SunSpecError::InvalidLayout(_) => ErrorKind::SlaveDeviceFailure,
    }
}

/// Process one complete RTU ADU. An empty response means no reply is required.
pub fn process_frame(
    request: &[u8],
    models: &mut Models<'_>,
    unit_id: &mut u8,
    response: &mut Vec<u8, MAX_FRAME>,
) -> Result<(), ErrorKind> {
    response.clear();
    if request.len() < 4 || request.len() > MAX_FRAME {
        return Err(ErrorKind::FrameBroken);
    }
    let payload_len = request.len() - 2;
    let crc = u16::from_le_bytes([request[payload_len], request[payload_len + 1]]);
    if State::<MODBUS>::calculate(&request[..payload_len]) != crc {
        return Err(ErrorKind::FrameCRCError);
    }
    if request[1] >= 0x80 {
        return Err(ErrorKind::FrameBroken);
    }
    // rmodbus accepts trailing bytes, so check the exact length for supported
    // request formats. The CRC has already been checked for the entire frame.
    let expected_len = match request[1] {
        // Unit ID + function + address + count/value + CRC.
        1..=6 => Some(8),
        // Unit ID + function + address + count + byte count + data + CRC.
        // Byte count is at offset 6; the remaining fields total 9 bytes.
        15 | 16 if request.len() >= 7 => Some(9 + usize::from(request[6])),
        // A multiple-write request without a byte-count field is incomplete.
        15 | 16 => return Err(ErrorKind::FrameBroken),
        // Let rmodbus handle functions whose request format is not checked here.
        _ => None,
    };
    if expected_len.is_some_and(|len| len != request.len()) {
        return Err(ErrorKind::FrameBroken);
    }

    let mut frame = ModbusFrame::new(*unit_id, request, ModbusProto::Rtu, response);
    frame.parse()?;
    if frame.processing_required {
        let invalid_count = frame.count == 0
            || (matches!(request[1], 3 | 4) && usize::from(frame.count) > MAX_READ_REGISTERS)
            || (request[1] == 16
                && (usize::from(frame.count) > MAX_WRITE_REGISTERS
                    || usize::from(request[6]) != usize::from(frame.count) * 2));
        if invalid_count {
            frame.set_modbus_error_if_unset(&ErrorKind::IllegalDataValue)?;
        } else if frame.readonly {
            let result = if request[1] != 3 {
                Err(ErrorKind::IllegalDataAddress)
            } else {
                match frame.get_external_read()? {
                    Read::Words(read) => {
                        let mut words = [0u16; MAX_READ_REGISTERS];
                        let values = &mut words[..usize::from(read.count)];
                        match models.read_registers(read.address, values) {
                            Ok(()) => {
                                for (bytes, word) in read.buf.chunks_exact_mut(2).zip(values.iter())
                                {
                                    bytes.copy_from_slice(&word.to_be_bytes());
                                }
                                Ok(())
                            }

                            Err(error) => Err(map_error(error)),
                        }
                    }
                    Read::Bits(_) => Err(ErrorKind::IllegalDataAddress),
                }
            };
            frame.process_external_read(result)?;
        } else {
            let result = if !matches!(request[1], 6 | 16) {
                Err(ErrorKind::IllegalDataAddress)
            } else {
                match frame.get_external_write()? {
                    Write::Words(write) => {
                        let mut words = [0u16; MAX_WRITE_REGISTERS];
                        let values = &mut words[..usize::from(write.count)];
                        for (word, bytes) in values.iter_mut().zip(write.data.chunks_exact(2)) {
                            *word = u16::from_be_bytes([bytes[0], bytes[1]]);
                        }
                        let da_index = DEVICE_ADDRESS_REGISTER
                            .checked_sub(write.address)
                            .map(usize::from);
                        let new_unit = da_index.and_then(|index| values.get(index)).copied();
                        if new_unit.is_some_and(|value| !(1..=247).contains(&value)) {
                            Err(ErrorKind::IllegalDataValue)
                        } else {
                            match models.write_registers(write.address, values) {
                                Ok(()) => {
                                    if let Some(value) = new_unit {
                                        *unit_id = value as u8;
                                    }
                                    Ok(())
                                }
                                Err(error) => Err(map_error(error)),
                            }
                        }
                    }
                    Write::Bits(_) => Err(ErrorKind::IllegalDataAddress),
                }
            };
            frame.process_external_write(result)?;
        }
    }
    if frame.response_required {
        frame.finalize_response()?;
    } else {
        response.clear();
    }
    Ok(())
}
