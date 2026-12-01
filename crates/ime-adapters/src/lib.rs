//! ime-adapters: concrete Converter / Decider implementations.
//! Each adapter is independent; the core only sees the traits in ime-core.

use ime_core::{ChoiceAnswer, ChoiceRequest, ConversionRequest, Converter, Decider, ImeError};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

// ---------------------------------------------------------------------------
// Built-in dictionary converter (fallback / tests / offline demo)
// ---------------------------------------------------------------------------

/// A small Viterbi-style segmenter over a built-in lexicon. It exists so
/// the pipeline runs end-to-end with no external process, and as the
/// offline fallback. The product converter is Mozc (see MozcBridgeConverter).
pub struct BuiltinConverter {
    lexicon: HashMap<String, Vec<String>>,
}

impl Default for BuiltinConverter {
    fn default() -> Self {
        let entries: &[(&str, &[&str])] = &[
            ("わたし", &["私"]),
            ("かれ", &["彼"]),
            ("は", &["は"]),
            ("が", &["が"]),
            ("を", &["を"]),
            ("へ", &["へ"]),
            ("に", &["に"]),
            ("だ", &["だ"]),
            ("です", &["です"]),
            ("ます", &["ます"]),
            ("がっこう", &["学校"]),
            ("すうがく", &["数学"]),
            ("きょう", &["今日"]),
            ("てんき", &["天気"]),
            ("いく", &["行く"]),
            ("ある", &["ある"]),
            ("してん", &["視点"]),
            ("せいしつ", &["性質"]),
            ("とくい", &["得意", "特異"]),
            ("ほしょう", &["保証", "補償", "保障"]),
            ("きかい", &["機械", "機会"]),
            ("かてい", &["家庭", "課程", "過程", "仮定"]),
            ("あめ", &["雨", "飴"]),
            ("ふる", &["降る"]),
            ("なめる", &["なめる"]),
            ("こども", &["子供"]),
            ("そら", &["空"]),
            ("くもって", &["曇って"]),
        ];
        let mut lexicon = HashMap::new();
        for (reading, surfaces) in entries {
            lexicon.insert(
                reading.to_string(),
                surfaces.iter().map(|s| s.to_string()).collect(),
            );
        }
        BuiltinConverter { lexicon }
    }
}

impl BuiltinConverter {
    fn to_lexicon(&self) -> LexiconConverter {
        LexiconConverter {
            lexicon: self.lexicon.clone(),
            max_reading_len: 5,
            max_candidates: 6,
        }
    }
}

impl Converter for BuiltinConverter {
    fn candidates(&mut self, req: &ConversionRequest) -> Result<Vec<String>, ImeError> {
        self.to_lexicon().candidates(req)
    }
}

/// Greedy longest-match segmentation over a reading -> surfaces
/// lexicon, plus per-segment variant generation. Shared by the
/// built-in demo converter and the TSV dictionary converter.
pub struct LexiconConverter {
    lexicon: HashMap<String, Vec<String>>,
    max_reading_len: usize,
    max_candidates: usize,
}

impl LexiconConverter {
    /// Best segmentation as (reading, surfaces) segments; unknown runs
    /// pass through as kana segments of length 1.
    fn segment(&self, kana: &str) -> Vec<(String, Vec<String>)> {
        let chars: Vec<char> = kana.chars().collect();
        let mut segs = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let mut matched: Option<(usize, Vec<String>)> = None;
            for len in (1..=(chars.len() - i).min(self.max_reading_len)).rev() {
                let cand: String = chars[i..i + len].iter().collect();
                if let Some(surfaces) = self.lexicon.get(&cand) {
                    matched = Some((len, surfaces.clone()));
                    break;
                }
            }
            match matched {
                Some((len, surfaces)) => {
                    let reading: String = chars[i..i + len].iter().collect();
                    segs.push((reading, surfaces));
                    i += len;
                }
                None => {
                    let ch = chars[i].to_string();
                    segs.push((ch.clone(), vec![ch]));
                    i += 1;
                }
            }
        }
        segs
    }
}

