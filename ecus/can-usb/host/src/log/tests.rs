use super::*;
use crate::fake::FakeDevice;
use can_usb_protocol::{BusError, BusState, Config, Packer};
use std::future::{pending, ready};
use std::io;
use std::task::{Context, Poll, Waker};

fn logged(time_us: u64, frame: Frame) -> LoggedFrame {
    LoggedFrame { time_us, frame }
}

fn frame(timestamp_us: u32, id: u16, data: &[u8]) -> BusEvent {
    BusEvent::Frame {
        timestamp_us,
        frame: Frame::new(id, data).unwrap(),
    }
}

fn send(fake: &FakeDevice, events: &[BusEvent]) {
    for event in events {
        let mut packer = Packer::new();
        packer.push(event).unwrap();
        fake.send_packet(packer.as_bytes().to_vec());
    }
}

fn open(fake: &FakeDevice) -> UsbCanDevice<FakeDevice> {
    UsbCanDevice::open_transport(fake.clone(), Config::DEFAULT).unwrap()
}

/// Polls `future` once. The fake answers at once, so a recording only waits
/// when nothing more has arrived and it has not been stopped.
fn poll<F: Future>(future: F) -> Poll<F::Output> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn a_frame_has_the_line_of_candump() {
    let data = [0xff, 0xed, 0x29, 0x79, 0x00, 0x00, 0x0a, 0xca];
    for (logged, line) in [
        (
            logged(12_345_678, Frame::new(0x131u16, &data).unwrap()),
            "(0000000012.345678) can0 131#FFED297900000ACA",
        ),
        (
            logged(5, Frame::new(0x7u16, &[]).unwrap()),
            "(0000000000.000005) can0 007#",
        ),
        (
            logged(
                1_436_509_052_249_713,
                Frame::new(0x1abcu32, &[0x2a]).unwrap(),
            ),
            "(1436509052.249713) can0 00001ABC#2A",
        ),
    ] {
        assert_eq!(logged.to_string(), line);
        assert_eq!(line.parse(), Ok(logged));
    }
}

#[test]
fn takes_another_bus_name_and_words_after_the_frame() {
    assert_eq!(
        "(0.000001) vcan1 123#aB R".parse(),
        Ok(logged(1, Frame::new(0x123u16, &[0xab]).unwrap()))
    );
}

#[test]
fn a_bad_line_says_what_is_wrong() {
    for (line, error) in [
        ("(12.345) can0 123#00", LineError::Time),
        ("(+1.000000) can0 123#00", LineError::Time),
        ("(1.+00000) can0 123#00", LineError::Time),
        ("(99999999999999999999.000000) can0 123#00", LineError::Time),
        ("(1.000000) can0", LineError::Frame),
        ("(1.000000) can0 123", LineError::Frame),
        ("(1.000000) can0 800#00", LineError::Id),
        ("(1.000000) can0 20000000#00", LineError::Id),
        ("(1.000000) can0 1234#00", LineError::Id),
        ("(1.000000) can0 +12#00", LineError::Id),
        ("(1.000000) can0 #00", LineError::Id),
        ("(1.000000) can0 123#0", LineError::Data),
        ("(1.000000) can0 123#+1", LineError::Data),
        ("(1.000000) can0 123#R", LineError::Data),
        ("(1.000000) can0 123##100", LineError::Data),
        ("(1.000000) can0 123#001122334455667788", LineError::Data),
        ("(1.000000) can0 123#åä", LineError::Data),
    ] {
        assert_eq!(line.parse::<LoggedFrame>(), Err(error), "{line}");
    }
}

