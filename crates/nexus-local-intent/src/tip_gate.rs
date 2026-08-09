use crate::{
    entities::{EntityAnchor, ParsedIntentInput, normalize_text},
    family_router::hashed_features,
};
use std::{cmp::Ordering, sync::OnceLock};

const MODEL: &[u8] = include_bytes!("../../../assets/intent/tip-gate-v1.bin");
const POLICY_JSON: &str = include_str!("../../../assets/intent/tip-gate-v1.json");
const MAGIC: &[u8; 8] = b"NXTGAT1\0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TipGateClass {
    AutoTip,
    ExplicitOnly,
    NoTip,
}

impl TipGateClass {
    fn from_label(value: &str) -> Option<Self> {
        match value {
            "auto_tip" => Some(Self::AutoTip),
            "explicit_only" => Some(Self::ExplicitOnly),
            "no_tip" => Some(Self::NoTip),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TipGateScore {
    pub class: TipGateClass,
    pub probability: f32,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
struct TipGateThresholds {
    automatic_min_probability: f32,
    automatic_min_margin: f32,
    explicit_no_tip_probability: f32,
}

#[derive(Clone, Debug, serde::Deserialize)]
struct TipGatePolicyFile {
    schema_version: u32,
    thresholds: TipGateThresholds,
}

#[derive(Clone, Debug)]
pub struct TipGate {
    dimension: usize,
    labels: Vec<TipGateClass>,
    biases: Vec<f32>,
    weights: Vec<f32>,
    thresholds: TipGateThresholds,
}

impl TipGate {
    pub fn built_in() -> Result<Self, String> {
        let mut model = Self::from_bytes(MODEL)?;
        let policy: TipGatePolicyFile = serde_json::from_str(POLICY_JSON)
            .map_err(|error| format!("tip-gate policy JSON is invalid: {error}"))?;
        if policy.schema_version != 1 {
            return Err("unsupported tip-gate policy schema".to_owned());
        }
        let thresholds = policy.thresholds;
        if ![
            thresholds.automatic_min_probability,
            thresholds.automatic_min_margin,
            thresholds.explicit_no_tip_probability,
        ]
        .into_iter()
        .all(|value| value.is_finite() && (0.0..=1.0).contains(&value))
        {
            return Err("tip-gate thresholds are outside [0,1]".to_owned());
        }
        model.thresholds = thresholds;
        Ok(model)
    }

    #[must_use]
    pub fn global() -> &'static Self {
        static GATE: OnceLock<TipGate> = OnceLock::new();
        GATE.get_or_init(|| {
            TipGate::built_in()
                .unwrap_or_else(|error| panic!("built-in intent tip gate is invalid: {error}"))
        })
    }

    #[must_use]
    pub fn rank(&self, text: &str, parsed: &ParsedIntentInput) -> Vec<TipGateScore> {
        let feature_text = gate_feature_text(text, parsed);
        let features = hashed_features(&feature_text, self.dimension);
        let mut logits = self.biases.clone();
        for (label_index, logit) in logits.iter_mut().enumerate() {
            let offset = label_index * self.dimension;
            for &(feature, value) in &features {
                *logit += self.weights[offset + feature] * value;
            }
        }
        let probabilities = softmax(&logits);
        let mut ranked = self
            .labels
            .iter()
            .copied()
            .zip(probabilities)
            .map(|(class, probability)| TipGateScore { class, probability })
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| {
            right
                .probability
                .partial_cmp(&left.probability)
                .unwrap_or(Ordering::Equal)
        });
        ranked
    }

    #[must_use]
    pub fn automatic_allows(&self, ranked: &[TipGateScore]) -> bool {
        let Some(top) = ranked.first() else {
            return false;
        };
        if top.class != TipGateClass::AutoTip {
            return false;
        }
        let second = ranked.get(1).map_or(0.0, |score| score.probability);
        top.probability >= self.thresholds.automatic_min_probability
            && top.probability - second >= self.thresholds.automatic_min_margin
    }

    #[must_use]
    pub fn explicit_hard_rejects(&self, ranked: &[TipGateScore]) -> bool {
        ranked.first().is_some_and(|top| {
            top.class == TipGateClass::NoTip
                && top.probability >= self.thresholds.explicit_no_tip_probability
        })
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut cursor = Cursor::new(bytes);
        if cursor.take(8)? != MAGIC {
            return Err("unexpected tip-gate magic".to_owned());
        }
        let dimension =
            usize::try_from(cursor.u32()?).map_err(|_| "tip-gate dimension overflow")?;
        let label_count = usize::from(cursor.u16()?);
        if !(128..=65_536).contains(&dimension) || !(2..=8).contains(&label_count) {
            return Err("tip-gate dimensions are outside safety bounds".to_owned());
        }
        let mut labels = Vec::with_capacity(label_count);
        for _ in 0..label_count {
            let length = usize::from(cursor.u16()?);
            let raw = std::str::from_utf8(cursor.take(length)?)
                .map_err(|_| "tip-gate label is not UTF-8")?;
            let label = TipGateClass::from_label(raw)
                .ok_or_else(|| format!("unknown tip-gate label: {raw}"))?;
            if labels.contains(&label) {
                return Err("tip-gate labels must be unique".to_owned());
            }
            labels.push(label);
        }
        for required in [
            TipGateClass::AutoTip,
            TipGateClass::ExplicitOnly,
            TipGateClass::NoTip,
        ] {
            if !labels.contains(&required) {
                return Err("tip-gate artifact must contain all three decision classes".to_owned());
            }
        }
        let biases = (0..label_count)
            .map(|_| cursor.f32())
            .collect::<Result<Vec<_>, _>>()?;
        let weight_count = dimension
            .checked_mul(label_count)
            .ok_or_else(|| "tip-gate weight count overflow".to_owned())?;
        let weights = (0..weight_count)
            .map(|_| cursor.f32())
            .collect::<Result<Vec<_>, _>>()?;
        if !cursor.remaining().is_empty() {
            return Err("tip-gate artifact contains trailing bytes".to_owned());
        }
        Ok(Self {
            dimension,
            labels,
            biases,
            weights,
            thresholds: TipGateThresholds {
                automatic_min_probability: 1.0,
                automatic_min_margin: 1.0,
                explicit_no_tip_probability: 1.0,
            },
        })
    }
}

fn gate_feature_text(text: &str, parsed: &ParsedIntentInput) -> String {
    let mut output = normalize_text(text);
    for anchor in [
        EntityAnchor::Integer,
        EntityAnchor::HostLike,
        EntityAnchor::Url,
        EntityAnchor::PathLike,
        EntityAnchor::Dimensions,
    ] {
        if parsed.has_anchor(anchor) {
            output.push(' ');
            output.push_str(match anchor {
                EntityAnchor::Integer => "__entity_integer__",
                EntityAnchor::HostLike => "__entity_host__",
                EntityAnchor::Url => "__entity_url__",
                EntityAnchor::PathLike => "__entity_path__",
                EntityAnchor::Dimensions => "__entity_dimensions__",
            });
        }
    }
    if !parsed.technical_tokens.is_empty() {
        output.push_str(" __technical_context__");
        for token in parsed.technical_tokens.iter().take(4) {
            output.push(' ');
            output.push_str("__tech_");
            output.push_str(token);
            output.push_str("__");
        }
    }
    output
}

fn softmax(logits: &[f32]) -> Vec<f32> {
    let peak = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut values = logits
        .iter()
        .map(|value| (*value - peak).exp())
        .collect::<Vec<_>>();
    let total = values.iter().sum::<f32>().max(f32::MIN_POSITIVE);
    for value in &mut values {
        *value /= total;
    }
    values
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or_else(|| "tip-gate cursor overflow".to_owned())?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| "tip-gate artifact is truncated".to_owned())?;
        self.offset = end;
        Ok(value)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let bytes: [u8; 2] = self
            .take(2)?
            .try_into()
            .map_err(|_| "invalid u16 in tip-gate artifact")?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| "invalid u32 in tip-gate artifact")?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn f32(&mut self) -> Result<f32, String> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| "invalid f32 in tip-gate artifact")?;
        let value = f32::from_le_bytes(bytes);
        if value.is_finite() {
            Ok(value)
        } else {
            Err("tip-gate artifact contains non-finite weight".to_owned())
        }
    }

    fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.offset..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(text: &str) -> TipGateScore {
        let parsed = ParsedIntentInput::parse(text);
        TipGate::global()
            .rank(text, &parsed)
            .into_iter()
            .next()
            .expect("three-class gate")
    }

    #[test]
    fn obvious_actionable_request_is_auto_tip() {
        assert_eq!(top("who is using port 8080").class, TipGateClass::AutoTip);
        assert_eq!(top("покажи docker контейнеры").class, TipGateClass::AutoTip);
    }

    #[test]
    fn incomplete_request_is_explicit_only() {
        assert_eq!(top("подключись по ssh").class, TipGateClass::ExplicitOnly);
        assert_eq!(top("трассировка до").class, TipGateClass::ExplicitOnly);
    }

    #[test]
    fn explanatory_text_is_no_tip() {
        assert_eq!(top("why is docker slow").class, TipGateClass::NoTip);
        assert_eq!(top("что такое systemd").class, TipGateClass::NoTip);
    }
}
