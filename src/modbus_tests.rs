use super::*;
use sunspec_models::models::{Model, Model1, Model213};

fn request(payload: &[u8]) -> Vec<u8, MAX_FRAME> {
    let mut frame = Vec::new();
    frame.extend_from_slice(payload).unwrap();
    frame
        .extend_from_slice(&State::<MODBUS>::calculate(payload).to_le_bytes())
        .unwrap();
    frame
}

fn exchange(models: &mut Models<'_>, unit: &mut u8, payload: &[u8]) -> Vec<u8, MAX_FRAME> {
    let mut response = Vec::new();
    process_frame(&request(payload), models, unit, &mut response).unwrap();
    response
}

#[test]
fn reads_sunspec_signature_and_models() {
    let mut common = Model1::default();
    let mut meter = Model213::default();
    let mut entries: [&mut dyn Model; 2] = [&mut common, &mut meter];
    let mut models = Models {
        models: &mut entries,
    };
    let mut unit = UNIT_ID;
    assert_eq!(
        exchange(&mut models, &mut unit, &[1, 3, 0x9c, 0x40, 0, 4]),
        request(&[1, 3, 8, 0x53, 0x75, 0x6e, 0x53, 0, 1, 0, 66])
    );
    assert_eq!(
        exchange(&mut models, &mut unit, &[1, 3, 0x9c, 0x86, 0, 2]),
        request(&[1, 3, 4, 0, 213, 0, 124])
    );
    let response = exchange(&mut models, &mut unit, &[1, 3, 0x9c, 0x40, 0, 125]);
    assert_eq!(response.len(), 255);
    assert_eq!(&response[..3], &[1, 3, 250]);
    assert!(exchange(&mut models, &mut unit, &[2, 3, 0x9c, 0x40, 0, 2]).is_empty());
}

#[test]
fn reading_current_reflects_model_updates() {
    let mut common = Model1::default();
    let mut meter = Model213::default();
    let mut unit = UNIT_ID;

    for (value, bytes) in [(1.0, [0x3f, 0x80, 0, 0]), (2.0, [0x40, 0, 0, 0])] {
        meter.a = value;
        let mut entries: [&mut dyn Model; 2] = [&mut common, &mut meter];
        let mut models = Models {
            models: &mut entries,
        };
        let response = exchange(&mut models, &mut unit, &[1, 3, 0x9c, 0x88, 0, 2]);
        assert_eq!(
            &response[..7],
            &[1, 3, 4, bytes[0], bytes[1], bytes[2], bytes[3]]
        );
    }
}

#[test]
fn reports_exceptions_and_rejects_bad_frames() {
    let mut common = Model1::default();
    let mut meter = Model213::default();
    let mut entries: [&mut dyn Model; 2] = [&mut common, &mut meter];
    let mut models = Models {
        models: &mut entries,
    };
    let mut unit = UNIT_ID;
    let mut response = Vec::new();
    for (payload, expected) in [
        (&[1, 3, 0, 0, 0, 1][..], &[1, 0x83, 2][..]),
        (&[1, 3, 0x9c, 0x40, 0, 0], &[1, 0x83, 3]),
        (&[1, 3, 0x9c, 0x40, 0, 126], &[1, 0x83, 3]),
        (&[1, 6, 0x9c, 0x40, 0, 1], &[1, 0x86, 2]),
        (&[1, 16, 0x9c, 0x84, 0, 2, 2, 0, 3], &[1, 0x90, 3]),
        (&[1, 0x41, 0, 0, 0, 0], &[1, 0xc1, 1]),
    ] {
        assert_eq!(exchange(&mut models, &mut unit, payload), request(expected));
    }
    let mut bad_crc = request(&[1, 3, 0x9c, 0x40, 0, 1]);
    bad_crc[2] ^= 1;
    assert_eq!(
        process_frame(&bad_crc, &mut models, &mut unit, &mut response),
        Err(ErrorKind::FrameCRCError)
    );
    assert_eq!(
        process_frame(&request(&[1, 0x80]), &mut models, &mut unit, &mut response),
        Err(ErrorKind::FrameBroken)
    );
    assert_eq!(
        process_frame(
            &request(&[1, 3, 0x9c, 0x40, 0, 1, 0]),
            &mut models,
            &mut unit,
            &mut response
        ),
        Err(ErrorKind::FrameBroken)
    );
}

#[test]
fn device_address_write_changes_unit_and_broadcast_has_no_response() {
    let mut common = Model1::default();
    common.da = 1;
    let mut meter = Model213::default();
    let mut entries: [&mut dyn Model; 2] = [&mut common, &mut meter];
    let mut models = Models {
        models: &mut entries,
    };
    let mut unit = UNIT_ID;
    assert_eq!(
        exchange(&mut models, &mut unit, &[1, 6, 0x9c, 0x84, 0, 2]),
        request(&[1, 6, 0x9c, 0x84, 0, 2])
    );
    assert_eq!(unit, 2);
    assert!(exchange(&mut models, &mut unit, &[1, 3, 0x9c, 0x40, 0, 1]).is_empty());
    assert_eq!(
        exchange(&mut models, &mut unit, &[2, 6, 0x9c, 0x84, 0, 0]),
        request(&[2, 0x86, 3])
    );
    assert_eq!(unit, 2);
    assert!(exchange(&mut models, &mut unit, &[0, 6, 0x9c, 0x84, 0, 3]).is_empty());
    assert_eq!(unit, 3);
    assert_eq!(
        exchange(&mut models, &mut unit, &[3, 16, 0x9c, 0x84, 0, 1, 2, 0, 4]),
        request(&[3, 16, 0x9c, 0x84, 0, 1])
    );
    assert_eq!(unit, 4);
}
