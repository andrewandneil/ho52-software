# ho52-software

Open-source Linux software for the **Hanmatek HO52** handheld oscilloscope, a
rebadged Owon HDS200-series scope (it identifies itself as `OWON,HO52` /
model `HDS252`). Other Owon HDS200 models using USB ID `5345:1234` probably
work too.

* `crates/ho52`: Rust driver (pure Rust USB via [nusb]; no libusb needed).
* `crates/ho52-cli`: `ho52`, a command-line tool that prints JSON, built to be
  driven by scripts and AI agents.
* `crates/ho52-ffi`: C API (`include/ho52.h`) over the driver.
* `frontend/`: Qt 6 desktop app with live waveform view, measurements, SCPI
  console, CSV export and PNG screenshots (drawn by the driver's renderer).
* `docs/PROTOCOL.md`: the reverse-engineered USB protocol, with what has and
  has not been verified on hardware.

[nusb]: https://crates.io/crates/nusb

## Setup

Allow your desktop user to open the scope, then replug it:

```sh
sudo cp udev/70-ho52.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger
```

The kernel's `usb_serial_simple` driver claims the scope as `/dev/ttyUSBn`. The
driver detaches it automatically when it opens the device.

## Command-line tool

```sh
cargo build --release
./target/release/ho52 --help
```

| Command | What it does |
|---|---|
| `ho52 list` | List connected scopes |
| `ho52 info` | `*IDN?` and model |
| `ho52 measure` | Capture, then print per-channel min/max/Vpp/mean/RMS and a clipping flag |
| `ho52 capture [--format json\|csv] [-o FILE] [--no-raw]` | Full on-screen waveform of every enabled channel |
| `ho52 render [-o FILE.png] [--from CAPTURE.json] [--title T] [--width W --height H]` | Draw the waveform to a PNG, with graticule, traces, settings and measurements. Prints the same stats as `measure` |
| `ho52 header` | Raw waveform header: timebase, channel settings, trigger |
| `ho52 query 'CMD?'` | Any SCPI query, text reply |
| `ho52 send 'CMD' ...` | SCPI commands with no reply |
| `ho52 run` / `stop` / `auto` | Acquisition control |
| `ho52 screenshot -o FILE.bmp` | The scope's own screen as BMP. Firmware V8.6.4 never answers it: use `render` |

Global options: `--serial S`, `--timeout-ms N`, `--pretty`.

### For AI agents

* Every command prints exactly one JSON object on stdout, with `"ok": true`, or
  `"ok": false` plus `"error"` and a non-zero exit code. Exceptions:
  `capture --format csv` without `-o`, and `capture` JSON without `-o`, which
  print the data itself.
* Start with `ho52 measure`: it is small. To *look* at the signal, run
  `ho52 render -o /tmp/scope.png` and open the image; its JSON output carries
  the same numbers. Use `capture --no-raw` or
  `capture --format csv -o file.csv` when you need the samples.
* If `"clipped": true`, the trace runs off screen: increase the volts/div
  (`ho52 send ':CH1:SCALe 5V'`) and measure again.
* Voltages already include the probe factor and channel offset.
* Settings queries known to work: `:CH1:SCALe?`, `:CH1:PROBe?`,
  `:CH1:COUPling?`, `:CH1:OFFSet?`, `:HORIzontal:Scale?`, `:RUNning?`,
  `:TRIGger:SINGle:EDGe:LEVel?`. See `docs/PROTOCOL.md` for the rest.
* A query the firmware does not support times out (3 s by default) and does
  not hurt the scope.

## Qt frontend

Needs Qt 6 (Widgets), CMake and a Rust toolchain. CMake builds the Rust driver
itself.

```sh
cmake -S frontend -B frontend/build -DCMAKE_BUILD_TYPE=Release
cmake --build frontend/build -j
./frontend/build/ho52-qt
```

## Not affiliated

This project is not affiliated with Hanmatek or Owon. It contains no vendor
code; the protocol was worked out by studying the vendor's PC software and the
device's responses.

## License

MIT. See [LICENSE](LICENSE).
