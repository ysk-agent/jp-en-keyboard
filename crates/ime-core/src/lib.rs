//! ime-core: the loosely coupled heart of the personal IME.
//!
//! The core owns only the composition state machine and the idle trigger.
//! It knows nothing about Mozc, Gemini, macOS, or Android: converters and
//! deciders are plugged in through the two traits below and communicate
//! with plain data (strings and scores), never with each other's internals.

use std::fmt;
use std::time::{Duration, Instant};

/// A request to the converter: the kana composition plus the text that was
/// already committed before it (left context). Plain data only.
#[derive(Debug, Clone, PartialEq)]
pub struct ConversionRequest {
    pub kana: String,
    pub left_context: String,
}

/// Converter contract: kana composition -> ranked candidate sentences.
/// Implementations: Mozc bridge, built-in dictionary converter (fallback).
pub trait Converter {
    fn candidates(&mut self, req: &ConversionRequest) -> Result<Vec<String>, ImeError>;
}

impl Converter for Box<dyn Converter> {
    fn candidates(&mut self, req: &ConversionRequest) -> Result<Vec<String>, ImeError> {
        (**self).candidates(req)
    }
}

/// A request to the decider: one shared input text and one choice question
/// whose options are complete candidate sentences.
#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceRequest {
    /// The full state the decision is about: left context + raw input.
    pub state: String,
    pub instructions: String,
    pub options: Vec<String>,
}

/// The decider's answer: the chosen option index and the probability the
/// model assigned to every option (same order as `ChoiceRequest::options`).
#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceAnswer {
    pub index: usize,
    pub probabilities: Vec<f64>,
}

impl ChoiceAnswer {
    pub fn confidence(&self) -> f64 {
        self.probabilities.get(self.index).copied().unwrap_or(0.0)
    }
}

/// Decider contract: choose one option, return probabilities.
/// Implementations: Gemini Decision 1, local/heuristic test doubles.
/// A decider never generates text; it only picks from `options`.
pub trait Decider {
    fn choose(&mut self, req: &ChoiceRequest) -> Result<ChoiceAnswer, ImeError>;
}

impl Decider for Box<dyn Decider> {
    fn choose(&mut self, req: &ChoiceRequest) -> Result<ChoiceAnswer, ImeError> {
        (**self).choose(req)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImeError {
    Converter(String),
    Decider(String),
    Io(String),
}

impl fmt::Display for ImeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImeError::Converter(m) => write!(f, "converter error: {m}"),
            ImeError::Decider(m) => write!(f, "decider error: {m}"),
            ImeError::Io(m) => write!(f, "io error: {m}"),
        }
    }
}
impl std::error::Error for ImeError {}

/// What happened when the idle trigger fired.
#[derive(Debug, Clone, PartialEq)]
pub enum IdleOutcome {
    /// Nothing to convert (empty composition, or already decided).
    NotReady,
    /// The composition changed while the decision was in flight; the
    /// result was discarded and will be re-decided at the next idle point.
    StaleDiscarded,
    /// A conversion was applied to the composition display.
    Applied {
        display: String,
        /// True when a decider made the choice (vs. a single local
        /// candidate that needed no decision).
        decided: bool,
        confidence: Option<f64>,
    },
}

/// The composition state machine. Frontends feed it kana (flick on
/// Android, romaji-converted-to-kana on Mac) and render what it returns.
pub struct Engine {
    kana: String,
    romaji_buffer: String,
    left_context: String,
    display: Option<String>,
    /// Candidate list from the most recent idle decision, in converter
    /// order, with `chosen_index` pointing at the applied display.
    /// Cleared whenever the composition is edited. Shells render this
    /// as the candidate bar; `select_candidate` applies a user tap.
    last_candidates: Vec<String>,
    chosen_index: usize,
    version: u64,
    decided_version: Option<u64>,
    last_input_at: Option<Instant>,
    pub idle_duration: Duration,
    /// Below this decider confidence, the converter's top candidate is
    /// kept instead of the decider's pick (the pick is still recorded).
    pub confidence_threshold: f64,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(Duration::from_millis(1000))
    }
}

