use crate::catalog::RecipeRisk;
use serde::Deserialize;
use std::sync::OnceLock;

const CALIBRATOR_JSON: &str = include_str!("../../../assets/intent/confidence-v1.json");

#[derive(Clone, Debug, Deserialize)]
struct CalibratorFile {
    schema_version: u32,
    bias: f32,
    weights: CalibratorWeights,
    risk_thresholds: RiskThresholds,
}

#[derive(Clone, Debug, Deserialize)]
struct CalibratorWeights {
    router_probability: f32,
    router_margin: f32,
    family_agreement: f32,
    required_slot_coverage: f32,
    grounding_ratio: f32,
    needle_confidence: f32,
}

#[derive(Clone, Debug, Deserialize)]
struct RiskThresholds {
    read_only: f32,
    local_write: f32,
    process_control: f32,
    network_request: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ConfidenceFeatures {
    pub router_probability: f32,
    pub router_margin: f32,
    pub family_agreement: f32,
    pub required_slot_coverage: f32,
    pub grounding_ratio: f32,
    pub needle_confidence: f32,
}

#[derive(Clone, Debug)]
pub struct IntentConfidenceCalibrator {
    file: CalibratorFile,
}

impl IntentConfidenceCalibrator {
    #[must_use]
    pub fn global() -> &'static Self {
        static CALIBRATOR: OnceLock<IntentConfidenceCalibrator> = OnceLock::new();
        CALIBRATOR.get_or_init(|| {
            let file: CalibratorFile = serde_json::from_str(CALIBRATOR_JSON)
                .expect("built-in intent confidence calibrator must parse");
            assert_eq!(
                file.schema_version, 1,
                "unsupported intent confidence schema"
            );
            Self { file }
        })
    }

    #[must_use]
    pub fn score(&self, features: ConfidenceFeatures) -> f32 {
        let weights = &self.file.weights;
        let logit = self.file.bias
            + weights.router_probability * features.router_probability.clamp(0.0, 1.0)
            + weights.router_margin * features.router_margin.clamp(0.0, 1.0)
            + weights.family_agreement * features.family_agreement.clamp(0.0, 1.0)
            + weights.required_slot_coverage * features.required_slot_coverage.clamp(0.0, 1.0)
            + weights.grounding_ratio * features.grounding_ratio.clamp(0.0, 1.0)
            + weights.needle_confidence * features.needle_confidence.clamp(0.0, 1.0);
        1.0 / (1.0 + (-logit).exp())
    }

    #[must_use]
    pub fn threshold(
        &self,
        risk: RecipeRisk,
        configured_minimum: f32,
        process_minimum: f32,
    ) -> f32 {
        let calibrated = match risk {
            RecipeRisk::ReadOnly => self.file.risk_thresholds.read_only,
            RecipeRisk::LocalWrite => self.file.risk_thresholds.local_write,
            RecipeRisk::ProcessControl => self.file.risk_thresholds.process_control,
            RecipeRisk::NetworkRequest => self.file.risk_thresholds.network_request,
        };
        if risk == RecipeRisk::ProcessControl {
            calibrated.max(configured_minimum).max(process_minimum)
        } else {
            calibrated.max(configured_minimum)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grounded_family_aligned_decision_scores_above_weak_decision() {
        let calibrator = IntentConfidenceCalibrator::global();
        let strong = calibrator.score(ConfidenceFeatures {
            router_probability: 0.7,
            router_margin: 0.5,
            family_agreement: 1.0,
            required_slot_coverage: 1.0,
            grounding_ratio: 1.0,
            needle_confidence: 1.0,
        });
        let weak = calibrator.score(ConfidenceFeatures {
            router_probability: 0.2,
            router_margin: 0.01,
            family_agreement: 0.0,
            required_slot_coverage: 0.5,
            grounding_ratio: 0.5,
            needle_confidence: 1.0,
        });
        assert!(strong > weak);
    }
}
