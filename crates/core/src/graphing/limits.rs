pub(super) const MAX_SAMPLES: usize = 200_000;
pub(super) const MAX_EXPRESSIONS: usize = 128;
pub(super) const MAX_TOTAL_EVALUATIONS: usize = 1_000_000;
pub(super) const MAX_TOTAL_POINTS: usize = 500_000;
pub(super) const MAX_POINTS_PER_ROW: usize = 100_000;
pub(super) const MAX_CONTOUR_CELLS: usize = 320_000;
// Reject cells spanning more than a quarter wave. This guards against
// oscillation aliasing; it does not certify the topology of arbitrary curves.
pub(super) const MAX_CONTOUR_PHASE: f64 = std::f64::consts::FRAC_PI_2;

pub(crate) const MAX_BROADCAST_CURVES: usize = 256;
