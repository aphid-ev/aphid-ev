//! The FM25V02A, an FRAM of 32 KB on SPI that keeps the parameters of an ECU.
//! The `parameters` wiki page says why it was chosen. The commands are from the
//! datasheet, Infineon 001-90865 Rev. G.
//!
//! A write is done when the call returns, and a byte can be written on its own.

use embedded_hal::spi::{Operation, SpiDevice};
use embedded_storage::{ReadStorage, Storage};

/// The size of the memory in bytes.
pub const CAPACITY: u32 = 32_768;

/// The answer to [`READ_ID`], from table 6 of the datasheet.
const ID: [u8; 9] = [0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0xc2, 0x22, 0x08];

const WRITE_ENABLE: u8 = 0x06;
const WRITE: u8 = 0x02;
const READ: u8 = 0x03;
const READ_ID: u8 = 0x9f;

/// Why the memory could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error<E> {
    Spi(E),
    /// No FM25V02A answers. A chip that is not connected reads as only zeros or
    /// only ones, which without this check would look like a blank memory.
    NotFound,
    /// The bytes are not all within [`CAPACITY`]. The chip itself would go on
    /// from address 0.
    OutOfRange,
}

impl<E> From<E> for Error<E> {
    fn from(error: E) -> Self {
        Self::Spi(error)
    }
}

/// The chip on its SPI bus, in mode 0 or 3 and at up to 40 MHz. It needs 250 µs
/// from the time it gets its supply.
#[derive(Debug)]
pub struct Fram<SPI> {
    spi: SPI,
}

impl<SPI: SpiDevice> Fram<SPI> {
    pub const fn new(spi: SPI) -> Self {
        Self { spi }
    }

    /// Finds the chip, and gives the bytes of `command` at `offset`.
    fn start(
        &mut self,
        command: u8,
        offset: u32,
        len: usize,
    ) -> Result<[u8; 3], Error<SPI::Error>> {
        let end = u32::try_from(len)
            .ok()
            .and_then(|len| offset.checked_add(len));
        if end.is_none_or(|end| end > CAPACITY) {
            return Err(Error::OutOfRange);
        }

        let mut id = [0; ID.len()];
        self.spi
            .transaction(&mut [Operation::Write(&[READ_ID]), Operation::Read(&mut id)])?;
        if id != ID {
            return Err(Error::NotFound);
        }

        let [_, _, high, low] = offset.to_be_bytes();
        Ok([command, high, low])
    }
}

impl<SPI: SpiDevice> ReadStorage for Fram<SPI> {
    type Error = Error<SPI::Error>;

    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        let command = self.start(READ, offset, bytes.len())?;
        self.spi
            .transaction(&mut [Operation::Write(&command), Operation::Read(bytes)])?;
        Ok(())
    }

    fn capacity(&self) -> usize {
        CAPACITY as usize
    }
}

impl<SPI: SpiDevice> Storage for Fram<SPI> {
    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        let command = self.start(WRITE, offset, bytes.len())?;
        // The chip takes the write only right after this, as a command of its
        // own.
        self.spi.write(&[WRITE_ENABLE])?;
        self.spi
            .transaction(&mut [Operation::Write(&command), Operation::Write(bytes)])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal::spi::{ErrorKind, ErrorType};

    /// The chip as the datasheet describes it.
    struct Chip {
        memory: Vec<u8>,
        id: [u8; 9],
        write_enabled: bool,
        /// The bus gives an error.
        fails: bool,
    }

    impl Chip {
        fn new() -> Self {
            Self {
                memory: vec![0; CAPACITY as usize],
                id: ID,
                write_enabled: false,
                fails: false,
            }
        }

        /// Answers what the master has sent with `len` bytes, and takes a
        /// write.
        fn run(&mut self, sent: &[u8], len: usize) -> Vec<u8> {
            let address = |high: u8, low: u8| usize::from(u16::from_be_bytes([high, low]));
            match *sent {
                [0x06] => {
                    self.write_enabled = true;
                    Vec::new()
                }
                [0x9f] => self.id[..len].to_vec(),
                [0x03, high, low] => {
                    let start = address(high, low);
                    self.memory[start..start + len].to_vec()
                }
                [0x02, high, low, ref bytes @ ..] => {
                    if self.write_enabled {
                        let start = address(high, low);
                        self.memory[start..start + bytes.len()].copy_from_slice(bytes);
                    }
                    self.write_enabled = false;
                    Vec::new()
                }
                _ => panic!("{sent:02x?}"),
            }
        }
    }

    impl ErrorType for Chip {
        type Error = ErrorKind;
    }

    impl SpiDevice for Chip {
        fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), ErrorKind> {
            if self.fails {
                return Err(ErrorKind::Other);
            }
            let mut sent = Vec::new();
            for operation in operations.iter() {
                if let Operation::Write(bytes) = operation {
                    sent.extend_from_slice(bytes);
                }
            }
            let answer = match operations.last_mut() {
                Some(Operation::Read(bytes)) => bytes,
                _ => &mut [][..],
            };
            let bytes = self.run(&sent, answer.len());
            answer.copy_from_slice(&bytes);
            Ok(())
        }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let mut fram = Fram::new(Chip::new());

        fram.write(0x1234, &[1, 2, 3]).unwrap();
        fram.write(0x1236, &[4]).unwrap();

        let mut bytes = [0xff; 5];
        fram.read(0x1233, &mut bytes).unwrap();
        assert_eq!(bytes, [0, 1, 2, 4, 0]);
        assert_eq!(fram.spi.memory[0x1234..0x1237], [1, 2, 4]);
    }

    #[test]
    fn a_chip_that_does_not_answer_is_an_error() {
        for id in [[0x00; 9], [0xff; 9]] {
            let mut fram = Fram::new(Chip { id, ..Chip::new() });

            assert_eq!(fram.read(0, &mut [0; 4]), Err(Error::NotFound));
            assert_eq!(fram.write(0, &[1; 4]), Err(Error::NotFound));
            assert_eq!(fram.spi.memory[..4], [0; 4]);
        }
    }

    #[test]
    fn an_error_on_the_bus_is_returned() {
        let mut fram = Fram::new(Chip {
            fails: true,
            ..Chip::new()
        });
        let error = Err(Error::Spi(ErrorKind::Other));

        assert_eq!(fram.read(0, &mut [0; 4]), error);
        assert_eq!(fram.write(0, &[1; 4]), error);
    }

    #[test]
    fn the_last_byte_is_the_end() {
        let mut fram = Fram::new(Chip::new());

        assert_eq!(fram.write(CAPACITY - 2, &[1, 2]), Ok(()));
        assert_eq!(fram.read(CAPACITY - 2, &mut [0; 2]), Ok(()));
        for (offset, len) in [(CAPACITY - 1, 2), (CAPACITY, 1), (u32::MAX, 2)] {
            let mut bytes = vec![0; len];
            assert_eq!(fram.read(offset, &mut bytes), Err(Error::OutOfRange));
            assert_eq!(fram.write(offset, &bytes), Err(Error::OutOfRange));
        }
    }
}
