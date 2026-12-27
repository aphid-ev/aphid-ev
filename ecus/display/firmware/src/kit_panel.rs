// The panel initialization sequence is from ST's STM32U5x9J-DK board support package:
// https://github.com/STMicroelectronics/stm32u5x9j-dk-bsp/blob/main/stm32u5x9j_discovery_lcd.c
//
// The following copyright notice and BSD-3-Clause license terms apply to it:
//
// Copyright 2023 STMicroelectronics.
// All rights reserved.
//
// Redistribution and use in source and binary forms, with or without modification,
// are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this
// list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
// this list of conditions and the following disclaimer in the documentation and/or
// other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
// may be used to endorse or promote products derived from this software without
// specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
// WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
// ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
// (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
// LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
// ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
// (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
// SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! The panel of the STM32U5G9J-DK1: ST's module MB1835, 480 by 480 pixels,
//! round, with a Himax HX8379-C controller.
//!
//! Command and parameter names are from the HX8379-C datasheet, V01.

use embassy_stm32::dsihost::panel::DsiPanel;
use embassy_stm32::dsihost::{self, DsiColor, Error};
use embassy_stm32::ltdc::{LtdcConfiguration, PolarityActive, PolarityEdge};
use embassy_time::Timer;

pub struct KitPanel;

impl DsiPanel for KitPanel {
    const ACTIVE_WIDTH: u16 = 480;
    const ACTIVE_HEIGHT: u16 = 480;

    const HSYNC: u16 = 2;
    const HBP: u16 = 1;
    const HFP: u16 = 1;

    const VSYNC: u16 = 1;
    const VBP: u16 = 13;
    const VFP: u16 = 50;

    const HSYNC_POLARITY: PolarityActive = PolarityActive::ActiveHigh;

    const VSYNC_POLARITY: PolarityActive = PolarityActive::ActiveHigh;

    const DATA_ENABLE_POLARITY: PolarityActive = PolarityActive::ActiveHigh;

    const PIXEL_CLOCK_POLARITY: PolarityEdge = PolarityEdge::RisingEdge;

    const NULL_PACKET_SIZE: u16 = 0x0fff;

    const LOOSELY_PACKED: bool = false;

    fn ltdc_config() -> LtdcConfiguration {
        LtdcConfiguration {
            active_width: Self::ACTIVE_WIDTH,
            active_height: Self::ACTIVE_HEIGHT,
            h_back_porch: Self::HBP,
            h_front_porch: Self::HFP,
            v_back_porch: Self::VBP,
            v_front_porch: Self::VFP,
            h_sync: Self::HSYNC,
            v_sync: Self::VSYNC,

            h_sync_polarity: PolarityActive::ActiveLow,
            v_sync_polarity: PolarityActive::ActiveLow,
            data_enable_polarity: PolarityActive::ActiveLow,
            pixel_clock_polarity: Self::PIXEL_CLOCK_POLARITY,
        }
    }

