---
title: Main contactors and precharge
category: Electronics
tags: [battery, electronics, safety]
created: 2024-07-01
---

The main contactors keep the HV system de-energised whenever the car is not
in use. They are part of the [[safety]] concept and the last resort for
bringing the system into a safe state.

This page specifies how the contactors are closed and opened, and what each
unit does in between. The [[safety#fault-reactions|fault reactions]] are on
the safety page.

# Main contactors

Each of the [[batteries]] has a positive and a negative main contactor, all
[Littelfuse DCNHE250MFA-B](https://www.littelfuse.com/products/relays-contactors-transformers/high-voltage-dc-contactor-relays/dcnhe250/dcnhe250mfa-b)
units. The string runs from the pack negative through the MSD, the front
negative contactor, the front cell stack, the front positive contactor, the
series link, the rear negative contactor, the rear cell stack and the rear
positive contactor to the pack positive.

Each main contactor has a mechanically linked auxiliary contact, which is closed
while the main contacts are. The BMS reads it, see [[bms#aux-contacts]]. A welded
contactor is found in two ways, from the pack voltages and from the auxiliary
contacts, and either is enough to stop a close. The precharge contactor has no
auxiliary contact.

A main contactor without an auxiliary contact can be used. A BMS parameter then
turns the check of the contacts off for that pack, and only the voltages find a
weld. The coil may have an economiser or be a plain coil, within the limits under
[[bms#coil-energy]].

# Precharge

Precharge is a Littelfuse `DCNHE30PF12-F` in series with a `10 Ω 100 W` power
resistor, connected in parallel with the positive main contactor in the
[[batteries#front-battery|front battery]].

The contactor is rated 30 A and 1000 V and has a 12 V coil. The figures are from
the Littelfuse DCNHE30 datasheet, Rev 121125.

- The current starts at about 40 A, with 408 V across 10 Ω. The contacts carry 75 A
  for an hour.
- The contacts make and break 40 A at 450 V about 12,000 times, read from the
  datasheet's chart for a resistive load. Only a failed precharge breaks that
  current. A normal one ends below 1 A.
- The contacts are polarised. The precharge current runs through them towards the
  pack's positive terminal, so the positive contact is on the side of the resistor.
  The datasheet's drawing shows which terminal that is.
- The coil also has a marked polarity. COIL+ goes to A1 and COIL- to A2.

The DC-link capacitance of the inverter and the OBC/DC-DC is not known yet.
It will be measured. The precharge timeouts below are provisional until
then.

# Who does what {#roles}

Every contactor coil has two switches in series. Both have to be on for the
contactor to close.

| Unit | Switches | Decides |
| --- | --- | --- |
| VCM main processor | Nothing directly | Everything: when to close and open, precharge, welded-contactor checks and the reaction to faults. |
| VCM supervisor | The high-side supply to every coil, called safe power | Only when to cut safe power, as described under [[Supervisor firmware]]. |
| Front and rear BMS | The low side of each coil in its pack | Nothing about the sequence. It drives its outputs as the VCM commands, and opens them on its own only for the reasons under [[#bms-rules]]. |

The BMS is responsible for its cells. It estimates the state of charge,
reports the current the pack can take in and give out, and acts when a cell
or the current goes outside its limits. See
[[safety#cell-protection|cell protection]].

The VCM main processor also reads the [[safety#interlock|HV interlock loop]]
on its own input, so it can react to an open loop without waiting for the
supervisor.

# Voltage measurements {#measurements}

Each BMS measures two voltages in its pack and reports both on Aphid-CAN:

- `V_stack`, across the cell stack, inside the contactors. The BMS checks
  it against the sum of its cell voltages and reports a stack voltage fault
  when they have differed by more than **2 %** for **1 s**, a proposal. The BMS reads
  the cells every 100 ms, so the sum lags behind when the current changes. The fault
  is also reported from the start until the two have agreed once. An unknown
  stack voltage, or a cell voltage that is unknown or [[bms#freshness|stale]], counts
  as a difference.
- `V_out`, across the pack's two HV terminals, outside both main
  contactors. With either contactor open, the sense divider pulls it to
  about 0 V, unless the rest of the string is closed.

The output terminals can be reversed. When the rest of the string is closed
and the DC link is discharged, the other pack puts about -200 V across them.
This happens to the front pack on every close, just before precharge. The
BMS reports a negative `V_out` as 0 V, not as unknown. No check on this page
needs the negative value: a pack can only be reversed while the `V_out` of
the other pack is about 200 V, and that pack then fails the weld check.

Each BMS also measures the string current on the [[bms#shunt|shunt]] in its pack.

The [[inverter]] reports the DC-link voltage `V_link` on EV-CAN. Once the
contactors are closed, `V_link` equals `V_out` of the front pack plus `V_out`
of the rear pack.

## Broken `V_out` lead {#broken-v-out-lead}

With the contactors open, a broken lead on `V_out` reads
0 V, the same as an intact lead. The BMS can tell them apart only while the
pack is closed, so it checks then and remembers the result:

- The check starts when both main contactors of the pack have been commanded on
  for **100 ms**, and runs while they are and safe power is present. The lead
  counts as broken when `V_out` is below **50 %** of `V_stack` for **50 ms**. A
  lead that reads more than half still shows a weld, because the weld limit is
  20 V.
- The BMS then reports `V_out` as unknown and stores the fault in its
  [[parameters#storage|FRAM]]. An unknown `V_out` fails every check that
  needs it, so the VCM opens the contactors and does not close them again.
- A key cycle and the fault clear bit do not clear the stored fault. Only the
  service tool does, after the repair. The message for it is not defined yet.
- When the FRAM does not answer or holds only damaged copies, the BMS reports
  `V_out` as unknown. A blank FRAM, as on a new board, counts as an intact lead.

A contactor that drops out while the pack is closed looks the same to the BMS
and is stored too.

A lead that breaks while the pack is open passes the weld checks at the next
close. The close then fails, in step 4 for the rear pack and in the precharge
for the front pack. If the front positive contactor has also welded, step 4 would
connect the packs to the DC link without precharge. Its auxiliary contact stops
the close before that. Only a weld with both the `V_out` lead and the auxiliary
lead broken is not found.

# Auxiliary contacts {#aux-contacts}

The BMS reads the contacts of both main contactors when it starts and 40 ms after
each change of a main output. A contactor needs at most 25 ms to close and 10 ms
to open. The BMS compares each contact with its own output and reports one bit, a
mismatch:

| Outputs of the pack | Mismatch means | The VCM |
| --- | --- | --- |
| Main output open, contact closed | The contactor has welded, or the BMS cannot read the contacts | Does not close, or stops the close. The fault is a welded contactor. |
| Main output closed, contact open | The auxiliary lead is broken. The voltage checks find a contactor that did not close. | Records the fault and keeps the contactors closed. The next close is refused until the fault is cleared on a key cycle. |

- The BMS reports a mismatch until it has read the contacts for the first time. A
  reading that fails is repeated in the next step and does not change the bit.
- After a change of an output the bit keeps its value until the next reading. The
  VCM checks it at the end of the 100 ms waits, when the reading is done.
- A broken lead reads as an open contact. It hides a weld, which the voltages then
  still find.

# Aphid-CAN traffic {#aphid-can}

[[Aphid-CAN#layouts]] has the layout of each message. This
page sets what they carry and how often.

| Message | From | Period | Content |
| --- | --- | --- | --- |
| Contactor command | VCM, one frame for both BMS | 10 ms | One bit per contactor: negative and positive of each pack, and precharge of the front pack. A fault clear bit. The cell voltage to balance to, see [[bms#balancing]]. |
| Status | Each BMS | 10 ms | State with the reason for a block or a trip, output states, safe power seen, stack voltage fault, auxiliary contact mismatch, open request with its reason, allowed charge and discharge current, state of charge. |
| Measurements | Each BMS | 10 ms | `V_stack`, `V_out` and the string current. |
| Cell extremes | Each BMS | 100 ms | Lowest and highest cell voltage and temperature. |
| Cell voltages | Each BMS | 20 ms | Two cell voltages. All 48 cells take 480 ms. |
| Cell temperatures | Each BMS | 200 ms | Four temperatures. All 12 sensors take 600 ms. |

The status and the measurements together are the fast status on this page.
The VCM needs both, so a BMS that stops sending either of them is lost. The
VCM uses the cell extremes for [[bms#balancing|balancing]] and for the
[[bms#charge-stop|end of a charge]]. When those of either pack are unknown or older
than **500 ms**, a proposal, the VCM requests no charge current and sends no balancing
target. Nothing acts on the cell voltages and the cell temperatures. They are there to log and show.

A BMS sends the voltage of a cell or a temperature as unknown when it is [[bms#freshness|stale]]. The voltages in the
cell extremes are unknown while any cell of the pack is, because the missing cell may be the
lowest or the highest. The temperatures follow the same rule on their own, so a broken sensor
does not hide the voltages.

A BMS marks a voltage or a current that it cannot measure as unknown. The
VCM must never take an unknown voltage for 0 V, because `V_out` near 0 V is
what passes a weld check.

A BMS may report a reason that an older VCM does not know. The VCM still
acts on the request, the block or the trip.

Every message has an alive counter and a CRC. A receiver treats a frame
with a wrong CRC, or with the same alive counter as the previous frame, as
missing. The contactor command and the fast status time out after
**100 ms**, which is ten missed frames.

# BMS rules {#bms-rules}

The BMS starts blocked, with every output open, after every wake and every reset.
This includes a reset by the watchdog or by a low supply. It does not store that
its contactors were closed. Without this rule, a BMS that resets while the car
drives could close its contactors on the next command, without precharge.

After that the BMS follows the contactor command, with five exceptions:

1. **Command lost.** No valid command for 100 ms. The BMS opens all its
   outputs and blocks.
2. **Safe power lost.** Safe power drops while an output is on. The BMS
   switches all its outputs off and blocks. A coil without its high side
   has already released, but switching the low side off keeps the contactor
   from closing again when safe power returns. A command to close without safe
   power blocks the BMS too.
3. **Not precharged.** This rule is only for the front BMS. When a command would leave its negative and positive contactors both
   closed, it first compares its voltages. If `V_out` differs from `V_stack` by
   more than **20 V**, a proposal, or if either is unknown, it opens all its outputs
   and blocks. The check runs only when the pair closes, not while it is closed.
4. **Cell protection.** The BMS opens its outputs and trips on a current above 350 A for
   100 ms, and when an output is commanded closed more than 1.5 s after its open request, see
   [[safety#cell-protection]].
5. **Blocked.** A blocked BMS ignores close bits until both of these hold at the
   same time. It then follows the command again.
   - A new valid command arrives with every output of both packs open. An
     earlier one does not count, because the VCM may have started to close since
     then.
   - It has valid values of every cell voltage, every temperature and the
     string current, and none of them is [[bms#freshness|stale]].

   This keeps a contactor from closing without precharge when the bus, safe
   power or the BMS itself comes back.

The check in rule 3 is for a software error in the VCM that closes the front
positive contactor too early. The inrush current could then weld the contactor.
The check does not replace the VCM's own. When the circuit outside the pack is
open, no current flows through the precharge resistor and `V_out` of the front
pack rises to `V_stack` at once. To the BMS this looks like a complete precharge.
Only `V_link` from the inverter shows that the DC link has not been charged. This
is one reason why the VCM runs the sequence. The other is that its steps depend
on both packs.

A BMS that was blocked while the car was on never closes its contactors in the
middle of a sequence. The VCM opens both packs and starts again from step 1 of
[[#closing]], after the next key cycle.

Safe power present with no output commanded on is normal between the
supervisor enabling safe power and the first close command, and after a
controlled open. The BMS only reports it. The VCM uses that report to check
the high-side switch.

A BMS wakes on Aphid-CAN traffic. It stops sending **1 s** after the last valid
message from the VCM or the service tool, and goes back to sleep after
**5 s** when all its outputs are off. The status messages of the other BMS
do not keep it awake. [[Aphid-CAN#sleep]] has the rule for every node on Aphid-CAN.

```mermaid
stateDiagram-v2
    [*] --> Sleep
    Sleep --> Blocked: Aphid-CAN traffic
    Following --> Blocked: Command lost for 100 ms, safe power lost, or front pack not precharged
    Blocked --> Sleep: Not kept awake for 5 s
    Blocked --> Following: Command with every output open, measurements valid
    Following --> Tripped: Current above 350 A, or open request ignored for 1.5 s
    Blocked --> Tripped: Current above 350 A
    Tripped --> Following: Fault clear with every output open, cause gone
    Tripped --> Sleep: Not kept awake for 5 s
```

A fault clear needs the same two conditions as the release of a block. Without
valid measurements the BMS cannot tell that the cause of the trip has gone.

`Following` drives the outputs as commanded. `Blocked` and `Tripped` hold
every output off. A reset leads to `Blocked` from every state. The start has a
block reason of its own on Aphid-CAN. An older VCM reads it as an unknown reason and
still acts on the block.

# VCM contactor states {#states}

The VCM main processor runs the sequence. Every step has a timeout, and
every timeout or failed check goes to `Fault`.

```mermaid
stateDiagram-v2
    [*] --> Waking: Key or charge cable
    Waking --> Open: Both BMS reporting, checks pass
    Open --> Enabling: Close requested, open for 300 ms, checks pass
    Enabling --> WeldCheck: Both BMS see safe power
    WeldCheck --> Precharging: No welded contactor
    Precharging --> Closing: Precharge complete
    Closing --> Closed: Front positive closed, precharge open
    Closed --> Opening: Key off, end of charge, reset request or service mode
    Opening --> Open: Current below 5 A or 1 s, then safe power gone
    Open --> [*]: Supervisor released, VCM sleeps
    Enabling --> Fault
    WeldCheck --> Fault
    Precharging --> Fault
    Closing --> Fault
    Closed --> Fault
    Fault --> [*]: Next key cycle
```

## Waking

The VCM starts sending contactor commands with every output open as soon as
it wakes. That traffic wakes both BMS controllers. Both have to send valid
fast status within **500 ms**. The bootloader of a BMS takes about 100 ms of that:
50 ms for [[bms#pack-id|PACK ID]] and a [[bootloader#power-on|wait of 50 ms]] for an update. The VCM also sends the fault clear bit until the checks pass, so
that a BMS that is still awake from the last key cycle releases a trip whose cause has gone.
All of these have to hold at the same time within the 500 ms. A check that fails then is a
fault:

- Neither BMS reports a trip or an open request.
- Neither BMS is blocked. A BMS starts blocked and needs the first command and its
  first reading of the cells to follow. With the 50 ms for [[bms#pack-id|PACK ID]] and the
  times under [[bms#isospi]] this takes about 150 ms after the bootloader, by calculation. It has
  to be done within the same 500 ms. The open request for a lost measurement goes away with the block.
- Neither BMS sees safe power. Safe power present before the supervisor has
  enabled it means a stuck high-side switch, which the supervisor could not
  cut.
- `V_out` is below **20 V** on both packs. A higher voltage with every
  contactor open means both contactors of that pack have welded.
- Neither BMS reports a stack voltage fault.
- Neither BMS reports a mismatch of the [[#aux-contacts|auxiliary contacts]]. With
  every output open, a mismatch means that one main contactor has welded. This
  check finds a single weld before any contactor closes.

## Closing

For driving, the close is requested when the key is in RUN. A key that
leaves RUN for less than **100 ms**, a proposal, does not count as off. The VCM starts
the sequence when every contactor has been open for **300 ms** after the checks under
[[#waking]] passed. Each BMS measures the [[bms#shunt|offset of its current]] in that time. It does
not wait for START, which only makes the car
[[vcm#operating-states|ready to drive]]. For charging, the charge cable
requests the close.

The sequence also waits for the first message from the supervisor that
[[firmware#sequence|counts]], which may take **1 s** after wake. The supervisor supplies the coils,
so no contactor can close without it.

The checks under [[#waking]] have to hold at the start of every close, also when the VCM has
not slept since the last one. After an open, the charge that is left in the DC link holds `V_out`
above 20 V, so the VCM waits until the inverter has discharged it. The inverter's time for that
is not known yet.

The car closes the contactors the same way for driving and for charging.
Each step waits for the measurements to settle before it checks them.

1. **Enable safe power.** The VCM asks the supervisor to enable safe power.
   Both BMS have to report safe power within **100 ms**.
2. **Check the positive contactors.** The VCM closes the negative contactor
   of both packs alone. After **100 ms**, `V_out` of each pack has to be
   below 20 V. A higher voltage means that pack's positive contactor has
   welded. On the front pack it can also be the precharge contactor. The
   VCM then opens both and waits **50 ms**, a proposal.
3. **Check the negative contactors.** The VCM closes the positive contactor
   of both packs alone, with the same check after 100 ms. A voltage now
   means the negative contactor has welded. The VCM then opens both and waits
   50 ms again.
   Both packs are checked at the same time. With one contactor of each pack
   closed there is still no closed circuit, so the sense dividers hold
   `V_out` near 0 V unless a contactor has welded. In steps 2 and 3 the VCM
   also opens both when a BMS reports a mismatch of its auxiliary contacts.
4. **Close everything but the front positive.** The VCM closes the rear
   negative, the rear positive and the front negative. After **50 ms**,
   `V_out` of the rear pack has to be within **5 V** of its `V_stack`.
5. **Precharge.** The VCM closes the precharge contactor. Current flows
   through the resistor into the DC link, and `V_out` of the front pack
   rises toward its `V_stack`. It reads 0 V until the DC link has charged to
   the voltage of the rear pack.
6. **Close the front positive.** The VCM closes it, waits **50 ms**, opens
   the precharge contactor and waits another 50 ms. `V_out` of the front
   pack then has to be within 5 V of its `V_stack`.

The waits with every contactor open in steps 2 and 3 are there because a contactor may release
more slowly than the next one closes. Without them the negative and the positive contactors of
both packs could be closed at the same time for a moment, which connects the packs to the DC link
without precharge.

A failed check, a fault or a key off before step 6 is complete opens every contactor at once. The
car takes no current before that.

A mismatch of the auxiliary contacts 100 ms after the last step means a broken
auxiliary lead. The car can still drive.

Precharge is complete when both hold:

- `V_stack` minus `V_out` of the front pack is below **10 V**, which means
  less than 1 A through the 10 Ω resistor.
- `V_link` from the inverter is within **15 V** of the front and rear
  `V_out` added together.

Precharge has failed when either holds:

- `V_out` of the front pack is below **50 %** of its `V_stack` 100 ms after
  the precharge contactor closed. A short on the HV bus puts about 40 A,
  or 16 kW, into the resistor, so this check cuts it short.
- Precharge is not complete within **500 ms**.

After a failed precharge the VCM opens everything. It tries again after
**30 s**, at most twice. Turning the key does not shorten the 30 s, because they
let the resistor cool. A third failure latches `Fault` until the next key
cycle.

```mermaid
sequenceDiagram
    participant M as VCM main
    participant S as VCM supervisor
    participant F as Front BMS
    participant R as Rear BMS
    participant I as Inverter

    M->>F: Command all open
    M->>R: Command all open
    F-->>M: Fast status, no safe power, V_out below 20 V
    R-->>M: Fast status, no safe power, V_out below 20 V
    M->>S: Enable safe power
    S-->>F: Safe power on
    S-->>R: Safe power on
    F-->>M: Safe power seen
    R-->>M: Safe power seen
    M->>F: Close negative only
    M->>R: Close negative only
    F-->>M: V_out below 20 V after 100 ms
    R-->>M: V_out below 20 V after 100 ms
    M->>F: Close positive only
    M->>R: Close positive only
    F-->>M: V_out below 20 V after 100 ms
    R-->>M: V_out below 20 V after 100 ms
    M->>R: Close negative and positive
    M->>F: Close negative
    R-->>M: V_out matches V_stack
    M->>F: Close negative and precharge
    loop Every 10 ms, at most 500 ms
        F-->>M: V_stack, V_out
        I-->>M: V_link on EV-CAN
    end
    M->>F: Close negative, precharge and positive
    M->>F: Close negative and positive, 50 ms later
    F-->>M: V_out matches V_stack
```

## Opening

A controlled open is used for key off, the
[[bms#charge-stop|end of a charge and its balancing]], a
[[bootloader#reset-request|reset for an update]], the start of the
[[main-firmware#service-mode|service mode]] and the faults the
[[safety#fault-reactions|fault table]] marks as controlled.

1. The VCM commands zero torque from the inverter and zero current from the
   OBC.
2. It waits until both BMS report a string current below **5 A**, or at most **1 s**. An
   unknown current does not count as below.
3. It commands every output open on both BMS. One frame has the command for
   both.
4. In the same step it asks the supervisor to release safe power, after a fault too. The coils
   then lose both of their switches, so a BMS that does not follow the command cannot hold a
   contactor closed. After **100 ms** both BMS have to report safe power gone, and the main MCU
   has to measure less than **2 V** on it, a proposal. Otherwise the
   high-side switch is stuck on, which is a fault. The same holds for as long as the
   contactors stay open. A mismatch of the
   [[#aux-contacts|auxiliary contacts]] at that time means a welded contactor.

An immediate open skips step 2. The VCM commands every output open in the
next frame, whatever the current.

The weld checks with the voltages run only while closing. After an open, the DC link stays
charged until the inverter discharges it, and both `V_out` dividers sit in
series across it, so `V_out` is not 0 V.

```mermaid
sequenceDiagram
    participant M as VCM main
    participant I as Inverter and OBC
    participant F as Front BMS
    participant R as Rear BMS
    participant S as VCM supervisor

    M->>I: Zero torque, zero charge current
    loop Until the current is below 5 A, at most 1 s
        F-->>M: String current
    end
    M->>F: Command all open
    M->>R: Command all open
    M->>S: Release safe power
    S-->>F: Safe power off
    S-->>R: Safe power off
    F-->>M: Safe power gone
    R-->>M: Safe power gone
```

# Measurement disagreement {#disagreement}

While the contactors are closed, the VCM compares `V_link` with the front
and rear `V_out` added together. A difference above **20 V** for **1 s**
means one of the measurements is wrong. The VCM records a fault and keeps
the contactors closed, so the car does not lose drive. It refuses the next
close until the fault is cleared on a key cycle.

During precharge the same comparison, with the 15 V limit, is part of the
completion check. A disagreement there keeps the front positive open and
ends as a failed precharge.

# Drawings

The [[batteries#wiring|battery schematics]] show the contactors, their coil
wiring and the voltage sense leads. The
[[safety#interlock|interlock and safe power schematic]] shows the coil
supply from the VCM.
