//! Random numbers that are the same in every run with the same seed.

/// One stream of random numbers. Each source of errors has its own, so that
/// one more error in a run does not change the others.
#[derive(Debug, Clone)]
pub struct Random(fastrand::Rng);

impl Random {
    /// The stream number `stream` of the run with `seed`.
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut seeds = fastrand::Rng::with_seed(seed);
        // Far apart, also for seeds and streams that follow each other.
        let first = seeds.u64(..);
        Self(fastrand::Rng::with_seed(
            first ^ stream.wrapping_mul(0x9e37_79b9_7f4a_7c15),
        ))
    }

    /// A value from the normal distribution with mean 0 and standard
    /// deviation 1, by the Box-Muller transform.
    pub fn normal(&mut self) -> f64 {
        // In (0, 1], because the logarithm of zero is infinite.
        let radius = (-2.0 * (1.0 - self.0.f64()).ln()).sqrt();
        radius * (std::f64::consts::TAU * self.0.f64()).cos()
    }

    /// True with this `probability`, from 0 to 1.
    pub fn chance(&mut self, probability: f64) -> bool {
        probability > 0.0 && self.0.f64() < probability
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_and_a_stream_repeat_and_differ_from_others() {
        let first = |seed, stream| Random::new(seed, stream).normal();

        assert_eq!(first(1, 1), first(1, 1));
        assert_ne!(first(1, 1), first(1, 2));
        assert_ne!(first(1, 1), first(2, 1));
    }

    #[test]
    fn normal_has_mean_0_and_deviation_1() {
        const COUNT: usize = 100_000;
        let mut random = Random::new(7, 0);
        let values: Vec<f64> = (0..COUNT).map(|_| random.normal()).collect();
        let mean = values.iter().sum::<f64>() / COUNT as f64;
        let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / COUNT as f64;

        assert!(mean.abs() < 0.02, "{mean}");
        assert!((variance - 1.0).abs() < 0.02, "{variance}");
    }
}
