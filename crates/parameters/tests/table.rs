//! What tells two tables apart.

mod common;

use common::*;
use parameters::{Access, Parameter, ParameterId, Persistence, Range, Table, Value, Values};

#[test]
fn every_field_but_the_name_is_in_the_fingerprint() {
    let fingerprint = |parameter| Table::new([parameter]).fingerprint();
    let original = fingerprint(PEDAL_ROW);

    assert_eq!(
        fingerprint(Parameter {
            name: "Another name",
            ..PEDAL_ROW
        }),
        original
    );

    let range = |default, min, max| Parameter {
        range: Range::U32 { default, min, max },
        ..PEDAL_ROW
    };
    let changed = [
        Parameter {
            id: ParameterId::new(2),
            ..PEDAL_ROW
        },
        Parameter {
            unit: "mA",
            ..PEDAL_ROW
        },
        range(501, 0, 5_000),
        range(500, 1, 5_000),
        range(500, 0, 5_001),
        Parameter {
            range: Range::I32 {
                default: 500,
                min: 0,
                max: 5_000,
            },
            ..PEDAL_ROW
        },
        Parameter {
            access: Access::Always,
            ..PEDAL_ROW
        },
        Parameter {
            persistence: Persistence::Live,
            ..PEDAL_ROW
        },
    ];
    for parameter in changed {
        assert_ne!(fingerprint(parameter), original, "{parameter:?}");
    }
}

#[test]
#[should_panic(expected = "out of order")]
fn the_ids_must_ascend() {
    Table::new([TEMPERATURE_ROW, PEDAL_ROW]);
}

#[test]
fn a_value_is_set_only_within_its_bounds_and_type() {
    let mut values = Values::defaults(&TABLE);

    assert!(values.set_checked(PEDAL, Value::U32(5_000)));
    for (id, value) in [
        (PEDAL, Value::U32(5_001)),
        (PEDAL, Value::I32(1)),
        (ParameterId::new(77), Value::U32(1)),
    ] {
        assert!(!values.set_checked(id, value), "{id:?} {value:?}");
    }
    assert_eq!(values.get(PEDAL), Some(Value::U32(5_000)));
}
