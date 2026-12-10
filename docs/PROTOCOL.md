# HO52 / Owon HDS200 USB protocol

Reverse-engineered from Owon's own PC software (DS Wave, `com.owon.uppersoft.hds`
1.2.11.1), then checked against a Hanmatek HO52 reporting
`OWON,HO52,<serial>,V8.6.4` / model `HDS252_1`.

Status markers: **verified** means observed on the HO52 above, **from app**
means seen only in Owon's software, **unverified** means a working assumption.

## Transport

| Item | Value | Status |
|---|---|---|
| USB ID | `5345:1234` (Owon's shared ID; `lsusb` mislabels it "PDS6062T") | verified |
| Interface | 0, class 5, bulk OUT `0x01`, bulk IN `0x81` | verified |
| Linux driver | the kernel's `usb_serial_simple` binds it as `/dev/ttyUSBn`; the driver detaches it and claims the interface | verified |
| Windows | libusb-win32 / libusbK (Owon's `usb_device.inf`) | from app |

## Messages

Commands are ASCII SCPI lines terminated with `\n`, written to `0x01`.

Two reply formats come back on `0x81`:

* **Text replies** to settings and identity queries (`*IDN?`, `:CH1:SCALe?`...):
  plain ASCII, no length prefix. **verified**
* **Data replies** to `:DATA:WAVE:...` queries: a 4-byte **little-endian** payload
  length, then the payload. Owon's software reads in 4096-byte transfers until it
  has the whole length. **verified**

Commands with no reply (`:CH1:OFFSet 1`, `:RUNning STOP`) produce no IN data.

## Waveform capture (verified)

1. `:DATA:WAVE:SCREEN:HEAD?` returns a JSON header (data reply):

   ```json
   {"TIMEBASE":{"SCALE":"100ns","HOFFSET":0},
    "SAMPLE":{"FULLSCREEN":300,"SLOWMOVE":-1,"DATALEN":300,"SAMPLERATE":"125MSa/s","TYPE":"SAMple","DEPMEM":"4K"},
    "CHANNEL":[{"NAME":"CH1","DISPLAY":"ON","COUPLING":"DC","PROBE":"10X","SCALE":"200mV","OFFSET":0,"FREQUENCE":0.0}, ...],
    "DATATYPE":"SCREEN","RUNSTATUS":"AUTo","IDN":"owon_v1.2","MODEL":"HDS252_1",
    "Trig":{"Mode":"SINGle","Type":"Edge","Items":{"Channel":"CH1","Edge":"FALL","Level":"560mV","Coupling":"DC","Sweep":"AUTO"}}}
   ```

2. For each channel whose `DISPLAY` is `ON`: `:DATA:WAVE:SCREEN:CH1?` (or `CH2?`)
   returns `DATALEN` bytes, **one signed 8-bit ADC code per sample**, 0 at
   screen centre.

### Converting to volts (verified)

```
volts = (code - OFFSET) * SCALE * PROBE / 25
```

* 25 codes = 1 vertical division. Setting `:CH1:OFFSet 1` (one division) made the
  header report `OFFSET: 25`, and the trace moved by +25 codes.
* `SCALE` in the header is volts/div **at the BNC**. The scope's display and
  `:CH1:SCALe?` show it multiplied by the probe factor (`200mV` with a `10X`
  probe reads back as `2.00V`).

### Time axis (unverified)

The driver assumes the `DATALEN` points span 12 horizontal divisions centred on
the trigger, shifted by `HOFFSET` divisions:
`dt = SCALE * 12 / DATALEN`, `t0 = -(6 + HOFFSET) * SCALE`. This still needs
checking against a signal of known frequency.

## USB mass storage mode

The scope's USB setting can be switched from HID to MSC on the device. It then
re-enumerates as `28e9:0285` (GigaDevice) with an 8 MB FAT volume holding
`SYSTEM/S1.BIN` (saved setup) and `SYSTEM/TABLE.BIN` (system configuration).
No SCPI control is possible in this mode.

## Other commands

Text queries verified on the HO52: `*IDN?`, `:MODEL?`, `:CH1:SCALe?`,
`:CH1:COUPling?`, `:CH1:PROBe?`, `:CH1:OFFSet?`, `:CH1:DISPlay?`,
`:HORIzontal:Scale?`, `:HORIzontal:OFFSET?`, `:TRIGger:SINGle:EDGe:LEVel?`,
`:TRIGger:SINGle:EDGE:SOURce?`, `:ACQUire:Mode?`, `:ACQUIRE:DEPMEM?`,
`:RUNning?`, `:FUNCtion?` (signal generator waveform). Setting `:CH1:OFFSet <divs>`, `:CH1:SCALe <V>` (probe-adjusted, e.g. `5V` with a 10X probe) and `:RUNning RUN|STOP` are
also verified.

Found in Owon's software but not yet tested here:
`:AUTO`, `:HORIzontal:Scale <v>`, `:HORIzontal:OFFSET <v>`,
`:CHn:COUPling/PROBe/DISPlay <v>`, `:TRIGger:SINGle:{MODE,EDGE,EDGe:LEVel,Sweep,COUPling,SOURce} <v>`,
`:ACQUire:Mode`, `:ACQUIRE:DEPMEM`, the signal generator (`:FUNCtion sine|square|ramp|pulse`,
`:FUNCtion:FREQ`, `:FUNCtion:AMPL`, `:FUNCtion:OFFSET`, `:FUNCtion:HIGH`, `:FUNCtion:LOW`, ...), and the multimeter
(`:FUNC DCV|ACV|DCA|ACA|RES|DIOD|BEEP|CAP`, `:READ?`, `:RANG`, `:REL`).

### Not working on firmware V8.6.4

* `:DATA:WAVE:SCREEN:BMP?` (screenshot): no reply, even after 30 s, whether running or
  stopped. It is the only screenshot command in Owon's software. `ho52 render` draws the
  waveform data instead.
* `:DATA:WAVE:DEPMEM:HEAD?` (deep memory): no reply.
* `:MEASure:CH1:FREQuency?`, `:DMM:MEAS?`: no reply (the multimeter may need to
  be in meter mode first).

An unanswered query leaves the scope usable; the driver drains the IN endpoint
when it next opens the device.
