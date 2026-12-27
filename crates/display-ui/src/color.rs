//! The pixel format of the frame.

use bytemuck::{Pod, Zeroable};
use core::ops::{Add, AddAssign, Div, Mul};

/// A colour with 5 bits of red, 6 of green and 5 of blue, as the LTDC reads
/// it from memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(transparent)]
pub struct Rgb565(u16);

impl Rgb565 {
    pub const BLACK: Self = Self(0);
    pub const WHITE: Self = Self(0xffff);

    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    pub const fn to_bits(self) -> u16 {
        self.0
    }

    /// This colour over `background`, from invisible at an `alpha` of 0 to
    /// opaque at 255.
    pub(crate) fn over(self, background: Self, alpha: u8) -> Self {
        let alpha = u32::from(alpha);
        let mixed = Channels::from(self) * alpha + Channels::from(background) * (255 - alpha);
        Self::from(mixed / 255)
    }
}

/// The channels of an [`Rgb565`] apart, with room for the sums and weights
/// of blending. A colour has red and blue up to 31 and green up to 63.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Channels {
    red: u32,
    green: u32,
    blue: u32,
}

impl Channels {
    const MAX: Self = Self {
        red: 31,
        green: 63,
        blue: 31,
    };

    pub(crate) const fn rgb(red: u32, green: u32, blue: u32) -> Self {
        Self { red, green, blue }
    }
}

impl From<Rgb565> for Channels {
    fn from(color: Rgb565) -> Self {
        let bits = u32::from(color.0);
        Self {
            red: bits >> 11,
            green: bits >> 5 & Self::MAX.green,
            blue: bits & Self::MAX.blue,
        }
    }
}

/// Stops each channel at its largest value.
impl From<Channels> for Rgb565 {
    fn from(channels: Channels) -> Self {
        let red = channels.red.min(Channels::MAX.red);
        let green = channels.green.min(Channels::MAX.green);
        let blue = channels.blue.min(Channels::MAX.blue);
        Self((red << 11 | green << 5 | blue) as u16)
    }
}

impl Add for Channels {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            red: self.red + other.red,
            green: self.green + other.green,
            blue: self.blue + other.blue,
        }
    }
}

impl AddAssign for Channels {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Mul<u32> for Channels {
    type Output = Self;

    fn mul(self, weight: u32) -> Self {
        Self {
            red: self.red * weight,
            green: self.green * weight,
            blue: self.blue * weight,
        }
    }
}

/// Rounds each channel to the nearest value.
impl Div<u32> for Channels {
    type Output = Self;

    fn div(self, weight: u32) -> Self {
        Self {
            red: (self.red + weight / 2) / weight,
            green: (self.green + weight / 2) / weight,
            blue: (self.blue + weight / 2) / weight,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_survives_its_channels() {
        for bits in 0..=u16::MAX {
            let color = Rgb565::from_bits(bits);

            assert_eq!(Rgb565::from(Channels::from(color)), color);
        }
    }

    #[test]
    fn each_channel_has_its_own_bits() {
        assert_eq!(Channels::from(Rgb565(0xf800)), Channels::rgb(31, 0, 0));
        assert_eq!(Channels::from(Rgb565(0x07e0)), Channels::rgb(0, 63, 0));
        assert_eq!(Channels::from(Rgb565(0x001f)), Channels::rgb(0, 0, 31));
    }

    #[test]
    fn a_channel_stops_at_its_largest_value() {
        let bright = Channels {
            red: 32,
            green: 64,
            blue: 1_000,
        };

        assert_eq!(Rgb565::from(bright), Rgb565(0xffff));
    }

    #[test]
    fn a_colour_covers_as_much_as_its_alpha() {
        let (white, black) = (Rgb565::WHITE, Rgb565::BLACK);

        assert_eq!(white.over(black, 0), black);
        assert_eq!(white.over(black, 255), white);
        assert_eq!(
            Channels::from(white.over(black, 102)),
            Channels::rgb(12, 25, 12)
        );
    }

    #[test]
    fn a_weighed_mean_is_rounded_to_the_nearest() {
        let (black, white) = (Channels::default(), Channels::MAX);
        let mean = (black * 1 + white * 3) / 4;

        // 23.25 and 47.25
        assert_eq!(
            mean,
            Channels {
                red: 23,
                green: 47,
                blue: 23,
            }
        );
        // 15.5 and 31.5
        assert_eq!(
            (black + white) / 2,
            Channels {
                red: 16,
                green: 32,
                blue: 16
            }
        );
    }
}