impl Converter for LexiconConverter {
    fn candidates(&mut self, req: &ConversionRequest) -> Result<Vec<String>, ImeError> {
        let segs = self.segment(&req.kana);
        let base: String = segs.iter().map(|(_, s)| s[0].clone()).collect();
        let mut out = vec![base];
        // Variants: swap one ambiguous segment at a time to its other
        // surfaces, so the decider sees complete alternative sentences.
        for (idx, (_, surfaces)) in segs.iter().enumerate() {
            for alt in surfaces.iter().skip(1) {
                let variant: String = segs
                    .iter()
                    .enumerate()
                    .map(|(j, (_, s))| {
                        if j == idx {
                            alt.clone()
                        } else {
                            s[0].clone()
                        }
                    })
                    .collect();
                if !out.contains(&variant) {
                    out.push(variant);
                }
            }
        }
        Ok(out.into_iter().take(self.max_candidates).collect())
    }
}

// ---------------------------------------------------------------------------
// TSV dictionary converter (Android product path)
// ---------------------------------------------------------------------------

/// Converter over a reading -> surfaces TSV dictionary generated from
/// Mozc's dictionary data (tools/gen_dict.py). The TSV is the loose
/// coupling contract: one line per reading,
/// `reading<TAB>surface1|surface2|...`, surfaces in rank order.
/// This is the converter the Android shell uses, since the Mozc bridge
/// process cannot run on Android.
pub struct DictConverter {
    inner: LexiconConverter,
}

impl DictConverter {
    pub fn from_tsv_path(path: &str) -> Result<Self, ImeError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ImeError::Converter(format!("read dict {path}: {e}")))?;
        Self::from_tsv_str(&text)
    }

    pub fn from_tsv_str(text: &str) -> Result<Self, ImeError> {
        let mut lexicon: HashMap<String, Vec<String>> = HashMap::new();
        let mut max_reading_len = 1usize;
        for line in text.lines() {
            let Some((reading, surfaces)) = line.split_once('\t') else {
                continue;
            };
            let surfaces: Vec<String> =
                surfaces.split('|').map(|s| s.to_string()).collect();
            if reading.is_empty() || surfaces.is_empty() {
                continue;
            }
            max_reading_len = max_reading_len.max(reading.chars().count());
            lexicon.insert(reading.to_string(), surfaces);
        }
        if lexicon.is_empty() {
            return Err(ImeError::Converter("empty dictionary".to_string()));
        }
        Ok(DictConverter {
            inner: LexiconConverter {
                lexicon,
                max_reading_len: max_reading_len.min(16),
                max_candidates: 8,
            },
        })
    }

    pub fn reading_count(&self) -> usize {
        self.inner.lexicon.len()
    }
}

impl Converter for DictConverter {
    fn candidates(&mut self, req: &ConversionRequest) -> Result<Vec<String>, ImeError> {
        self.inner.candidates(req)
    }
}

// ---------------------------------------------------------------------------
// Mozc bridge converter (external process, JSON Lines)
// ---------------------------------------------------------------------------

/// Converter backed by an external Mozc bridge process
/// (`bridges/mozc_bridge.py`, mozcpy). The bridge is spawned lazily and
/// respawned once on failure. This is the "Mozc for now" product path:
/// the process boundary is the loose-coupling contract.
pub struct MozcBridgeConverter {
    command: Vec<String>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    pub n_best: usize,
}

impl MozcBridgeConverter {
    pub fn new(command: Vec<String>) -> Self {
        MozcBridgeConverter {
            command,
            child: None,
            stdin: None,
            stdout: None,
            n_best: 8,
        }
    }

    /// Default command from the IME_MOZC_BRIDGE env var (shell-split on
    /// spaces), e.g. "/path/.venv/bin/python /path/bridges/mozc_bridge.py".
    pub fn from_env() -> Option<Self> {
        let cmd = std::env::var("IME_MOZC_BRIDGE").ok()?;
        let parts: Vec<String> = cmd.split_whitespace().map(|s| s.to_string()).collect();
        if parts.is_empty() {
            None
        } else {
            Some(Self::new(parts))
        }
    }