    async fn init<DSI: dsihost::Instance>(
        dsi: &mut dsihost::DsiHost<'_, DSI>,
        _color: DsiColor,
    ) -> Result<(), Error> {
        defmt::debug!("HX8379C init");

        // SETEXTC: Enable the extended commands used below
        dsi.write_cmd(0, 0xB9, &[0xFF, 0x83, 0x79])?;

        // SETPOWER: Supply voltages and charge pumps
        dsi.write_cmd(
            0,
            0xB1,
            &[
                0x44, // Power-off detection on, op-amp current 2.0 uA
                0x1C, // VSPR = 5.0 V
                0x1C, // VSNR = -5.0 V, power on/off delay 5 ms
                0x37, // VSP = 6.45 V, clamp on, internal charge pump
                0x57, // VSN = -6.45 V, VSP pump x2.5
                0x90, // VSN pump x3, clamp on
                0xD0, // VCL = -3.1 V, VDDDN = -2.5 V
                0xE2, // VGH = 13.2 V, from (VSP - VSN) + VSP
                0x58, // VGL = -11.2 V, from VSN - VSP
                0x80, // NVREF on
                0x38, // VGH_REG off
                0x38, // VGL_REG off
                0xF8, // All pump clocks reset with HSYNC
                0x33, // VCL and VGL pump frequency
                0x34, // VGH and VSN pump frequency
                0x42, // VSP and external pump frequency
            ],
        )?;

        // SETDISP: Resolution, porches and line time
        dsi.write_cmd(
            0,
            0xB2,
            &[
                0x80, // Column inversion
                0x14, // 480 lines
                0x0C, // 14 lines from start of VSYNC to end of back porch
                0x30, // 50 lines front porch
                0x20, // Source op-amp current 3 x Iref
                0x50, // 160 clocks per line
                0x11, 0x42, 0x1D, // Not in the datasheet
            ],
        )?;

        // SETCYC: Waveform timing within a line, in units of 4 oscillator clocks
        dsi.write_cmd(
            0,
            0xB4,
            &[
                0x01, 0xAA, // Gate start/end signal: on, off
                0x01, 0xAF, // Gate clock 0: on, off
                0x01, 0xAF, // Gate clock 1: on, off
                0x10, 0xEA, // Source equalization: EQON1, EQON2
                0x1C, 0xEA, // Source output: on, off
            ],
        )?;

        // Not in the datasheet, other Himax controllers call it SETTCON
        dsi.write_cmd(0, 0xC7, &[0x00, 0x00, 0x00, 0xC0])?;

        // SETPANEL: Normal scan direction, RGB order, REV_PANEL set
        dsi.write_cmd(0, 0xCC, &[0x02])?;

        // SETOFFSET: Charge pump reference voltages, VP_REF = 5.0 V, VN_REF = -5.0 V
        dsi.write_cmd(0, 0xD2, &[0x77])?;

        // SETGIP_0: Gate-in-panel (GIP) signal timing, the datasheet only describes the first 29 bytes
        dsi.write_cmd(
            0,
            0xD3,
            &[
                0x00, 0x07, 0x00, 0x00, 0x00, 0x08, 0x08, 0x32, 0x10, 0x01, 0x00, 0x01, 0x03, 0x72,
                0x03, 0x72, 0x00, 0x08, 0x00, 0x08, 0x33, 0x33, 0x05, 0x05, 0x37, 0x05, 0x05, 0x37,
                0x0A, 0x00, 0x00, 0x00, 0x0A, 0x00, 0x01, 0x00, 0x0E,
            ],
        )?;

        // SETGIP_1: GIP pin assignment for forward scan, values not described in the datasheet
        dsi.write_cmd(
            0,
            0xD5,
            &[
                0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x19, 0x19, 0x18, 0x18, 0x18, 0x18,
                0x19, 0x19, 0x01, 0x00, 0x03, 0x02, 0x05, 0x04, 0x07, 0x06, 0x23, 0x22, 0x21, 0x20,
                0x18, 0x18, 0x18, 0x18, 0x00, 0x00,
            ],
        )?;

        // SETGIP_2: GIP pin assignment for backward scan, values not described in the datasheet
        dsi.write_cmd(
            0,
            0xD6,
            &[
                0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x19, 0x19, 0x18, 0x18, 0x19, 0x19,
                0x18, 0x18, 0x06, 0x07, 0x04, 0x05, 0x02, 0x03, 0x00, 0x01, 0x20, 0x21, 0x22, 0x23,
                0x18, 0x18, 0x18, 0x18,
            ],
        )?;

        // SETGAMMA: Gamma curve, 21 bytes for positive polarity followed by 21 for negative
        dsi.write_cmd(
            0,
            0xE0,
            &[
                0x00, 0x16, 0x1B, 0x30, 0x36, 0x3F, 0x24, 0x40, 0x09, 0x0D, 0x0F, 0x18, 0x0E, 0x11,
                0x12, 0x11, 0x14, 0x07, 0x12, 0x13, 0x18, 0x00, 0x17, 0x1C, 0x30, 0x36, 0x3F, 0x24,
                0x40, 0x09, 0x0C, 0x0F, 0x18, 0x0E, 0x11, 0x14, 0x11, 0x12, 0x07, 0x12, 0x14, 0x18,
            ],
        )?;

        // SETVCOM: VCOM = -0.66 V for both forward and backward scan
        dsi.write_cmd(0, 0xB6, &[0x2C, 0x2C, 0x00])?;

        // Digital gamma lookup tables (SETDGCLUT, 0xC1), one bank per color selected with SET_BANK (0xBD)
        // Bank 0: Enable digital gamma (first byte), red table
        dsi.write_cmd(0, 0xBD, &[0x00])?;
        dsi.write_cmd(
            0,
            0xC1,
            &[
                0x01, 0x00, 0x07, 0x0F, 0x16, 0x1F, 0x27, 0x30, 0x38, 0x40, 0x47, 0x4E, 0x56, 0x5D,
                0x65, 0x6D, 0x74, 0x7D, 0x84, 0x8A, 0x90, 0x99, 0xA1, 0xA9, 0xB0, 0xB6, 0xBD, 0xC4,
                0xCD, 0xD4, 0xDD, 0xE5, 0xEC, 0xF3, 0x36, 0x07, 0x1C, 0xC0, 0x1B, 0x01, 0xF1, 0x34,
            ],
        )?;

        // Bank 1: Green table
        dsi.write_cmd(0, 0xBD, &[0x01])?;
        dsi.write_cmd(
            0,
            0xC1,
            &[
                0x00, 0x08, 0x0F, 0x16, 0x1F, 0x28, 0x31, 0x39, 0x41, 0x48, 0x51, 0x59, 0x60, 0x68,
                0x70, 0x78, 0x7F, 0x87, 0x8D, 0x94, 0x9C, 0xA3, 0xAB, 0xB3, 0xB9, 0xC1, 0xC8, 0xD0,
                0xD8, 0xE0, 0xE8, 0xEE, 0xF5, 0x3B, 0x1A, 0xB6, 0xA0, 0x07, 0x45, 0xC5, 0x37, 0x00,
            ],
        )?;

        // Bank 2: Blue table
        dsi.write_cmd(0, 0xBD, &[0x02])?;
        dsi.write_cmd(
            0,
            0xC1,
            &[
                0x00, 0x09, 0x0F, 0x18, 0x21, 0x2A, 0x34, 0x3C, 0x45, 0x4C, 0x56, 0x5E, 0x66, 0x6E,
                0x76, 0x7E, 0x87, 0x8E, 0x95, 0x9D, 0xA6, 0xAF, 0xB7, 0xBD, 0xC5, 0xCE, 0xD5, 0xDF,
                0xE7, 0xEE, 0xF4, 0xFA, 0xFF, 0x0C, 0x31, 0x83, 0x3C, 0x5B, 0x56, 0x1E, 0x5A, 0xFF,
            ],
        )?;

        // Back to bank 0
        dsi.write_cmd(0, 0xBD, &[0x00])?;

        // Exit Sleep Mode
        dsi.write_cmd(0, 0x11, &[])?;
        Timer::after_millis(120).await;

        // Display On
        dsi.write_cmd(0, 0x29, &[])?;
        Timer::after_millis(120).await;

        Ok(())
    }
}