impl Engine {
    pub fn new(idle_duration: Duration) -> Self {
        Engine {
            kana: String::new(),
            romaji_buffer: String::new(),
            left_context: String::new(),
            display: None,
            last_candidates: Vec::new(),
            chosen_index: 0,
            version: 0,
            decided_version: None,
            last_input_at: None,
            idle_duration,
            confidence_threshold: 0.5,
        }
    }

    pub fn kana(&self) -> &str {
        &self.kana
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn left_context(&self) -> &str {
        &self.left_context
    }

    /// Replace the left context with the surrounding text the frontend
    /// reports (e.g. after a focus change or cursor move). The current
    /// composition is not affected.
    pub fn set_left_context(&mut self, text: &str) {
        self.left_context = text.to_string();
    }
    /// What the frontend should show: the converted display if the idle
    /// trigger has applied one, otherwise the raw kana composition.
    pub fn display(&self) -> String {
        self.display.clone().unwrap_or_else(|| self.kana.clone())
    }

    /// Candidates from the most recent idle decision (empty until the
    /// first one, and after any composition edit).
    pub fn last_candidates(&self) -> &[String] {
        &self.last_candidates
    }

    /// Index into `last_candidates` of the currently applied display.
    pub fn chosen_index(&self) -> usize {
        self.chosen_index
    }

    /// Apply a user-selected candidate (candidate-bar tap): the display
    /// becomes that candidate and stays decided for this composition
    /// version. Returns false when the index is out of range.
    pub fn select_candidate(&mut self, index: usize) -> bool {
        match self.last_candidates.get(index) {
            Some(candidate) => {
                self.display = Some(candidate.clone());
                self.chosen_index = index;
                self.decided_version = Some(self.version);
                true
            }
            None => false,
        }
    }

    fn clear_candidates(&mut self) {
        self.last_candidates.clear();
        self.chosen_index = 0;
    }

    fn touch(&mut self) {
        self.version += 1;
        self.last_input_at = Some(Instant::now());
    }

    /// Feed kana directly (Android flick input path).
    pub fn push_kana(&mut self, s: &str) {
        self.kana.push_str(s);
        self.clear_candidates();
        self.touch();
    }

    /// Feed one romaji key (Mac physical keyboard path). Returns the kana
    /// committed by this key, if any.
    pub fn push_romaji_key(&mut self, ch: char) -> String {
        self.romaji_buffer.push(ch);
        let (kana, rest) = romaji::drain_kana(&self.romaji_buffer);
        self.romaji_buffer = rest;
        if !kana.is_empty() {
            self.kana.push_str(&kana);
            self.clear_candidates();
            self.touch();
        }
        kana
    }

    /// Flush any pending romaji (e.g. a trailing "n" -> ん) at a boundary.
    pub fn flush_romaji(&mut self) {
        let flushed = romaji::flush(&self.romaji_buffer);
        self.romaji_buffer.clear();
        if !flushed.is_empty() {
            self.kana.push_str(&flushed);
            self.clear_candidates();
            self.touch();
        }
    }

    pub fn backspace(&mut self) {
        self.kana.pop();
        self.display = None;
        self.clear_candidates();
        self.touch();
    }

    /// Discard the current composition without committing it.
    /// Left context is untouched.
    pub fn cancel(&mut self) {
        self.kana.clear();
        self.romaji_buffer.clear();
        self.display = None;
        self.decided_version = None;
        self.clear_candidates();
        self.touch();
    }

    /// Commit the current display: it becomes left context for the next
    /// segment and the composition starts empty.
    pub fn commit(&mut self) -> String {
        let out = self.display();
        self.left_context.push_str(&out);
        self.kana.clear();
        self.romaji_buffer.clear();
        self.display = None;
        self.decided_version = None;
        self.clear_candidates();
        self.touch();
        out
    }

    /// Has input been idle for at least `idle_duration` with an undecided,
    /// non-empty composition?
    pub fn idle_ready(&self, now: Instant) -> bool {
        if self.kana.is_empty() || self.decided_version == Some(self.version) {
            return false;
        }
        match self.last_input_at {
            Some(t) => now.duration_since(t) >= self.idle_duration,
            None => false,
        }
    }

    /// Fire the idle trigger. `snapshot_version` must be the version the
    /// caller observed when the idle period completed; if the composition
    /// has moved on since, the result is discarded as stale.
    pub fn on_idle<C: Converter + ?Sized, D: Decider + ?Sized>(
        &mut self,
        snapshot_version: u64,
        converter: &mut C,
        decider: &mut D,
    ) -> Result<IdleOutcome, ImeError> {
        if self.kana.is_empty() || self.decided_version == Some(self.version) {
            return Ok(IdleOutcome::NotReady);
        }
        let req = ConversionRequest {
            kana: self.kana.clone(),
            left_context: self.left_context.clone(),
        };
        let candidates = converter.candidates(&req)?;
        if candidates.is_empty() {
            return Ok(IdleOutcome::NotReady);
        }
        let (display, decided, confidence, chosen) = if candidates.len() == 1 {
            (candidates[0].clone(), false, None, 0)
        } else {
            let choice_req = ChoiceRequest {
                state: format!("{}{}", self.left_context, self.kana),
                instructions:
                    "次の文のうち、文脈に合った正しい漢字表記の文はどれですか。"
                        .to_string(),
                options: candidates.clone(),
            };
            let answer = decider.choose(&choice_req)?;
            let conf = answer.confidence();
            if conf >= self.confidence_threshold {
                (candidates[answer.index].clone(), true, Some(conf), answer.index)
            } else {
                // Low confidence: keep the converter's top candidate.
                (candidates[0].clone(), true, Some(conf), 0)
            }
        };
        if self.version != snapshot_version {
            return Ok(IdleOutcome::StaleDiscarded);
        }
        self.display = Some(display.clone());
        self.decided_version = Some(self.version);
        self.last_candidates = candidates;
        self.chosen_index = chosen;
        Ok(IdleOutcome::Applied {
            display,
            decided,
            confidence,
        })
    }
}

/// Minimal romaji -> kana conversion (Mac input path and CLI simulation).
/// Handles the standard Hepburn table, doubled consonants (small っ),
/// and ん rules. This is input transcription only; it is not the
/// kana-kanji converter.
pub mod romaji {
    /// Drain as much complete kana as possible from the front of `buf`,
    /// returning (kana, remaining romaji).
    pub fn drain_kana(buf: &str) -> (String, String) {
        let mut out = String::new();
        let mut rest = buf;
        loop {
            match step(rest) {
                Step::Kana(kana, consumed) => {
                    out.push_str(kana);
                    rest = &rest[consumed..];
                }
                Step::Wait => break,
            }
        }
        (out, rest.to_string())
    }