    fn ensure_spawned(&mut self) -> Result<(), ImeError> {
        if self.child.is_some() {
            return Ok(());
        }
        let mut child = Command::new(&self.command[0])
            .args(&self.command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| ImeError::Converter(format!("spawn mozc bridge: {e}")))?;
        self.stdin = child.stdin.take();
        self.stdout = child.stdout.take().map(BufReader::new);
        self.child = Some(child);
        Ok(())
    }

    fn roundtrip(&mut self, req: &ConversionRequest) -> Result<Vec<String>, ImeError> {
        self.ensure_spawned()?;
        let line = serde_json::json!({"kana": req.kana, "n_best": self.n_best}).to_string();
        let stdin = self.stdin.as_mut().expect("stdin");
        writeln!(stdin, "{line}").map_err(|e| ImeError::Converter(e.to_string()))?;
        stdin.flush().map_err(|e| ImeError::Converter(e.to_string()))?;
        let mut resp = String::new();
        self.stdout
            .as_mut()
            .expect("stdout")
            .read_line(&mut resp)
            .map_err(|e| ImeError::Converter(e.to_string()))?;
        let value: serde_json::Value =
            serde_json::from_str(&resp).map_err(|e| ImeError::Converter(e.to_string()))?;
        if let Some(err) = value.get("error") {
            return Err(ImeError::Converter(err.to_string()));
        }
        let cands = value
            .get("candidates")
            .and_then(|c| c.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(cands)
    }
}

impl Converter for MozcBridgeConverter {
    fn candidates(&mut self, req: &ConversionRequest) -> Result<Vec<String>, ImeError> {
        match self.roundtrip(req) {
            Ok(c) => Ok(c),
            Err(e) => {
                // Respawn once, then give up with the original error.
                self.child = None;
                self.stdin = None;
                self.stdout = None;
                match self.roundtrip(req) {
                    Ok(c) => Ok(c),
                    Err(_) => Err(e),
                }
            }
        }
    }
}

impl Drop for MozcBridgeConverter {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
        }
    }
}

// ---------------------------------------------------------------------------
// Deciders
// ---------------------------------------------------------------------------

/// Keeps the converter's ranking (probability mass on option 0).
/// Used when no decision API is configured: input must never block.
pub struct FirstChoiceDecider;
impl Decider for FirstChoiceDecider {
    fn choose(&mut self, req: &ChoiceRequest) -> Result<ChoiceAnswer, ImeError> {
        let mut probs = vec![0.0; req.options.len()];
        if !probs.is_empty() {
            probs[0] = 1.0;
        }
        Ok(ChoiceAnswer { index: 0, probabilities: probs })
    }
}

/// Test/demo double (NOT product logic): picks the candidate whose
/// keywords fit cue words in the state. It stands in for Gemini Decision
/// in offline tests so the pipeline's choice path is exercised.
pub struct HeuristicDecider {
    pub rules: Vec<(Vec<String>, String)>, // (cue words in state, surface to prefer)
}
impl Default for HeuristicDecider {
    fn default() -> Self {
        HeuristicDecider {
            rules: vec![
                (vec!["すうがく".into(), "数学".into(), "えいご".into()], "得意".into()),
                (vec!["してん".into(), "視点".into(), "せいしつ".into()], "特異".into()),
                (vec!["そんがい".into(), "損害".into(), "ほけん".into()], "補償".into()),
                (vec!["せいかつ".into(), "生活".into()], "保障".into()),
                (vec!["ひんしつ".into(), "品質".into()], "保証".into()),
            ],
        }
    }
}
impl Decider for HeuristicDecider {
    fn choose(&mut self, req: &ChoiceRequest) -> Result<ChoiceAnswer, ImeError> {
        let mut probs = vec![0.05; req.options.len()];
        let mut pick = 0usize;
        // The cue closest to the end of the state (i.e. nearest the
        // current composition) wins, so an earlier committed sentence
        // does not override this segment's own context.
        let mut best_pos: Option<usize> = None;
        for (cues, surface) in &self.rules {
            let pos = cues.iter().filter_map(|c| req.state.rfind(c.as_str())).max();
            if let Some(pos) = pos {
                if best_pos.map(|b| pos > b).unwrap_or(true) {
                    if let Some(idx) =
                        req.options.iter().position(|o| o.contains(surface.as_str()))
                    {
                        pick = idx;
                        best_pos = Some(pos);
                    }
                }
            }
        }
        if !probs.is_empty() {
            probs[pick] = 0.92;
            let rest = (1.0 - 0.92) / (probs.len().max(2) - 1) as f64;
            for (i, p) in probs.iter_mut().enumerate() {
                if i != pick {
                    *p = rest;
                }
            }
        }
        Ok(ChoiceAnswer { index: pick, probabilities: probs })
    }
}

