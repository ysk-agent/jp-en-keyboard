//! ime-cli v0.0.1 — the first frontend for the personal IME.
//!
//! It is a terminal frontend standing in for the future Mac/Android
//! shells: it feeds the shared Rust core either romaji keys (Mac path)
//! or kana directly (Android flick path), waits for the idle trigger
//! (default 1000 ms, `--idle-ms` to change), and prints every state
//! transition so the pipeline can be watched end to end.
//!
//! Usage:
//!   ime-cli demo [--converter builtin|mozc] [--decider heuristic|first|gemini] [--idle-ms N]
//!   ime-cli convert <kana> [--converter ...] [--decider ...]
//!   ime-cli repl    (type romaji lines; empty line commits; Ctrl-D ends)

use ime_adapters::{
    BuiltinConverter, FirstChoiceDecider, GeminiDecider, HeuristicDecider, MozcBridgeConverter,
};
use ime_core::{Converter, Decider, Engine, IdleOutcome};
use std::io::BufRead;
use std::time::{Duration, Instant};

enum Conv {
    Builtin(BuiltinConverter),
    Mozc(MozcBridgeConverter),
}
impl Converter for Conv {
    fn candidates(
        &mut self,
        req: &ime_core::ConversionRequest,
    ) -> Result<Vec<String>, ime_core::ImeError> {
        match self {
            Conv::Builtin(c) => c.candidates(req),
            Conv::Mozc(c) => c.candidates(req),
        }
    }
}

enum Dec {
    Heuristic(HeuristicDecider),
    First(FirstChoiceDecider),
    Gemini(GeminiDecider),
}
impl Decider for Dec {
    fn choose(
        &mut self,
        req: &ime_core::ChoiceRequest,
    ) -> Result<ime_core::ChoiceAnswer, ime_core::ImeError> {
        match self {
            Dec::Heuristic(d) => d.choose(req),
            Dec::First(d) => d.choose(req),
            Dec::Gemini(d) => d.choose(req),
        }
    }
}

struct Opts {
    converter: String,
    decider: String,
    idle_ms: u64,
}

fn parse_opts(args: &[String]) -> Opts {
    let mut o = Opts {
        converter: "builtin".into(),
        decider: "heuristic".into(),
        idle_ms: 1000,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--converter" => {
                o.converter = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--decider" => {
                o.decider = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--idle-ms" => {
                o.idle_ms = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(1000);
                i += 2;
            }
            _ => i += 1,
        }
    }
    o
}

fn build_converter(name: &str) -> Conv {
    match name {
        "mozc" => match MozcBridgeConverter::from_env() {
            Some(c) => Conv::Mozc(c),
            None => {
                eprintln!(
                    "IME_MOZC_BRIDGE is not set; falling back to the built-in converter.\n\
                     Set it e.g. to: <venv>/bin/python <repo>/bridges/mozc_bridge.py"
                );
                Conv::Builtin(BuiltinConverter::default())
            }
        },
        _ => Conv::Builtin(BuiltinConverter::default()),
    }
}

fn build_decider(name: &str) -> Dec {
    match name {
        "gemini" => match GeminiDecider::from_env() {
            Some(d) => Dec::Gemini(d),
            None => {
                eprintln!(
                    "GEMINI_API_KEY is not set; falling back to the heuristic decider (test double)."
                );
                Dec::Heuristic(HeuristicDecider::default())
            }
        },
        "first" => Dec::First(FirstChoiceDecider),
        _ => Dec::Heuristic(HeuristicDecider::default()),
    }
}

/// Simulate typing `romaji` key by key, then let the idle trigger fire.
fn type_and_idle(engine: &mut Engine, conv: &mut Conv, dec: &mut Dec, romaji: &str) {
    for ch in romaji.chars() {
        engine.push_romaji_key(ch);
    }
    engine.flush_romaji();
    println!("  typed romaji: {romaji}");
    println!("  composition (kana): {}", engine.kana());
    fire_idle(engine, conv, dec);
}