    /// Flush at a boundary: a trailing lone "n" becomes ん, other
    /// incomplete fragments pass through unchanged.
    pub fn flush(buf: &str) -> String {
        if buf == "n" {
            return "ん".to_string();
        }
        buf.to_string()
    }

    enum Step {
        Kana(&'static str, usize),
        Wait,
    }

    fn step(s: &str) -> Step {
        if s.is_empty() {
            return Step::Wait;
        }
        let b = s.as_bytes();
        // Small っ: doubled consonant (not n, not a vowel).
        if b.len() >= 2 && b[0] == b[1] && is_consonant(b[0]) && b[0] != b'n' {
            return Step::Kana("っ", 1);
        }
        // ん: "nn", or "n" followed by a non-vowel, non-y consonant.
        if b[0] == b'n' {
            if b.len() >= 2 {
                if b[1] == b'n' {
                    return Step::Kana("ん", 2);
                }
                if !is_vowel(b[1]) && b[1] != b'y' {
                    return Step::Kana("ん", 1);
                }
            } else {
                return Step::Wait;
            }
        }
        for len in (1..=3usize).rev() {
            if s.len() >= len {
                if let Some(kana) = table(&s[..len]) {
                    return Step::Kana(kana, len);
                }
            }
        }
        // Could still become a kana with more input (e.g. "k", "sh").
        if is_prefix(s) {
            return Step::Wait;
        }
        // Unknown character (digit, symbol): pass through as-is.
        let ch_len = s.chars().next().unwrap().len_utf8();
        // Leak is avoided by returning a static-like via table fallback:
        // pass-through uses a thread-local is overkill; use 'other' map.
        match other_char(&s[..ch_len]) {
            Some(k) => Step::Kana(k, ch_len),
            None => Step::Wait,
        }
    }