/// Gemini Decision 1 decider (Gemini Decisions API, v1beta).
///
/// POST {base_url}/v1beta/decisions
/// { "model": "gemini-decision-1", "input": <state>,
///   "questions": { "conversion": { "type": "choice",
///     "instructions": ..., "criteria": {"o1": <option1>, ...} } } }
///
/// The response answer carries the chosen criteria key and a probability
/// per option. The response shape was verified against the live API on
/// 2026-11-30 (answers.<key>.{type, choice, confidence, probabilities}
/// plus a top-level usage block); parsing stays defensive about field
/// variants.
pub struct GeminiDecider {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub timeout_secs: u64,
}

impl GeminiDecider {
    pub fn from_env() -> Option<Self> {
        let api_key = std::env::var("GEMINI_API_KEY").ok()?;
        Some(GeminiDecider {
            api_key,
            base_url: std::env::var("IME_DECISIONS_BASE_URL")
                .unwrap_or_else(|_| "https://generativelanguage.googleapis.com".to_string()),
            model: "gemini-decision-1".to_string(),
            timeout_secs: 5,
        })
    }

    pub fn request_body(&self, req: &ChoiceRequest) -> serde_json::Value {
        let mut criteria = serde_json::Map::new();
        for (i, opt) in req.options.iter().enumerate() {
            criteria.insert(format!("o{}", i + 1), serde_json::Value::String(opt.clone()));
        }
        serde_json::json!({
            "model": self.model,
            "input": req.state,
            "questions": {
                "conversion": {
                    "type": "choice",
                    "instructions": req.instructions,
                    "criteria": criteria,
                }
            }
        })
    }

    pub fn parse_response(
        &self,
        value: &serde_json::Value,
        n_options: usize,
    ) -> Result<ChoiceAnswer, ImeError> {
        let answer = value
            .get("answers")
            .and_then(|a| a.get("conversion"))
            .ok_or_else(|| ImeError::Decider(format!("no answers.conversion in {value}")))?;
        let mut probabilities = vec![0.0; n_options];
        if let Some(probs) = answer.get("probabilities").and_then(|p| p.as_object()) {
            for (i, p) in probabilities.iter_mut().enumerate() {
                if let Some(v) = probs.get(&format!("o{}", i + 1)).and_then(|v| v.as_f64()) {
                    *p = v;
                }
            }
        }
        let index = if let Some(choice) = answer.get("choice").and_then(|c| c.as_str()) {
            choice
                .trim_start_matches('o')
                .parse::<usize>()
                .map(|n| n.saturating_sub(1))
                .unwrap_or(0)
        } else if let Some(conf) = answer.get("confidence").and_then(|c| c.as_f64()) {
            // Only a confidence for the top option: put it on the argmax
            // of probabilities if present, else option 0.
            let argmax = probabilities
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .map(|(i, _)| i)
                .unwrap_or(0);
            if probabilities.iter().all(|p| *p == 0.0) {
                probabilities[argmax] = conf;
            }
            argmax
        } else {
            probabilities
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .map(|(i, _)| i)
                .unwrap_or(0)
        };
        if probabilities.iter().all(|p| *p == 0.0) {
            probabilities[index] = 1.0;
        }
        Ok(ChoiceAnswer { index, probabilities })
    }
}