#[test]
fn a_recording_reads_back_as_it_was_received() {
    let fake = FakeDevice::new();
    let mut device = open(&fake);
    // The timestamp wraps between the first and the second frame.
    send(
        &fake,
        &[
            frame(u32::MAX - 99, 0x131, &[1, 2, 3]),
            BusEvent::Overrun {
                timestamp_us: u32::MAX,
                lost: 4,
            },
            BusEvent::BusError {
                timestamp_us: 10,
                error: BusError::Crc,
            },
            BusEvent::BusState {
                timestamp_us: 20,
                state: BusState::ErrorPassive,
                tec: 0,
                rec: 128,
            },
            frame(900, 0x100, &[]),
        ],
    );

    let mut log = Vec::new();
    let mut writer = LogWriter::new(&mut log);
    assert!(matches!(
        poll(writer.record(&mut device, ready(()))),
        Poll::Ready(Ok(()))
    ));
    assert_eq!((writer.frames, writer.lost, writer.bus_errors), (2, 4, 1));

    let text = String::from_utf8(log.clone()).unwrap();
    assert!(text.contains("# (0000004294.967295) Overrun(4 lost)\n"));
    assert_eq!(text.lines().count(), 5);

    let frames: Vec<_> = LogReader::new(log.as_slice())
        .map(|frame| frame.unwrap())
        .collect();
    let start = u64::from(u32::MAX) - 99;
    assert_eq!(
        frames,
        [
            logged(start, Frame::new(0x131u16, &[1, 2, 3]).unwrap()),
            logged(start + 1000, Frame::new(0x100u16, &[]).unwrap()),
        ]
    );
}

#[test]
fn records_until_it_is_stopped() {
    let fake = FakeDevice::new();
    let mut device = open(&fake);
    send(&fake, &[frame(1, 0x100, &[])]);

    let mut writer = LogWriter::new(Vec::new());
    assert!(poll(writer.record(&mut device, pending::<()>())).is_pending());
    assert_eq!(writer.frames, 1);
}

#[test]
fn a_corrupt_packet_does_not_end_the_recording() {
    let fake = FakeDevice::new();
    let mut device = open(&fake);
    fake.send_packet(vec![0xff; 5]);
    send(&fake, &[frame(1, 0x100, &[])]);

    let mut log = Vec::new();
    let mut writer = LogWriter::new(&mut log);
    assert!(matches!(
        poll(writer.record(&mut device, ready(()))),
        Poll::Ready(Ok(()))
    ));
    assert_eq!((writer.frames, writer.corrupt_packets), (1, 1));

    assert!(log.starts_with(b"# Corrupt packet: "));
    assert_eq!(LogReader::new(log.as_slice()).count(), 1);
}

/// Counts what reached the file, as opposed to a buffer in front of it.
#[test]
fn the_log_is_whole_after_the_interface_is_unplugged() {
    let fake = FakeDevice::new();
    let mut device = open(&fake);
    send(&fake, &[frame(1, 0x100, &[7])]);

    let mut file = Vec::new();
    let mut writer = LogWriter::new(io::BufWriter::new(&mut file));
    let mut recording = Box::pin(writer.record(&mut device, pending::<()>()));
    let mut context = Context::from_waker(Waker::noop());
    assert!(recording.as_mut().poll(&mut context).is_pending());
    fake.disconnect();
    assert!(matches!(
        recording.as_mut().poll(&mut context),
        Poll::Ready(Err(Error::Disconnected))
    ));
    drop(recording);

    // Not dropped, so nothing but `record` can have flushed the buffer.
    std::mem::forget(writer);
    assert_eq!(file, b"(0000000000.000001) can0 100#07\n");
}

#[test]
fn a_bad_line_does_not_hide_the_ones_after_it() {
    let text = "# made by hand\n\n(1.000000) can0 xyz#00\n(2.000000) can0 100#00\n";
    let mut reader = LogReader::new(text.as_bytes());

    assert!(matches!(
        reader.next(),
        Some(Err(ReadLogError::Line {
            line: 3,
            error: LineError::Id
        }))
    ));
    assert_eq!(reader.next().unwrap().unwrap().time_us, 2_000_000);
    assert!(reader.next().is_none());
}
