//! UniFFI boundary between the platform shells (Swift/InputMethodKit on
//! Mac, Kotlin/InputMethodService on Android) and the shared Rust core.
//!
//! Design (plans/shared_components_design.md): the shell owns the
//! `ImeEngine` handle, feeds it abstract ops, and receives events
//! through the `EngineEvents` callback. A dedicated worker thread owns
//! the core `Engine` plus the converter/decider adapters, so the
//! decider's blocking HTTP call never touches a UI thread and the core
//! itself stays synchronous and single-threaded.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ime_adapters::{
    BuiltinConverter, DictConverter, FirstChoiceDecider, GeminiDecider, HeuristicDecider,
    MozcBridgeConverter,
};
use ime_core::{Converter, Decider, Engine, IdleOutcome};

uniffi::setup_scaffolding!();

#[derive(uniffi::Enum)]
pub enum ConverterKind {
    Builtin,
    MozcBridge,
    /// TSV dictionary converter (see DictConverter in ime-adapters).
    /// The Android path: the Mozc bridge process cannot run there.
    Dict,
}

#[derive(uniffi::Enum)]
pub enum DeciderKind {
    First,
    Heuristic,
    Gemini,
}

#[derive(uniffi::Record)]
pub struct EngineConfig {
    pub idle_ms: u64,
    pub converter: ConverterKind,
    /// Command line for the Mozc bridge process, split on whitespace.
    /// Used only when `converter` is MozcBridge.
    pub mozc_bridge_command: Option<String>,
    /// Path to the reading -> surfaces TSV dictionary file.
    /// Used only when `converter` is Dict; the shell copies its
    /// bundled dictionary asset to a readable path and passes it here.
    pub dict_path: Option<String>,
    pub decider: DeciderKind,
    /// Gemini API key, supplied by the shell from its platform secret
    /// store at engine creation. Never persisted by the core.
    /// Used only when `decider` is Gemini.
    pub gemini_api_key: Option<String>,
    pub confidence_threshold: f64,
}

#[derive(uniffi::Enum)]
pub enum Op {
    /// Feed kana directly (Android flick path).
    PushKana { text: String },
    /// Feed romaji keys (Mac physical keyboard path).
    PushRomaji { text: String },
    Backspace,
    FlushRomaji,
    /// Apply the candidate at this index of the last candidate list
    /// (candidate-bar tap in the shell).
    SelectCandidate { index: u32 },
    Commit,
    Cancel,
    SetLeftContext { text: String },
}

/// Events delivered to the shell. Callbacks arrive on the worker
/// thread; the shell marshals them to its UI thread itself.
#[uniffi::export(callback_interface)]
pub trait EngineEvents: Send + Sync {
    /// The composition display changed. `decided` is true when a
    /// decider (or the single-candidate path) produced the display;
    /// `confidence` carries the decider probability when there is one.
    fn on_display(&self, display: String, decided: bool, confidence: Option<f64>);
    /// The candidate list changed (candidate bar in the shell).
    /// `chosen` indexes the candidate currently applied as the
    /// display. An empty list means no decision is pending.
    fn on_candidates(&self, candidates: Vec<String>, chosen: u32);
    /// A segment was committed; the text also became left context.
    fn on_commit(&self, text: String);
    /// The decider failed (offline, quota, error). The composition
    /// silently keeps the converter's local ranking.
    fn on_decider_error(&self, message: String);
}

enum WorkerMsg {
    Op(Op),
    Stop,
}

#[derive(uniffi::Object)]
pub struct ImeEngine {
    tx: Mutex<Option<Sender<WorkerMsg>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

#[uniffi::export]
impl ImeEngine {
    #[uniffi::constructor]
    pub fn new(config: EngineConfig, events: Box<dyn EngineEvents>) -> Arc<Self> {
        let (tx, rx) = channel::<WorkerMsg>();
        let worker = std::thread::spawn(move || run_worker(config, rx, events));
        Arc::new(ImeEngine {
            tx: Mutex::new(Some(tx)),
            worker: Mutex::new(Some(worker)),
        })
    }

    /// Enqueue one op. Non-blocking; safe to call from any thread.
    pub fn handle_op(&self, op: Op) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(WorkerMsg::Op(op));
        }
    }

    /// Stop the worker thread and release the adapters.
    pub fn shutdown(&self) {
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(WorkerMsg::Stop);
        }
        if let Some(handle) = self.worker.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