impl Decider for GeminiDecider {
    fn choose(&mut self, req: &ChoiceRequest) -> Result<ChoiceAnswer, ImeError> {
        let url = format!("{}/v1beta/decisions", self.base_url.trim_end_matches('/'));
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(self.timeout_secs)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .new_agent();
        let resp = agent
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .header("Content-Type", "application/json")
            .send_json(self.request_body(req))
            .map_err(|e| ImeError::Decider(format!("decisions request failed: {e}")))?;
        let value: serde_json::Value = resp
            .into_body()
            .read_json()
            .map_err(|e| ImeError::Decider(format!("decisions response parse: {e}")))?;
        self.parse_response(&value, req.options.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_generates_homophone_variants() {
        let mut c = BuiltinConverter::default();
        let out = c
            .candidates(&ConversionRequest {
                kana: "かれはすうがくがとくいだ".into(),
                left_context: String::new(),
            })
            .unwrap();
        assert!(out.contains(&"彼は数学が得意だ".to_string()), "{out:?}");
        assert!(out.contains(&"彼は数学が特異だ".to_string()), "{out:?}");
        assert_eq!(out[0], "彼は数学が得意だ");
    }

    #[test]
    fn dict_converter_segments_and_varies() {
        let tsv = "わたし\t私\nは\tは\nがっこう\t学校|月光\nへ\tへ\nいく\t行く\n";
        let mut c = DictConverter::from_tsv_str(tsv).unwrap();
        assert_eq!(c.reading_count(), 5);
        let out = c
            .candidates(&ConversionRequest {
                kana: "わたしはがっこうへいく".into(),
                left_context: String::new(),
            })
            .unwrap();
        assert_eq!(out[0], "私は学校へ行く");
        assert!(out.contains(&"私は月光へ行く".to_string()), "{out:?}");
    }

    #[test]
    fn heuristic_picks_by_context() {
        let mut d = HeuristicDecider::default();
        let ans = d
            .choose(&ChoiceRequest {
                state: "かれはすうがくがとくいだ".into(),
                instructions: String::new(),
                options: vec!["彼は数学が特異だ".into(), "彼は数学が得意だ".into()],
            })
            .unwrap();
        assert_eq!(ans.index, 1);
        assert!(ans.confidence() > 0.9);
    }

    #[test]
    fn gemini_request_and_parse() {
        let g = GeminiDecider {
            api_key: "test".into(),
            base_url: "http://localhost".into(),
            model: "gemini-decision-1".into(),
            timeout_secs: 5,
        };
        let req = ChoiceRequest {
            state: "かれはすうがくがとくいだ".into(),
            instructions: "choose".into(),
            options: vec!["彼は数学が特異だ".into(), "彼は数学が得意だ".into()],
        };
        let body = g.request_body(&req);
        assert_eq!(body["model"], "gemini-decision-1");
        assert_eq!(
            body["questions"]["conversion"]["criteria"]["o2"],
            "彼は数学が得意だ"
        );
        // Shape verified against the live Decisions API on 2026-11-30:
        // answers.<key> carries type/choice/confidence/probabilities,
        // and the top level adds a usage block the parser must ignore.
        let resp = serde_json::json!({
            "answers": {"conversion": {"type": "choice", "choice": "o2", "confidence": 0.92,
                "probabilities": {"o1": 0.08, "o2": 0.92}}},
            "usage": {"total_tokens": 122, "total_input_tokens": 122, "total_output_tokens": 0}
        });
        let ans = g.parse_response(&resp, 2).unwrap();
        assert_eq!(ans.index, 1);
        assert_eq!(ans.probabilities, vec![0.08, 0.92]);
    }

    #[test]
    fn mozc_bridge_with_fake_process() {
        // A fake bridge: a python one-liner echoing fixed candidates.
        let script = "import sys,json\nfor line in sys.stdin:\n print(json.dumps({'candidates':['得意','特異']}), flush=True)";
        let mut conv = MozcBridgeConverter::new(vec![
            "python3".into(),
            "-c".into(),
            script.into(),
        ]);
        let out = conv
            .candidates(&ConversionRequest {
                kana: "とくい".into(),
                left_context: String::new(),
            })
            .unwrap();
        assert_eq!(out, vec!["得意".to_string(), "特異".to_string()]);
    }
}
