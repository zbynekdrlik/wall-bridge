//! The structs of the socket calls, as the driver took them on SNV on 23.12.2026 (#47).
use wb_core::preset::Mode;
use wb_topology::sockets::*;

#[test]
fn struct_sizes_and_versions_match_nvapi() {
    assert_eq!(std::mem::size_of::<RawDisplayId>(), 16);
    assert_eq!(std::mem::size_of::<RawEdid>(), 272);
    assert_eq!(std::mem::size_of::<RawTimingInput>(), 32);
    assert_eq!(std::mem::size_of::<RawTiming>(), 96);
    assert_eq!(std::mem::size_of::<RawConnector>(), 44);
    assert_eq!(RawDisplayId::default().version, 0x0003_0010);
    assert_eq!(RawEdid::default().version, 0x0003_0110);
    assert_eq!(RawTimingInput::default().version, 0x0001_0020);
    assert_eq!(RawConnector::default().version, 0x0001_002C);
}

#[test]
fn field_places_match_nvapi() {
    assert_eq!(std::mem::offset_of!(RawDisplayId, display_id), 8);
    assert_eq!(std::mem::offset_of!(RawEdid, size), 260);
    assert_eq!(std::mem::offset_of!(RawEdid, offset), 268);
    assert_eq!(std::mem::offset_of!(RawTiming, v_visible), 12);
    assert_eq!(std::mem::offset_of!(RawTiming, interlaced), 24);
    assert_eq!(std::mem::offset_of!(RawTiming, rate_milli), 40);
    assert_eq!(std::mem::offset_of!(RawConnector, count), 8);
    assert_eq!(std::mem::offset_of!(RawConnector, connector), 12);
}

#[test]
fn a_timing_is_a_mode_unless_it_says_nothing() {
    let wall = RawTiming {
        h_visible: 2560,
        v_visible: 1080,
        rate_milli: 59_978,
        ..Default::default()
    };
    let want = Mode {
        width: 2560,
        height: 1080,
        hz_milli: 59_978,
    };
    assert_eq!(wall.mode(), Some(want));
    // Its lines are those of a half picture.
    let interlaced = RawTiming {
        interlaced: 1,
        ..wall
    };
    assert_eq!(interlaced.mode(), None);
    assert_eq!(RawTiming::default().mode(), None);
    let no_rate = RawTiming {
        rate_milli: 0,
        ..wall
    };
    assert_eq!(no_rate.mode(), None);
}

#[test]
fn a_connector_without_entries_is_unknown() {
    let hdmi = RawConnector {
        count: 1,
        connector: 0x61,
        location: 3,
        ..Default::default()
    };
    assert_eq!(hdmi.place(), Some((0x61, 3)));
    assert_eq!(RawConnector { count: 0, ..hdmi }.place(), None);
}