    fn is_consonant(c: u8) -> bool {
        c.is_ascii_alphabetic() && !is_vowel(c)
    }
    fn is_vowel(c: u8) -> bool {
        matches!(c, b'a' | b'i' | b'u' | b'e' | b'o')
    }
    fn is_prefix(s: &str) -> bool {
        const PREFIXES: &[&str] = &[
            "k", "s", "t", "n", "h", "m", "y", "r", "w", "g", "z", "d", "b", "p", "c", "f", "j",
            "sh", "ch", "ts", "ky", "sy", "ty", "ny", "hy", "my", "ry", "gy", "zy", "dy", "by",
            "py", "cy", "jy",
        ];
        PREFIXES.contains(&s)
    }
    fn other_char(s: &str) -> Option<&'static str> {
        match s {
            "-" => Some("ー"),
            "," => Some("、"),
            "." => Some("。"),
            _ => None,
        }
    }
    fn table(s: &str) -> Option<&'static str> {
        Some(match s {
            "a" => "あ", "i" => "い", "u" => "う", "e" => "え", "o" => "お",
            "ka" => "か", "ki" => "き", "ku" => "く", "ke" => "け", "ko" => "こ",
            "sa" => "さ", "shi" => "し", "si" => "し", "su" => "す", "se" => "せ", "so" => "そ",
            "ta" => "た", "chi" => "ち", "ti" => "ち", "tsu" => "つ", "tu" => "つ",
            "te" => "て", "to" => "と",
            "na" => "な", "ni" => "に", "nu" => "ぬ", "ne" => "ね", "no" => "の",
            "ha" => "は", "hi" => "ひ", "fu" => "ふ", "hu" => "ふ", "he" => "へ", "ho" => "ほ",
            "ma" => "ま", "mi" => "み", "mu" => "む", "me" => "め", "mo" => "も",
            "ya" => "や", "yu" => "ゆ", "yo" => "よ",
            "ra" => "ら", "ri" => "り", "ru" => "る", "re" => "れ", "ro" => "ろ",
            "wa" => "わ", "wo" => "を",
            "ga" => "が", "gi" => "ぎ", "gu" => "ぐ", "ge" => "げ", "go" => "ご",
            "za" => "ざ", "ji" => "じ", "zi" => "じ", "zu" => "ず", "ze" => "ぜ", "zo" => "ぞ",
            "da" => "だ", "di" => "ぢ", "du" => "づ", "de" => "で", "do" => "ど",
            "ba" => "ば", "bi" => "び", "bu" => "ぶ", "be" => "べ", "bo" => "ぼ",
            "pa" => "ぱ", "pi" => "ぴ", "pu" => "ぷ", "pe" => "ぺ", "po" => "ぽ",
            "kya" => "きゃ", "kyu" => "きゅ", "kyo" => "きょ",
            "sha" => "しゃ", "shu" => "しゅ", "sho" => "しょ",
            "sya" => "しゃ", "syu" => "しゅ", "syo" => "しょ",
            "cha" => "ちゃ", "chu" => "ちゅ", "cho" => "ちょ",
            "tya" => "ちゃ", "tyu" => "ちゅ", "tyo" => "ちょ",
            "nya" => "にゃ", "nyu" => "にゅ", "nyo" => "にょ",
            "hya" => "ひゃ", "hyu" => "ひゅ", "hyo" => "ひょ",
            "mya" => "みゃ", "myu" => "みゅ", "myo" => "みょ",
            "rya" => "りゃ", "ryu" => "りゅ", "ryo" => "りょ",
            "gya" => "ぎゃ", "gyu" => "ぎゅ", "gyo" => "ぎょ",
            "ja" => "じゃ", "ju" => "じゅ", "jo" => "じょ",
            "jya" => "じゃ", "jyu" => "じゅ", "jyo" => "じょ",
            "bya" => "びゃ", "byu" => "びゅ", "byo" => "びょ",
            "pya" => "ぴゃ", "pyu" => "ぴゅ", "pyo" => "ぴょ",
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedConverter(Vec<String>);
    impl Converter for FixedConverter {
        fn candidates(&mut self, _req: &ConversionRequest) -> Result<Vec<String>, ImeError> {
            Ok(self.0.clone())
        }
    }
    struct FixedDecider(usize, f64);
    impl Decider for FixedDecider {
        fn choose(&mut self, req: &ChoiceRequest) -> Result<ChoiceAnswer, ImeError> {
            let mut probs = vec![0.0; req.options.len()];
            probs[self.0] = self.1;
            Ok(ChoiceAnswer { index: self.0, probabilities: probs })
        }
    }

    #[test]
    fn romaji_to_kana() {
        let mut e = Engine::default();
        for ch in "karehasuugakugatokuida".chars() {
            e.push_romaji_key(ch);
        }
        assert_eq!(e.kana(), "かれはすうがくがとくいだ");
    }

    #[test]
    fn idle_applies_deciders_pick() {
        let mut e = Engine::new(Duration::from_millis(1000));
        e.push_kana("かれはすうがくがとくいだ");
        let v = e.version();
        let mut conv = FixedConverter(vec![
            "彼は数学が特異だ".to_string(),
            "彼は数学が得意だ".to_string(),
        ]);
        let mut dec = FixedDecider(1, 0.92);
        let out = e.on_idle(v, &mut conv, &mut dec).unwrap();
        assert_eq!(
            out,
            IdleOutcome::Applied {
                display: "彼は数学が得意だ".to_string(),
                decided: true,
                confidence: Some(0.92),
            }
        );
        assert_eq!(e.display(), "彼は数学が得意だ");
    }

    #[test]
    fn low_confidence_keeps_converter_top() {
        let mut e = Engine::new(Duration::from_millis(1000));
        e.push_kana("ほしょう");
        let v = e.version();
        let mut conv = FixedConverter(vec!["保証".into(), "補償".into(), "保障".into()]);
        let mut dec = FixedDecider(1, 0.4);
        let out = e.on_idle(v, &mut conv, &mut dec).unwrap();
        match out {
            IdleOutcome::Applied { display, .. } => assert_eq!(display, "保証"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn select_candidate_applies_tapped_candidate() {
        let mut e = Engine::new(Duration::from_millis(1000));
        e.push_kana("とくい");
        let v = e.version();
        let mut conv = FixedConverter(vec!["得意".into(), "特異".into()]);
        let mut dec = FixedDecider(0, 0.9);
        e.on_idle(v, &mut conv, &mut dec).unwrap();
        assert_eq!(e.last_candidates().len(), 2);
        assert_eq!(e.chosen_index(), 0);
        assert!(e.select_candidate(1));
        assert_eq!(e.display(), "特異");
        assert_eq!(e.chosen_index(), 1);
        assert!(!e.select_candidate(5));
        // Editing the composition clears the candidate list.
        e.push_kana("だ");
        assert!(e.last_candidates().is_empty());
    }

    #[test]
    fn stale_result_is_discarded() {
        let mut e = Engine::new(Duration::from_millis(1000));
        e.push_kana("とくい");
        let v = e.version();
        e.push_kana("だ"); // composition moved on after the snapshot
        let mut conv = FixedConverter(vec!["得意だ".into(), "特異だ".into()]);
        let mut dec = FixedDecider(0, 0.99);
        let out = e.on_idle(v, &mut conv, &mut dec).unwrap();
        assert_eq!(out, IdleOutcome::StaleDiscarded);
    }
}