fn run_worker(config: EngineConfig, rx: Receiver<WorkerMsg>, events: Box<dyn EngineEvents>) {
    let mut engine = Engine::new(Duration::from_millis(config.idle_ms.max(50)));
    engine.confidence_threshold = config.confidence_threshold;

    // The converter/decider pair is fixed at creation; swapping either
    // means creating a new engine (loose coupling at the shell level).
    let mut converter: Box<dyn Converter> = match config.converter {
        ConverterKind::Builtin => Box::new(BuiltinConverter::default()),
        ConverterKind::MozcBridge => {
            let cmd: Vec<String> = config
                .mozc_bridge_command
                .as_deref()
                .unwrap_or("")
                .split_whitespace()
                .map(str::to_string)
                .collect();
            if cmd.is_empty() {
                Box::new(BuiltinConverter::default())
            } else {
                Box::new(MozcBridgeConverter::new(cmd))
            }
        }
        ConverterKind::Dict => match config.dict_path.as_deref() {
            Some(path) => match DictConverter::from_tsv_path(path) {
                Ok(dict) => Box::new(dict),
                Err(_) => Box::new(BuiltinConverter::default()),
            },
            None => Box::new(BuiltinConverter::default()),
        },
    };
    let mut decider: Box<dyn Decider> = match config.decider {
        DeciderKind::First => Box::new(FirstChoiceDecider),
        DeciderKind::Heuristic => Box::new(HeuristicDecider::default()),
        DeciderKind::Gemini => match config.gemini_api_key.clone() {
            Some(api_key) => Box::new(GeminiDecider {
                api_key,
                base_url: "https://generativelanguage.googleapis.com".to_string(),
                model: "gemini-decision-1".to_string(),
                timeout_secs: 5,
            }),
            None => Box::new(FirstChoiceDecider),
        },
    };

    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(WorkerMsg::Stop) => break,
            Ok(WorkerMsg::Op(op)) => apply_op(&mut engine, op, &*events),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if engine.idle_ready(Instant::now()) {
            let snapshot = engine.version();
            match engine.on_idle(snapshot, &mut *converter, &mut *decider) {
                Ok(IdleOutcome::Applied {
                    display,
                    decided,
                    confidence,
                }) => {
                    events.on_display(display, decided, confidence);
                    events.on_candidates(
                        engine.last_candidates().to_vec(),
                        engine.chosen_index() as u32,
                    );
                }
                Ok(_) => {}
                Err(e) => events.on_decider_error(e.to_string()),
            }
        }
    }
}

fn apply_op(engine: &mut Engine, op: Op, events: &dyn EngineEvents) {
    match op {
        Op::PushKana { text } => {
            engine.push_kana(&text);
            events.on_display(engine.display(), false, None);
        }
        Op::PushRomaji { text } => {
            for ch in text.chars() {
                engine.push_romaji_key(ch);
            }
            events.on_display(engine.display(), false, None);
        }
        Op::Backspace => {
            engine.backspace();
            events.on_display(engine.display(), false, None);
        }
        Op::FlushRomaji => {
            engine.flush_romaji();
            events.on_display(engine.display(), false, None);
        }
        Op::SelectCandidate { index } => {
            if engine.select_candidate(index as usize) {
                events.on_display(engine.display(), true, None);
            }
        }
        Op::Commit => {
            let text = engine.commit();
            events.on_commit(text);
            events.on_display(engine.display(), false, None);
        }
        Op::Cancel => {
            engine.cancel();
            events.on_display(engine.display(), false, None);
        }
        Op::SetLeftContext { text } => {
            engine.set_left_context(&text);
            return;
        }
    }
    // Keep the shell's candidate bar in sync: composition edits clear
    // the list in the core, selection moves `chosen`, commit/cancel
    // empty it.
    events.on_candidates(
        engine.last_candidates().to_vec(),
        engine.chosen_index() as u32,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    #[derive(Default)]
    struct Recorder {
        displays: StdMutex<Vec<(String, bool, Option<f64>)>>,
        commits: StdMutex<Vec<String>>,
        candidates: StdMutex<Vec<(Vec<String>, u32)>>,
    }
    impl EngineEvents for Recorder {
        fn on_display(&self, display: String, decided: bool, confidence: Option<f64>) {
            self.displays.lock().unwrap().push((display, decided, confidence));
        }
        fn on_candidates(&self, candidates: Vec<String>, chosen: u32) {
            self.candidates.lock().unwrap().push((candidates, chosen));
        }
        fn on_commit(&self, text: String) {
            self.commits.lock().unwrap().push(text);
        }
        fn on_decider_error(&self, _message: String) {}
    }

    #[test]
    fn romaji_input_converts_on_idle_and_commits() {
        let recorder = Arc::new(Recorder::default());
        let engine = ImeEngine::new(
            EngineConfig {
                idle_ms: 100,
                converter: ConverterKind::Builtin,
                mozc_bridge_command: None,
                dict_path: None,
                decider: DeciderKind::Heuristic,
                gemini_api_key: None,
                confidence_threshold: 0.5,
            },
            Box::new(RecorderProxy(recorder.clone())),
        );
        engine.handle_op(Op::PushRomaji {
            text: "karehasuugakugatokuida".to_string(),
        });
        std::thread::sleep(Duration::from_millis(600));
        let displays = recorder.displays.lock().unwrap();
        assert!(
            displays.iter().any(|(d, decided, _)| d == "彼は数学が得意だ" && *decided),
            "displays: {displays:?}"
        );
        drop(displays);
        // The candidate bar received the decided list with a chosen index.
        let cands = recorder.candidates.lock().unwrap();
        assert!(
            cands.iter().any(|(list, _)| list.iter().any(|c| c == "彼は数学が得意だ")),
            "candidates: {cands:?}"
        );
        drop(cands);
        engine.handle_op(Op::Commit);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(recorder.commits.lock().unwrap().as_slice(), ["彼は数学が得意だ"]);
        engine.shutdown();
    }

    struct RecorderProxy(Arc<Recorder>);
    impl EngineEvents for RecorderProxy {
        fn on_display(&self, d: String, decided: bool, c: Option<f64>) {
            self.0.on_display(d, decided, c)
        }
        fn on_candidates(&self, candidates: Vec<String>, chosen: u32) {
            self.0.on_candidates(candidates, chosen)
        }
        fn on_commit(&self, t: String) {
            self.0.on_commit(t)
        }
        fn on_decider_error(&self, m: String) {
            self.0.on_decider_error(m)
        }
    }
}