fn fire_idle(engine: &mut Engine, conv: &mut Conv, dec: &mut Dec) {
    // In the CLI we fast-forward the clock: readiness uses the real
    // timer in frontends; here we assert the idle period has passed by
    // checking with a far-future instant.
    let far = Instant::now() + engine.idle_duration + Duration::from_millis(1);
    if !engine.idle_ready(far) {
        println!("  idle: not ready");
        return;
    }
    let v = engine.version();
    match engine.on_idle(v, conv, dec) {
        Ok(IdleOutcome::Applied {
            display,
            decided,
            confidence,
        }) => {
            println!(
                "  idle>{}ms -> applied: {} (decided={}, confidence={})",
                engine.idle_duration.as_millis(),
                display,
                decided,
                confidence
                    .map(|c| format!("{c:.2}"))
                    .unwrap_or_else(|| "-".into())
            );
        }
        Ok(other) => println!("  idle -> {other:?}"),
        Err(e) => println!("  idle -> error: {e}"),
    }
}

fn demo(opts: &Opts) {
    let mut conv = build_converter(&opts.converter);
    let mut dec = build_decider(&opts.decider);
    let mut engine = Engine::new(Duration::from_millis(opts.idle_ms));
    println!(
        "ime-cli v{} demo (converter={}, decider={}, idle={}ms)",
        env!("CARGO_PKG_VERSION"),
        opts.converter,
        opts.decider,
        opts.idle_ms
    );

    println!("[1] ability context: suugaku + tokui should become 得意");
    type_and_idle(&mut engine, &mut conv, &mut dec, "karehasuugakugatokuida");
    println!("  commit: {}", engine.commit());

    println!("[2] viewpoint context: tokui + shiten should become 特異");
    type_and_idle(&mut engine, &mut conv, &mut dec, "tokuinishitengaaru");
    println!("  commit: {}", engine.commit());

    println!("[3] plain sentence");
    type_and_idle(&mut engine, &mut conv, &mut dec, "watashihagakkouheiku");
    println!("  commit: {}", engine.commit());
    println!("full text: {}", engine.left_context());
}

fn convert_once(opts: &Opts, kana: &str) {
    let mut conv = build_converter(&opts.converter);
    let mut dec = build_decider(&opts.decider);
    let mut engine = Engine::new(Duration::from_millis(opts.idle_ms));
    engine.push_kana(kana);
    fire_idle(&mut engine, &mut conv, &mut dec);
    println!("result: {}", engine.display());
}

fn repl(opts: &Opts) {
    let mut conv = build_converter(&opts.converter);
    let mut dec = build_decider(&opts.decider);
    let mut engine = Engine::new(Duration::from_millis(opts.idle_ms));
    println!("ime-cli repl: type romaji lines; empty line commits; Ctrl-D ends.");
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.is_empty() {
            println!("commit: {}", engine.commit());
            continue;
        }
        for ch in line.chars() {
            engine.push_romaji_key(ch);
        }
        engine.flush_romaji();
        fire_idle(&mut engine, &mut conv, &mut dec);
        println!("display: {}", engine.display());
    }
    println!("full text: {}", engine.left_context());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("demo");
    let opts = parse_opts(&args);
    match cmd {
        "demo" => demo(&opts),
        "convert" => {
            let kana = args.get(1).map(|s| s.as_str()).unwrap_or("");
            convert_once(&opts, kana)
        }
        "repl" => repl(&opts),
        "--version" | "-V" => println!("ime-cli {}", env!("CARGO_PKG_VERSION")),
        other => {
            eprintln!("unknown command: {other}");
            eprintln!("usage: ime-cli [demo|convert <kana>|repl] [--converter builtin|mozc] [--decider heuristic|first|gemini] [--idle-ms N]");
            std::process::exit(2);
        }
    }
}
