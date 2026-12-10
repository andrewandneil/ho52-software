//! `ho52`: command-line control of the Hanmatek HO52 / Owon HDS200 scope.
//!
//! Every command prints one JSON document on stdout (unless it writes a file
//! the caller asked for, or `--format csv` is chosen), and on failure prints
//! `{"ok":false,"error":...}` and exits non-zero, so that scripts and AI
//! agents can drive the scope without scraping text.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use ho52::{Capture, Scope};
use serde_json::{json, Value};

#[derive(Parser)]
#[command(name = "ho52", version, about, long_about = None)]
struct Cli {
    /// Serial number of the scope to use (default: the first one found).
    #[arg(long, global = true)]
    serial: Option<String>,
    /// Reply timeout in milliseconds.
    #[arg(long, global = true, default_value_t = 3000)]
    timeout_ms: u64,
    /// Pretty-print JSON.
    #[arg(long, global = true)]
    pretty: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List connected scopes.
    List,
    /// Identify the scope (*IDN? and :MODEL?).
    Info,
    /// Send a SCPI query and print the text reply.
    Query {
        command: String,
        /// The reply is length-prefixed binary: print it as hex.
        #[arg(long)]
        data: bool,
    },
    /// Send SCPI commands that have no reply, in order.
    Send { commands: Vec<String> },
    /// Print the waveform header (timebase, channels, trigger...).
    Header,
    /// Capture the on-screen waveform of every enabled channel.
    Capture {
        #[arg(long, value_enum, default_value_t = Format::Json)]
        format: Format,
        /// Write to this file instead of stdout.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Leave raw ADC codes out of JSON output.
        #[arg(long)]
        no_raw: bool,
    },
    /// Capture and print per-channel statistics only (small output, good for agents).
    Measure,
    /// Capture and draw the waveform to a PNG (the scope cannot send its own screen).
    Render {
        #[arg(short, long, default_value = "ho52.png")]
        out: PathBuf,
        /// Draw a capture saved earlier with `ho52 capture -o FILE.json` instead of capturing.
        #[arg(long)]
        from: Option<PathBuf>,
        #[arg(long, default_value_t = 1200)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
        /// Caption for the top-right corner.
        #[arg(long)]
        title: Option<String>,
    },
    /// Save the scope's screen as a BMP file (firmware V8.6.4 never answers this).
    Screenshot {
        #[arg(short, long, default_value = "ho52-screen.bmp")]
        out: PathBuf,
    },
    /// Start acquisition.
    Run,
    /// Stop (freeze) acquisition.
    Stop,
    /// Run the scope's autoset.
    Auto,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Json,
    Csv,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let pretty = cli.pretty;
    match run(cli) {
        Ok(Some(v)) => {
            print_json(&v, pretty);
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(e) => {
            print_json(&json!({"ok": false, "error": e}), pretty);
            ExitCode::FAILURE
        }
    }
}

fn print_json(v: &Value, pretty: bool) {
    let s = if pretty { serde_json::to_string_pretty(v) } else { serde_json::to_string(v) };
    println!("{}", s.unwrap());
}

fn run(cli: Cli) -> Result<Option<Value>, String> {
    let e = |e: ho52::Error| e.to_string();
    if let Cmd::List = cli.cmd {
        return Ok(Some(json!({"ok": true, "devices": ho52::list().map_err(e)?})));
    }
    if let Cmd::Render { from: Some(path), out, width, height, title } = &cli.cmd {
        let text = std::fs::read_to_string(path).map_err(|x| format!("{}: {x}", path.display()))?;
        let cap: Capture = serde_json::from_str(&text).map_err(|x| format!("{}: {x}", path.display()))?;
        return render_to(&cap, out, *width, *height, title.clone()).map(Some);
    }
    let mut s = Scope::open(cli.serial.as_deref()).map_err(e)?;
    s.set_timeout(Duration::from_millis(cli.timeout_ms));
    let v = match cli.cmd {
        Cmd::List => unreachable!(),
        Cmd::Info => json!({"ok": true, "idn": s.idn().map_err(e)?, "model": s.model().ok()}),
        Cmd::Query { command, data: false } => {
            json!({"ok": true, "command": command, "reply": s.query(&command).map_err(e)?})
        }
        Cmd::Query { command, data: true } => {
            let d = s.query_data(&command).map_err(e)?;
            json!({"ok": true, "command": command, "length": d.len(), "hex": hex(&d)})
        }
        Cmd::Send { commands } => {
            for c in &commands {
                s.send(c).map_err(e)?;
            }
            json!({"ok": true, "sent": commands})
        }
        Cmd::Header => json!({"ok": true, "header": s.screen_header().map_err(e)?}),
        Cmd::Capture { format, out, no_raw } => {
            let cap = s.capture().map_err(e)?;
            let text = match format {
                Format::Csv => cap.to_csv(),
                Format::Json => {
                    let mut v = serde_json::to_value(&cap).unwrap();
                    if no_raw {
                        for c in v["channels"].as_array_mut().unwrap() {
                            c.as_object_mut().unwrap().remove("raw");
                        }
                    }
                    v["ok"] = json!(true);
                    v.to_string()
                }
            };
            match out {
                None => {
                    print!("{text}");
                    if matches!(format, Format::Json) {
                        println!();
                    }
                    return Ok(None);
                }
                Some(p) => {
                    std::fs::write(&p, text).map_err(|x| x.to_string())?;
                    json!({"ok": true, "file": p, "channels": cap.channels.len(),
                           "samples": cap.channels.first().map(|c| c.raw.len())})
                }
            }
        }
        Cmd::Measure => {
            let cap = s.capture().map_err(e)?;
            json!({"ok": true, "dt": cap.dt, "channels": stats(&cap)})
        }
        Cmd::Render { out, width, height, title, .. } => {
            let cap = s.capture().map_err(e)?;
            render_to(&cap, &out, width, height, title)?
        }
        Cmd::Screenshot { out } => {
            let bmp = s.screenshot().map_err(e)?;
            std::fs::write(&out, &bmp).map_err(|x| x.to_string())?;
            json!({"ok": true, "file": out, "bytes": bmp.len()})
        }
        Cmd::Run => s.run().map(|_| json!({"ok": true})).map_err(e)?,
        Cmd::Stop => s.stop().map(|_| json!({"ok": true})).map_err(e)?,
        Cmd::Auto => s.autoset().map(|_| json!({"ok": true})).map_err(e)?,
    };
    Ok(Some(v))
}

fn render_to(cap: &Capture, out: &PathBuf, width: u32, height: u32, title: Option<String>) -> Result<Value, String> {
    let png = ho52::render_png(cap, &ho52::RenderOptions { width, height, title }).map_err(|x| x.to_string())?;
    std::fs::write(out, &png).map_err(|x| format!("{}: {x}", out.display()))?;
    Ok(json!({"ok": true, "file": out, "bytes": png.len(), "channels": stats(cap)}))
}

fn stats(cap: &Capture) -> Vec<Value> {
    cap.channels
        .iter()
        .map(|c| {
            let (vals, unit): (Vec<f64>, &str) = match &c.volts {
                Some(v) => (v.clone(), "V"),
                None => (c.raw.iter().map(|&x| x as f64).collect(), "code"),
            };
            let n = vals.len().max(1) as f64;
            let min = vals.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let mean = vals.iter().sum::<f64>() / n;
            let rms = (vals.iter().map(|x| x * x).sum::<f64>() / n).sqrt();
            // ADC codes at either rail mean the trace is clipped off screen.
            let clipped = c.raw.iter().any(|&x| x <= -127 || x >= 127);
            json!({
                "name": c.name, "unit": unit, "samples": vals.len(),
                "min": min, "max": max, "vpp": max - min, "mean": mean, "rms": rms,
                "volts_per_div": c.volts_per_div, "coupling": c.coupling,
                "frequency_hz": c.frequency_hz, "period_s": c.period_s,
                "clipped": clipped,
            })
        })
        .collect()
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}
