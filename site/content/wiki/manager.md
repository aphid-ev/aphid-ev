---
title: Manager
category: Software
tags: [software, canbus]
created: 2027-01-01
---

The manager is the program on the computer that talks to the ECUs of the car over
[[Aphid-CAN]], through the [[can-usb]]. It has a command line that finds the ECUs, reads and
changes their [[parameters]] and [[bootloader#update|updates their firmware]]. It also has a window, which
connects, lists the ECUs, updates their firmware, changes their parameters and shows every message on the bus. The
pages for driving, batteries and faults are not built yet. This page describes their design.

# Command line {#command-line}

| Command | What it does |
| --- | --- |
| `scan` | Shows each ECU with its version, or that it is in its bootloader or does not answer. It says what the manager can do with that version |
| `bus` | Listens for 3 s and shows every message on the bus, see [[#bus-list]] |
| `parameters list` | Shows the parameters of an ECU with their values, limits and defaults |
| `parameters read` | Shows one parameter |
| `parameters write` | Changes a value. The ECU uses it at once and loses it at the next reset |
| `parameters measure` | Sets a parameter to what the ECU measures at that moment, such as the two positions of the pedal |
| `parameters defaults` | Puts every default in use, also in place of what was measured. They are not saved |
| `parameters save` | Makes the ECU keep the values that it uses now |
| `parameters backup` | Writes every parameter of an ECU to a file |
| `parameters restore` | Writes the values in such a file back |
| `update` | Updates every ECU that is older than the firmware inside the manager |
| `flash` | Updates the firmware of one ECU from an image file, or from the firmware inside the manager |
| `firmware` | Lists the firmware inside the manager, with the version, size and CRC of each image |

`scan` follows the rules for [[parameters#versions|app and firmware of different versions]]. `flash` has
[[bootloader#tool|a section of its own]].

A parameter is given by its ID, and a value is a whole number in the unit of the
[[parameters#table|table]]. For a unit of 0.01 %, 500 stands for 5 %. The VCM is the only ECU with
parameters so far.

## Parameters in a file {#backup}

A replaced board or a damaged memory loses its calibration. `parameters backup` therefore writes every
parameter of an ECU to a text file, with its ID, name, value and unit. The file also has the ECU, the date, the
firmware version and the fingerprint of the [[parameters#table|table]]. An existing file is never replaced.

`parameters restore` compares the file with the ECU, shows the differences and asks before it writes them.

- It goes by the ID. The file can be from an older or a newer table.
- The ECU uses the values at once. It only keeps them with `--save`.
- When the ECU refuses a value, the command goes on with the others, says which were refused and saves nothing.
- A live parameter, such as the odometer, is only written when `--live` names it.
- A value that the ECU measures, such as the two positions of the pedal, has to be measured again with
  `parameters measure`.
- A file from another type of ECU is refused, and so is one from the simulated car for a real ECU. A file from
  the other BMS needs its own confirmation, `--other-board`, because the calibration belongs to one board.

## Update of the car {#car-update}

`update` compares every ECU with the [[#firmware|firmware inside the manager]]. It shows both versions and asks
before it changes anything. The steps to do at the car are in [[bootloader#update|updating an ECU in the car]].

An ECU gets new firmware when its version is older or when it waits in its bootloader. `--node` chooses single
ECUs.

1. The parameters of each ECU that will be updated are saved to a [[#backup|file]], in the current directory or the
   one from `--backup`. An ECU in its bootloader cannot tell its parameters. The command then says so. The update does
   not change them in the ECU.
2. The VCM supervisor is updated first, because its frames go through the VCM main MCU. Then come the main MCU,
   the front BMS, the rear BMS and the display. Without an application in the main MCU, the supervisor
   cannot be reached, and the main MCU goes first.
3. After each update the command reads the version back. It lists the parameters that are new and have their default.

The command stops at the first failure and says which ECUs are up to date and which are not. Run it again to go on with the
rest.

- The main MCU tells the version of the supervisor. When it does not know the version, the supervisor is updated.
- A newer ECU, or a development build with the same version, is only changed when `--node` names it.
- An older image needs its own confirmation, `--older`, which `--yes` does not give. A parameter that only the newer
  firmware has is lost the next time that the parameters are saved.

## Messages on the bus {#bus-list}

`bus` has one row for each identifier, with the last bytes, the number of frames, the rate and the time since the last
frame. It sends nothing, so it does not wake an ECU.

- A message of [[Aphid-CAN]] has its name, its sender and its values with units. They are the ones under
  [[Aphid-CAN#layouts]].
- A frame of the [[parameters#protocol|parameter protocol]] or the [[bootloader#frames|bootloader]] has the node and the
  command.
- A frame with a wrong checksum, or with the same alive counter as the one before it, is counted and marked.
- Another identifier only has its bytes. The messages of [[EV-CAN]] are not decoded.
- A message that an ECU sends all the time has stopped when none has come for 2 s.

The list has what the interface receives, without the frames that the manager sends itself.

`--seconds` sets how long to listen. `--record` also writes everything to a new file, in the
[[can-usb#recording|format]] of `can-usb log`. `--replay` reads such a file in place of the car, as fast as possible. The
rates and times are then those of the recording.

## Rules for every command {#rules}

`just manager cli --help` lists the commands. They are made for the user, for scripts and for agents, so
they all work the same way:

- A command that changes an ECU first says what it will change, and asks. `--yes` answers the question in
  a script. Without `--yes` and without a terminal the command changes nothing.
- `--json` prints the result as one JSON document on stdout. Progress and questions always go to stderr.
- `--simulate` runs the command on the [[#simulation|simulated car]], and the output says so.

| Exit code | `kind` in the JSON | Meaning |
| --- | --- | --- |
| 0 | | The command succeeded |
| 1 | `failed` | It failed, for example because the image is for another ECU |
| 2 | `wrong_arguments` | The arguments are wrong |
| 3 | `not_connected` | There is no interface, another program uses it, or the ECU does not answer |
| 4 | `not_confirmed` | Nobody confirmed the change, and nothing was changed |

The document has `simulated`, and either `result` or `error`:

```json
{
  "simulated": true,
  "error": {
    "kind": "not_confirmed",
    "message": "nothing was changed, because there is no terminal to ask on. Pass --yes to confirm"
  }
}
```

# Firmware inside the manager {#firmware}

`just manager package` builds the firmware of the ECUs and then the window and the command line with the
sealed images inside. Everything is built from the same commit, so the firmware, the [[parameters]] and the messages
on [[Aphid-CAN]] fit together. The programs are in `target/manager-package`.

The build fails when an image is missing, when the bootloader would refuse it, when it is for another type of
ECU, or when its version is not the one in the `Cargo.toml` of the firmware.

The VCM main MCU, the VCM supervisor and the BMS have an image. Both BMS controllers use the same one. The
display has none yet, because it does not run behind the [[bootloader]].

Every other build of the manager has no firmware inside and needs no Arm toolchain. It compares the ECUs with
its own version, and only flashes from an image file.

# Design of the window {#design}

> The design is a proposal from 2027-01-01. The window may deviate from it when there is a good reason, such
> as complexity or bad usability.

Built so far are the layout, the colours and marks, the connecting, the [[#ecus|list of the ECUs]], the
[[#parameters|parameters]] and the [[#update|firmware update]]. The bus page only has the load and the numbers of frames and errors.

The pictures are mockups. Their fault names, parameter names and limits come from the firmware.
Their readings, versions and serial numbers are made up.

The window is used on a laptop at the bench, and in the passenger seat while someone else drives. The
live values and the buttons for tuning are therefore large.

## Layout {#layout}

The icons at the left edge choose one of five areas: Car, Drive, Batteries, Faults and Bus. An area gets
its icon when it has a page. The settings are at the bottom, once there is something to set. The sidebar beside the icons changes with the area. The Car area has a list of the ECUs
there, each with its parameters and its firmware. Some pages open a panel on the right with the details of
the selected row.

The top of the sidebar says what the window is connected to, and has the Disconnect button. The bottom
shows the state and the load of the bus. Both are visible on every page while the window is connected.

| State of the bus | Meaning |
| --- | --- |
| Bus active | Frames arrive |
| Bus silent | No frame has arrived for 2 s |
| Bus errors | There was an error within the last 2 s |
| Many bus errors | The interface is error passive, because an error counter has reached 128 |
| Bus-off | The interface has left the bus after too many errors |

The load is the mean of the last 2 s, or since the first frame if that is less. It leaves out stuff bits, which add up to about a fifth more, and the
frames that the manager sends.

## ECUs {#ecus}

The window looks for the ECUs when it has connected, and again when the user presses "Scan again". The scan
asks each ECU for its version, which also [[bms#transceiver|wakes]] the BMS and the display. It waits up to
1 s for them to start. An ECU that does not answer adds 0.6 s. The VCM only wakes with the key or a charge cable.

| Column | What it shows |
| --- | --- |
| State | Running, in its bootloader, or no answer |
| Firmware | The version. It is unknown when the ECU does not answer |
| Parameters | Whether the ECU uses values that are not saved. "None" means that it has no parameters |
| Compared with this manager | What the version means and what to do about it |

The comparison follows the rules for [[parameters#versions|app and firmware of different versions]].

The VCM main MCU tells the version of its supervisor. The version is unknown when the main MCU does not run
or does not hear the supervisor. A warning above the table says when the ECUs do not have the same major
version as each other. A recorded log cannot be scanned.

The built page differs from the picture. The update and the parameters have pages of their own in the
sidebar. The comparison is in the table, so there is no panel on the right. The ECU only tells whether there are
changes that are not saved, so their number is missing.

![The page with the ECUs of the car, with their states, versions and actions, and the details of the front BMS on the right](/static/images/manager_ecus.webp "The ECUs of the car")

## Colours and marks {#marks}

The window has the colours and the fonts of this site, in a dark theme only. Colour is never the only
sign, so a mark also has an icon, a word or both.

| What | How it looks |
| --- | --- |
| Selected, or in order | Green |
| Needs attention, such as a change that is not saved | Amber |
| Fault, refusal or failure | Red |
| Unknown value | A question mark in a dashed frame, the word "Unknown" in a table, or a gap in a plot |
| Old value, whose message has stopped | Struck through. On the bus page the row is red, with the word "Stopped" and the time since the last message |
| Simulated car or recorded log | An amber strip across the top of the window, with the reason in words |

![The page with the ECUs under an amber strip that says that the car is simulated](/static/images/manager_simulated.webp "The strip that marks a simulated car")

## Connecting {#connecting}

The window starts without a connection. The user chooses the interface, the simulated car or a recorded
log. When a connection is lost, this page says why. The window never opens the interface by itself. It only
looks whether one is plugged in. Whether another program uses it shows when the user connects.

Disconnect frees the interface for other programs, such as the command line. During a firmware update the
window asks before it disconnects or closes.

A log is a [[can-usb#recording|recording]] from `can-usb`, or from `candump -L`. It is replayed at the pace
of the recording or as fast as possible. Nothing can be sent while a log is replayed, so an update or a
change of a parameter is refused. The manager skips the lines that it cannot read, and says how many there
were when the log ends. The window replays at the pace of the recording. It keeps the last values when the
log has ended, until the user disconnects.

![The page for choosing the interface, the simulated car or a recorded log, with a message that the interface was unplugged](/static/images/manager_connect.webp "Not connected")

## Parameters {#parameters}

- The window shows each value in the unit that is most convenient for the user, such as Nm, % or km/h.
  The [[parameters#table|table]] of the ECU may use another, such as mNm. The window rounds an entered
  value to the nearest one that the protocol can carry, and then shows the value that the ECU uses.
- Enter or the "Send" button sends an entry, and Esc takes it back. The ECU uses the value at once. Saving it
  in the ECU is always a separate step. A bar at the bottom counts the changes that are not saved, and each
  changed row shows the saved value. "Undo" writes the saved values back.
- The ECU does not tell its saved values. When it had unsaved changes before the page was opened, the page
  only says that there are some.
- The limits and the default are beside the value. The window does not send a value outside the limits. When
  the ECU refuses a value, the row says why.
- A value that is not the default has a small button beside the default, which restores it. The ECU uses the
  default at once, and it is not saved. The calibration of the pedal has a sign there and no button, because it is
  measured in each car. The odometer has neither.
- The button also shows for an entry that is not sent or that was refused. When the ECU already uses the default, the
  button only takes the entry back.
- "Not the default" counts these values, and its tick limits the list to them.
- A value that can only be changed in the safe state has a lock. A value that the ECU measures has a
  button for that and no field.
- A parameter that the firmware does not have is marked. A warning says when the ECU and the manager have
  different tables.
- The page reads every parameter again after each change. It does not notice by itself that the ECU has been
  without power since then. "Read again" shows the values in use.

"Restore defaults" asks first. The defaults also replace the calibration, so both positions of the pedal have
to be measured again. "Back up to file" and "Write from file" use the same [[#backup|file]] as the command line.
The window shows the changes before it writes them, with a box to tick for each live parameter.

The built page differs from the picture. The status is under the name and the default is under the limits, so
that a row fits in a small window. The number of changes that are not saved is only on the page itself, and not in
the sidebar.

![The parameters of the VCM, with two changes that are not saved, one refused value and one locked value](/static/images/manager_parameters.webp "Parameters")

## Drive {#drive}

The speed, the torque request and the motor speed are large enough to read in a moving car. The plots show
the last 30 s. The torque parameters are in the sidebar, so that a change and its effect are seen together.
They follow the same rules as the [[#parameters|other parameters]].

![Live speed, torque and motor speed with plots, and the torque parameters in the sidebar](/static/images/manager_drive.webp "Drive")

## Batteries {#batteries}

The two packs are beside each other. One row of cells is one module, with its two temperatures at the end.
The highest and the lowest value of each pack are marked with a word.

![The front and the rear pack with their state, every cell voltage and every temperature](/static/images/manager_batteries.webp "Batteries")

## Faults {#faults}

The page shows the [[faults]] that the VCM has latched now, and below them its
[[main-firmware#fault-log|fault log]]. Each fault has its meaning for the driver in words: stop, no restart,
or check later. The panel on the right has the probable causes.

![Three latched faults, the fault log and the probable causes of the selected fault](/static/images/manager_faults.webp "Faults")

## Bus {#bus}

The page has the same [[#bus-list|messages]] as the command line. Each identifier has one row, which stays in its
place while the values change. One field searches the names, the senders and the identifiers. The page only listens
and cannot send a frame.

- A click on a row opens a panel with the values of the message, its bytes and its period. The pointer over a value
  shows what it means. Another click closes the panel.
- A message that an ECU sends all the time has stopped when none has come for 2 s. The panel then strikes its
  values through.
- An amber triangle marks a message that has had a wrong checksum or a repeated alive counter. The panel says how
  many frames.
- The line at the top has the frames per second, the errors on the bus and the frames that the computer was too slow
  to receive.

"Record to file…" writes everything that the interface receives to a new file, in the
[[can-usb#recording|format]] of `can-usb log`. It never replaces a file. The recording goes on when another page is
shown, and the sidebar has the name of the file and the number of frames. It ends with "Stop recording" or with the
connection. When the interface is unplugged or the program is closed, the file has everything until then. A log that is replayed cannot be
recorded again.

![The messages on Aphid-CAN with their rate, age and bytes, and the decoded motion message](/static/images/manager_bus.webp "Bus")

The built page differs from the picture. The search field takes the place of a box to tick for each sender, and there is no
button to freeze the list. A recording keeps every frame, and the panel keeps the last values of a message that has stopped. The
list leaves out the bytes while the panel is open and in a small window. The panel always has them.
A small window also leaves out the age while the panel is open.

## Firmware update {#update}

The page has a table with every ECU, its installed version and the version that it would get. The ECUs that are
older or wait in their bootloader are ticked, and the user can change that. "File…" takes an image file for one
ECU in place of the firmware inside the manager. A manager without [[#firmware|firmware inside]] only takes files.
An image for another type of ECU is refused.

Below the table are the steps from [[bootloader#update|updating an ECU in the car]]. Nothing is changed until the
user presses the button. An image that is older than the installed firmware needs its own confirmation.

![The ECUs that will be updated and the steps to do at the car](/static/images/manager_update_start.webp "Before an update of the car")

The update follows the same [[#car-update|procedure]] as the command line. The parameters are saved in the directory
`aphid-parameters` in the home directory of the user. While it runs, the sidebar shows the progress on every page.
The window sends nothing else, and it still receives every message. The parameters are read again when the update has
ended.

![The rear BMS at 62 percent, with the front BMS done and the display waiting](/static/images/manager_update_running.webp "An update that runs")

After a failure the page says which ECUs are updated, which are not, and what to do when the ECU does not
answer. "Continue" goes on with the ECU that failed. It does not look for the ECUs first, so it can also
[[bootloader#rescue|catch an ECU at a power-on]].

![An update that stopped at the rear BMS, with the steps to continue](/static/images/manager_update_failed.webp "An update that failed")

The built page differs from the pictures. One page is for the whole car and for a single ECU, so there is no page
for each ECU as in the picture below. There is no button to stop an update. It gives up by itself when an ECU has not
answered for 60 s, and "Disconnect" stops it after a question.

![The firmware of the front BMS with an older image file chosen and a question whether to install it](/static/images/manager_update_one.webp "One ECU, with an older image")

# Simulated car {#simulation}

The manager has simulated ECUs, because no board of the car exists yet. They are made for developing and
trying the manager. The command line uses them with `--simulate`, and the window with the Start button. Every
run of a program starts with the same car.

The simulated car is parked with the key on and every contactor open. It does not drive.

| ECU | What it answers |
| --- | --- |
| VCM main MCU | Every parameter request, with the same code and the same table as the real one. Also the version of the supervisor |
| VCM supervisor | Only an update, which goes through the main MCU |
| BMS, front and rear | Its version. It has no parameters yet |
| Display | Its version. It has no parameters yet |

- Each ECU has a bootloader, so an [[bootloader#update|update]] works and changes the version.
- A parameter that is saved survives a reset, and one that is not saved is lost.
- The VCM and both BMS controllers send a few of their messages on [[Aphid-CAN]], with values that stay the same.
- An ECU can have another version, wait in its bootloader, sleep or be missing. It can also lose answers or
  its supply, to test what the manager does then.

The simulated BMS and display answer with their version before the real ones do. The firmware of the BMS
ignores parameter requests today, and that of the display is not connected to the bus.
