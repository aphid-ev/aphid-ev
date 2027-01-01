---
title: CAN bootloader protocol
category: Software
tags: [canbus, software, bootloader]
created: 2026-11-22
---

Every DIY ECU starts in a bootloader that sits in the first 8 KiB of its
flash. The bootloader lets a programming device replace the ECU's
application over CAN, through the [[can-usb]], so a
firmware update does not need a debug probe. This page specifies the
protocol between the bootloader and the programming device.

The protocol is implemented once, in
[`crates/boot-protocol`](https://github.com/aphid-ev/aphid-ev/tree/main/crates/boot-protocol).
The bootloader in `ecus/bootloader` uses it, and so does the programming
device's side in `apps/manager`. The identifiers and error codes below are copied from that crate by
hand, so check the crate when the two disagree.

A bootloader that is already in an ECU can only be replaced with a debug
probe. The protocol is therefore frozen once the first bootloader is in an
ECU. After that new frames may be added, but an existing frame never changes
meaning.

# Bus

The protocol uses classic CAN frames with standard 11-bit identifiers at
500 kbit/s, sampled at 87.5 %. Multi-byte values are big-endian.

# Flash layout {#flash-layout}

| Region | Start | Size on STM32G431 | Size on STM32G491 |
| --- | --- | --- | --- |
| Bootloader | `0x08000000` | 8 KiB | 8 KiB |
| Application | `0x08002000` | 120 KiB | 504 KiB |

**Erase flash** works in pages of 2 KiB on both chips: 64 pages on the
STM32G431 and 256 on the STM32G491. The bootloader takes the first four.

An application must be linked at `0x08002000`. When it starts the
application, the bootloader points the vector table register at the start
of the application region and jumps to the reset vector it finds there. An
image linked at `0x08000000` is still written to the application region,
but its vectors point into the bootloader. The `can-echo` test application
in `ecus/bootloader/can-echo` shows the linker setup.

The bootloader does not reset the clocks before the jump. The application
starts with the system clock at 144 MHz from the 16 MHz crystal and the
FDCAN clock at 48 MHz. The flash wait states and the PWR and SYSCFG clocks
also stay as the bootloader set them.

The peripherals the bootloader used are reset before the jump. FDCAN,
GPIOB and the CRC unit go through their RCC reset and have their clocks
stopped, and SysTick is cleared to its reset values.

# Pins {#pins}

CAN is FDCAN1 on PB8 and PB9 on every board. Each board also needs other pins
driven while it is in the bootloader:

| Build | Pin | Level | Reason |
| --- | --- | --- | --- |
| `vcm-main` | `POWER_HOLD`, PA8 | High | Holds the supply of the VCM on with the key off |
| `vcm-monitor` | `CAN1_STB`, PB7 | Low | Lets the main MCU send on CAN1, which the monitor is updated through |
| `bms` | EN and STB_N of the CAN transceiver, PB6 and PB7 | High | Puts the transceiver in normal mode, so the node can use the bus |

[[VCM electrical#power]], [[VCM electrical#can]] and [[bms#transceiver]] have the
circuits.

- `POWER_HOLD` stays high through the jump, and GPIOA is not reset. The
  application takes the pin over by setting it high and then to an output. If
  the pin is released, a capacitor holds the supply for about 90 ms.
- `CAN1_STB` is released at the jump, with the reset of GPIOB. A pull-up then
  keeps the main MCU off CAN1 until the monitor application drives the pin low.
- The monitor's bootloader never drives SAFE PWR, so the contactors cannot
  close. It also leaves the reset pin of the main MCU alone, because a main MCU
  in reset could not forward an update to the monitor.
- EN and STB_N are released at the jump, with the reset of GPIOB. The
  transceiver pulls them low, which is standby and keeps the supply on. The
  application sets them high again.

## Sleep {#sleep}

A node that stays in the bootloader holds its own supply on, and would drain
the 12 V battery. After 10 minutes without a **Bootloader command** it lets go
of the supply:

| Build | How it lets go | What switches it on again |
| --- | --- | --- |
| `vcm-main` | `POWER_HOLD` low | The key or a charge cable |
| `vcm-monitor` | Nothing, the main MCU holds its supply | The main MCU |
| `bms` | Puts the CAN transceiver to sleep | Traffic on CAN2 |

When the node still has its supply one second later, something else keeps it
on. For the VCM that is the key, and for a BMS a frame on the bus. The node
then takes hold of the supply again and tries once more after another 10
minutes. It does not hear the bus in that second. It never resets for this,
because a reset would start a valid image. A VCM with the key in RUN would then
close the contactors at a time when nobody expects it.

**Reset request** and the probe both wake a sleeping BMS, by calculation for
every node ID. An update therefore starts the same way when the node sleeps.

# Image header {#image-header}

Every application carries a 16-byte header at offset `0x200` in its image,
right after the vector table. The bootloader checks the image against it
before it starts the application. The fields are little-endian.

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| `0x200` | 4 | Magic | `AEVI` in ASCII, `0x49564541` as a word |
| `0x204` | 4 | Length | Bytes from the start of the image to its end, a multiple of 4 |
| `0x208` | 4 | CRC | CRC-32 over the first `length` bytes of the image, without these 4 |
| `0x20c` | 3 | Version | Major, minor and patch |
| `0x20f` | 1 | ECU type | The ECU the image is for, see below |

The ECU type keeps an image off the wrong board. The VCM main MCU and the
BMS are the same chip with the same flash layout, so an image for one of
them passes every other check on the other. The types and the
[[#node-ids|node IDs]] they belong to:

| ECU type | ECU | Node IDs |
| --- | --- | --- |
| 1 | VCM main MCU | 0 |
| 2 | VCM monitor MCU | 4 |
| 3 | BMS | 1 and 2 |
| 4 | Display | 3 |
| `0xff` | Not given | Any |

The [[#tool|programming tool]] refuses an image of another type than the
node, or of a type it does not know. The bootloader ignores the field. A
debug probe can therefore still flash an image into the wrong board.
`can-echo` gives no type.

The CRC is CRC-32/ISO-HDLC, the CRC-32 of zlib. Its check value, the CRC
of the ASCII string `123456789`, is `0xcbf43926`. The bootloader computes
it with the CRC unit of the STM32G4.

The image is valid when the magic matches, the length is at least `0x210`
and fits in the application region, and the CRC matches. Without a valid
image the node stays in the bootloader after every reset, and it refuses
**Start application**.

An update that stops partway leaves part of the image erased, so its CRC
does not match. **Erase flash** removes the header with the first page,
so the image is invalid from the moment an update starts.

The application reserves the header with `boot_protocol::image_header!`,
which takes the ECU type as its argument and the version from the
application's `Cargo.toml`. Its
`memory.x` includes `image_header.x` from `crates/boot-protocol`, which places the
`.image_header` section at `0x200` and fills the
gap after the vector table with `0xff`. `ecus/bootloader/can-echo` shows
the setup. After linking, the image tool `tools/boot-image` fills in the
length and the CRC. It writes the sealed header back into the ELF, for
flashing with a debug probe, and writes the raw image for flashing over
CAN. An image flashed without the tool still holds `0xffffffff` in both
fields, and the bootloader rejects it.

# Node IDs {#node-ids}

Each node has an ID from 0 to 15. The per-node identifiers below add the
node ID to a base, so the frames for node 3 at base `0x7f0` use `0x7f3`.

| Node ID | Role |
| --- | --- |
| 0 | Bus master, the VCM main MCU |
| 1 | Front BMS |
| 2 | Rear BMS |
| 3 | Display |
| 4 | VCM monitor MCU |
| 5 to 14 | Free |
| 15 | Programming device |

Each board has its own build of the bootloader, which sets the ID:

| Build | Node ID |
| --- | --- |
| `vcm-main` | 0 |
| `vcm-monitor` | 4 |
| `bms` | 1 or 2, from PACK ID |

Both packs have the same BMS board, and [[bms#pack-id|PACK ID]] tells them
apart. The bootloader waits 50 ms for PACK ID
to settle before it reads the pin, so its **Wakeup** comes 50 ms later than
from the other boards. If the wire of PACK ID is broken in the front pack,
both boards answer as node 2, and an update goes to both of them.

The programming device never runs a bootloader. Its own catch identifier
`0x7ff` is the wakeup identifier, and its command identifier `0x7ef` is
the response identifier. That overlap is harmless, and a node with a
bootloader must never use ID 15.

# Updating an ECU in the car {#update}

The same procedure works for every ECU:

1. Park the car, take it out of gear and unplug the charge cable.
2. Press the emergency stop. It opens the [[safety#interlock|interlock loop]], so the contactors
   cannot close.
3. Turn the key to RUN. Do not turn it to START.
4. Connect the [[can-usb]] to the [[EV-CAN#service-socket|service socket]] under the dash.
5. Flash the ECU with its [[#node-ids|node ID]]:
   `cargo run -p manager -- flash --node <id> <image>`. To update several ECUs, repeat this step.
   The order does not matter unless the release notes give one. Leave the key in RUN until the last
   one is done.
6. Turn the key off and release the emergency stop. Wait at least 10 s, so that the VCM goes to
   sleep. That clears the faults.
7. Turn the key to RUN and check that no fault is shown.

The VCM latches the fault of an open interlock in step 3, and that of a lost BMS when a BMS is
updated. Both are expected, and both end up in the [[main-firmware#fault-log|fault log]].

If an update stops halfway, run the same command again. The ECU waits in its bootloader.

An ECU that does not answer is [[#rescue|caught at a power-on]] instead.

## Without the emergency stop {#update-without-stop}

An update does not require the emergency stop. Pressing it keeps the contactors open during and after
the update, and lets the same steps work for every ECU. Without it, the key position depends on
the ECU:

| ECU | Key | What happens |
| --- | --- | --- |
| VCM main MCU | RUN | The VCM opens the contactors before it resets. After the update it closes them again by itself. |
| VCM monitor MCU | RUN | The VCM opens the contactors and forwards the update to CAN1 in its [[main-firmware#service-mode|service mode]]. The contactors stay open until the key has been off. |
| BMS | Off | With the key in RUN the contactors are closed, and the BMS refuses the request. With the key off it sleeps, and the request wakes it. |
| Display | RUN, with the car standing still | The contactors stay closed. |

The VCM sleeps with the key off and does not wake on CAN2, so neither of its MCUs can be updated
then. In Ready, after START, the VCM refuses the request.

The monitor is on CAN1, which is not on the service socket. Its update still goes through the
socket: the VCM main MCU forwards the reset request and the frames of the bootloader for node 4.
Nobody has to connect to CAN1.

## Rescuing a node {#rescue}

The application of a node can ignore the reset request, for example because of a bug. The monitor can
also have taken the main MCU off CAN1 after a [[Monitor firmware#faults|fault]]. The bootloader
still starts first after every power-on, and it can be caught there:

1. Stop the manager and turn the key off. Wait at least 20 s, so that the ECU goes to sleep.
2. Run the same command again, with the key still off. A BMS or the display is woken by its first
   frames, and the update starts.
3. For one of the MCUs of the VCM, turn the key to RUN within 60 s, before the manager gives up.

The manager has to be stopped first because most ECUs stay on while it sends. Its frames on CAN2
keep a BMS and the display awake, and the VCM holds its supply while it forwards an update to the
monitor. Only the main MCU of the VCM can also be switched off and on while the manager keeps trying.

An application that does not go to sleep either needs its 12 V supply removed for a few seconds.
An application that hangs needs none of this, because the [[#watchdog|watchdog]] resets it. Only a fault
in the bootloader itself needs a debug probe.

# Programming sequence

1. The programming device asks the application to
   [[#reset-request|reset]].
2. The node checks its image and sends **Wakeup** with the result. With a
   valid image it then [[#power-on|waits]] before it starts the application.
   Without one it stays in the bootloader and takes commands at once.
3. The programming device sends **Catch bootloader** inside that wait, and
   the node stays in the bootloader.
4. The programming device sends **Erase flash** and waits for the
   **Command response**.
5. For each block, the programming device sends **Program block**, then
   the **Block data** frames that cover the block, then waits for the
   **Command response**.
   The image is sealed before it is sent, so the block that holds the
   header is a block like any other, and the blocks may go in any order.
6. The programming device sends **Start application**. The node checks
   the image again and starts it, or answers with error 8.

## Resetting the application {#reset-request}

An application ignores the frames of the bootloader. To start an update without
a reset by hand, the programming device sends **Reset request** to the
application, which resets into its bootloader. The request goes out together
with the [[#probe|probe]] every 100 ms until the node answers. The bootloader
ignores it.

`can-echo` and the applications of both VCM MCUs answer the request today. The
other applications will. Each ECU refuses it when a reset would be unsafe:

| ECU | Refuses the request |
| --- | --- |
| VCM main MCU | In the Ready, Drive and Charge states |
| VCM monitor MCU | While it has safe power on, see [[Monitor firmware#reset]] |
| BMS | While any of its contactors is closed |
| Display | While the car moves |

A refused request gets no answer and has no effect later. The programming
device cannot tell it from a node that is not there. To update an ECU, take
the car out of the [[vcm#operating-states|Ready state]] first, with the
contactors open.

In the Off and On states the VCM main MCU accepts the request, but it shuts the
car down before it resets:

1. It opens the contactors with the controlled
   [[contactors#opening|opening sequence]], which also releases safe power.
2. It waits until the inverter has discharged the DC link, for at most 10 s, as
   [[main-firmware#outputs|after the key is turned off]]. The inverter needs the
   EV relay for this.
3. It switches the EV relay off and keeps its own supply on.
4. It resets.

From the moment it accepts the request, it ignores the key, START and the gear
lever. A step that fails gives the same fault as in any other open, and the
shutdown goes on.

In the Fault state it accepts the request too, and skips step 2. It then waits
for no message from the monitor or a BMS. A monitor with another
[[firmware#version|link version]] is a fault, and the update that repairs it
must still be possible. If the contactors are still closed, a controlled open
finishes first, which takes at most 1.1 s.

A reset releases every output of the VCM at once. Without the shutdown the
EV relay would drop out under load and pull in again when the application
starts, and the inverter and the OBC/DC-DC would see their 12 V feed come
and go. After the update the application starts as after any wake. With the
key still in RUN it closes the contactors again, unless the monitor is in its
[[Monitor firmware#states|Fault]] state. That takes a key cycle.

## Wait before the start {#power-on}

With a valid image, the bootloader waits for **Catch bootloader** before it starts
the application:

| ECU | After a power-on | After any other reset |
| --- | --- | --- |
| VCM main MCU, BMS, display | 50 ms | 500 ms |
| VCM monitor MCU | 500 ms | 500 ms |

- The wait after a power-on is short because others wait for the ECU. A BMS that
  wakes from sleep starts from a power-on, and the VCM gives it
  [[contactors#waking|500 ms]] to report.
- The monitor is reached through the main MCU, which first has to pass its own
  wait, start its application and open the gateway. It keeps the long wait, and
  the main MCU gives it [[firmware#sequence|1 s]] to report.
- Any other reset is one by software, a watchdog or the reset pin. A supply that
  dips below the brown-out level counts as a power-on.

The bootloader takes the cause from the reset flags of the MCU, and clears them so
that the next reset is not taken for a power-on. An application can therefore
not read why it was started.

## Watchdog {#watchdog}

The bootloader starts the independent watchdog of the MCU as the last step
before the jump. An application that hangs is reset by the watchdog, and the
bootloader then waits 500 ms for a catch. An image that hangs can therefore
always be replaced over CAN.

The watchdog cannot be stopped once it runs, so every application has to feed
it:

- The application must feed it within 480 ms of the jump. The bootloader leaves
  the watchdog at its reset values, a prescaler of 4 and a reload of `0xfff`.
  They give 512 ms at 32 kHz. The LSI oscillator runs at 29.5 to 34 kHz over the
  whole temperature range, which gives 482 to 555 ms.
- After that the application may set a shorter time. The
  [[firmware#binary|step loop]] that the ECUs share sets 100 ms and feeds the
  watchdog every 10 ms. `can-echo` sets 500 ms.

The VCM needs only a small part of the 480 ms. Its main MCU has the most to do
before its first step: it starts the peripherals and loads the parameters, the
odometer and the fault log. Reading all 32 KiB of the FRAM at 18 MHz would take
about 15 ms.

The bootloader never runs the watchdog while it waits, erases or writes. A reset
stops the watchdog, also one that the application asks for.

## Finding the node {#probe}

The programming device does not know when the node resets, and a node
left in the bootloader by an interrupted update sends no wakeup frame. To
find the node in both cases, the programming device sends a probe every
100 ms: an **Erase flash** with the wrong key. A node in the bootloader
refuses it with error 5 and erases nothing. A node that still waits for a catch
or runs its application ignores it.

The programming device also sends **Catch bootloader** every 10 ms from the start.
It does not wait for a **Wakeup**, which the node sends only once per reset and
which can get lost. Several of the frames fit in the 50 ms that a node waits
after a power-on. The next probe after the catch gets error
5, and the node is ready for **Erase flash**. Running an interrupted update again
therefore finds the node in its bootloader and starts over.

After the first error 5 the programming device waits until no response has come
for 100 ms. When the node is the only other one on the bus, nobody acknowledges
the frames before it starts, and the [[can-usb]] holds them. The node
then gets several probes at once and answers each of them.

## Programming tool {#tool}

The manager's command line flashes a sealed image into a node through
the [[can-usb]]:

```sh
cargo run -p manager -- flash --node 4 can-echo.bin
```

It checks the image and its [[#image-header|ECU type]] before it sends
anything. An image without a type is accepted for any node, and the tool
says so in its output. It then asks the application to
[[#reset-request|reset]] and waits up to 60 seconds for the node. After
15 seconds without an answer it says how to [[#rescue|rescue the node]] and
keeps trying. It skips blocks that are all `0xff`. For `can-echo`,
`just bootloader flash-echo-can` builds, seals and flashes it in one step.
It is built for the STM32G431 and goes to node 4, unless another ID is given
after the command.

# Frames

| Identifier | Frame | Sent by | DLC |
| --- | --- | --- | --- |
| `0x7ff` | Wakeup | Node | 5 |
| `0x7f0` + node | Catch bootloader | Programming device | 0 |
| `0x7ef` | Command response | Node | 0 or 1 |
| `0x7e0` + node | Bootloader command | Programming device | 0, 4 or 8 |
| `0x7d0` + node | Block data | Programming device | 2 to 8 |
| `0x7b0` + node | Reset request | Programming device | 4 |

`0x7cf` and `0x7ce` are not bootloader frames. They are
kept free for bus tests such as `can-usb ping` against `can-echo` (see
[[can-usb]]). `can-echo` answers a frame on `0x7cf` on `0x7ce` with the
same data, and sends every other frame back unchanged.

## `0x7ff` wakeup

The node sends this frame once when it starts, before the
[[#power-on|wait]] for **Catch bootloader**.

| Byte 0 | Byte 1 | Byte 2 | Byte 3 | Byte 4 |
| --- | --- | --- | --- | --- |
| `node_id` | Version major | Version minor | Version patch | Image status |

The version comes from the image header. It reads 0.0.0 when the image is
not valid. The image status says why:

| Status | Name | Meaning |
| --- | --- | --- |
| 0 | Valid | The image passed the check, and the node starts it after the wait |
| 1 | Missing | No header magic. The region is erased, or the image was built without a header |
| 2 | Length | The length is not sealed, is shorter than `0x210`, does not fit in the region or is not a multiple of 4 |
| 3 | Checksum | The image does not match its CRC or has a flash word that cannot be read, usually after an interrupted update |

## `0x7f0 + node` catch bootloader

An empty frame. A node that receives it during the [[#power-on|wait]] stays in
the bootloader and waits for commands. A catch frame with a payload is
ignored.

## `0x7ef` command response

The node answers every bootloader command addressed to it with one
response, including the commands it refuses, with two exceptions:

- **Start application** gets no response when the image is valid, because
  the node starts the application at once. It gets error 8 when the image
  is not valid.
- A command frame with a DLC other than 0, 4 or 8 is ignored.

**Catch bootloader** and **Block data** are not commands and get no
response of their own. The response to **Program block** comes after its
block data, unless the node refuses the block as soon as the command
arrives.

The identifier carries no node ID, because `0x7ef` plus a node ID would
collide with the catch frames at `0x7f0`.

A node drops a response or wakeup frame that it cannot queue within
100 ms. That happens when no other node acknowledges its frames, or when
higher-priority traffic fills the bus for that long. A programming device
that gets no response within its own timeout starts the update again from
**Erase flash**. Sending **Program block** again is not enough, because
flash that the lost block already wrote cannot be written twice without
an erase.

The frame carries one status byte. 0 means the command succeeded. Any other
value is an error code:

| Status | Name | Meaning |
| --- | --- | --- |
| 0 | Success | The node carried out the command |
| 1 | Overflow | Block data ran past the length in **Program block**, or the block is empty, longer than 1792 bytes or does not fit in the application region |
| 2 | Checksum | The assembled block did not match the CRC in **Program block** |
| 3 | Header | The node could not build a response frame |
| 4 | FdCan | The CAN peripheral rejected a transmission |
| 5 | InvalidKey | **Erase flash** carried the wrong key |
| 6 | Alignment | The block offset is not a multiple of 8 |
| 7 | Program | The flash peripheral reported an erase or programming failure |
| 8 | InvalidImage | **Start application** found no valid image |
| 9 | Timeout | No block data arrived for 500 ms while the node collected a block |

## `0x7e0 + node` bootloader command

The DLC tells the commands apart. A command frame with any other DLC is
ignored and gets no response.

### Start application

`dlc = 0`. The node checks the image again. With a valid image it starts
the application and sends no response. Otherwise it answers with error 8
and stays in the bootloader.

### Erase flash

`dlc = 4`.

| Bytes 0 to 3 |
| --- |
| `key: u32` |

The node erases every page of the application region, then responds. A
key other than `0x12345678` gets error 5 and erases nothing.

### Program block

`dlc = 8`.

| Bytes 0 to 3 | Bytes 4 and 5 | Bytes 6 and 7 |
| --- | --- | --- |
| `offset: u32` | `len: u16` | `crc16: u16` |

`offset` counts from the start of the application region. It must be a
multiple of 8, the programming granularity of the flash.

`len` is the number of bytes in the block, from 1 to 1792. That is at most
256 sub-blocks of 7 bytes. The node uses `len` to tell when the block is
complete.

The node checks the block against the application region as soon as this
frame arrives. An offset that is not a multiple of 8 gets error 6. A
block that is empty, longer than 1792 bytes or runs past the end of the
region gets error 1. A refused block writes nothing, and the node ignores
the block data that follows it.

`crc16` is CRC-16/IBM-SDLC over the `len` bytes of the block. Its check
value, the CRC of the ASCII string `123456789`, is `0x906e`. The node
checks it before it writes anything to flash.

When `len` is not a multiple of 8, the node pads the last double word with
`0xff`, which matches erased flash.

While the node collects a block it ignores every frame except block data
for itself, until a sub-block reaches `len`. If no block data for the node
arrives for 500 ms, the node drops the block, writes nothing, answers
with error 9 and waits for commands again. The 500 ms count from the last
sub-block, so a long block that arrives without gaps never times out.

## `0x7d0 + node` block data

`dlc = 1 + N` for a frame that carries N bytes, with N from 1 to 7.

| Byte 0 | Bytes 1 to N |
| --- | --- |
| `index` | Data |

The frame carries bytes `index * 7` up to `index * 7 + N` of the block.
The node places each sub-block by its index, not by the order it arrives
in.

The node treats the block as complete when a sub-block ends exactly at
`len`. Send the sub-blocks in order. If the final one arrives early, the
block is closed with holes in it, and the CRC check rejects it.

## `0x7b0 + node` reset request

`dlc = 4`.

| Bytes 0 to 3 |
| --- |
| `BOOT` in ASCII |

For the application of the node, which resets unless that is unsafe, see
[[#reset-request]]. A frame with other data is ignored. The key keeps a stray
frame from resetting an ECU. `can-echo` runs on any node and does not know its
ID, so it resets on a request for any node.

# Current limitations {#limitations}

- The display does not run behind a bootloader yet. Its firmware links at
  `0x08000000` and is flashed with a debug probe.
