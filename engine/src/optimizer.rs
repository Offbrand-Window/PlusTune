//! Deterministic derivative-free search over the actual bounded, sampled loop.
//! No network, seeds, background services, or hardware I/O are used here.
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Static,
    MotionSetpoint,
    ErrorMagnitude,
}
impl Mode {
    fn code(self) -> i32 {
        match self {
            Self::Static => 0,
            Self::MotionSetpoint => 1,
            Self::ErrorMagnitude => 2,
        }
    }
}

#[derive(Clone, Copy, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Gains {
    kp: f64,
    ki: f64,
    kd: f64,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    mode: Mode,
    targets: Vec<f64>,
    max_velocity: f64,
    time_constant: f64,
    deadzone: f64,
    dt: f64,
    max_output: f64,
    duration: f64,
    initial: Gains,
    budget: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Plant {
    max_velocity: f64,
    time_constant: f64,
    deadzone: f64,
    dt: f64,
    max_output: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Knot {
    setpoint: f64,
    kp: f64,
    ki: f64,
    kd: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Serialize)]
struct Sample {
    time: f64,
    target: f64,
    position: f64,
    output: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Metrics {
    score: f64,
    final_error: f64,
    overshoot: f64,
    settling_time: f64,
    peak_output: f64,
    settled: i32,
}

extern "C" {
    fn simulate_with_sensor_options(
        plant: Plant,
        knots: *const Knot,
        n: usize,
        mode: i32,
        target: f64,
        duration: f64,
        samples: *mut Sample,
        capacity: usize,
        metrics: *mut Metrics,
        measurement_quantum: f64,
        feedback_delay_ticks: i32,
    ) -> i32;
    fn simulate(
        plant: Plant,
        knots: *const Knot,
        n: usize,
        mode: i32,
        target: f64,
        duration: f64,
        samples: *mut Sample,
        capacity: usize,
        metrics: *mut Metrics,
    ) -> i32;
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Trial {
    target: f64,
    score: f64,
    final_error: f64,
    overshoot: f64,
    settling_time: f64,
    peak_output: f64,
    settled: bool,
    baseline_score: f64,
    samples: Vec<Sample>,
    baseline_samples: Vec<Sample>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    knots: Vec<Knot>,
    trials: Vec<Trial>,
    validation_trials: Vec<Trial>,
    evaluations: usize,
    baseline_score: f64,
    score: f64,
    nominal_score: f64,
    nominal_baseline_score: f64,
    warning: String,
}

const KP_LIMIT: f64 = 512.;
const KI_LIMIT: f64 = 8.;
const KD_LIMIT: f64 = 4096.;
fn check_num(x: f64, min: f64, max: f64, desc: &str) -> Result<(), String> {
    if !(min..=max).contains(&x) {
        return Err(format!("{desc} must be between {min} and {max}"));
    }
    Ok(())
}
impl Request {
    fn validate(&self) -> Result<(), String> {
        if !(1..=12).contains(&self.targets.len()) {
            return Err("Choose between 1 and 12 targets".into());
        }
        for (i, &t) in self.targets.iter().enumerate() {
            check_num(t.abs(), 0.05, 2000., "Absolute target")?;
            if self.targets[..i].contains(&t) {
                return Err("Enter each signed target only once".into());
            }
        }
        check_num(self.max_velocity, 0.05, 5000., "Max velocity")?;
        check_num(self.time_constant, 0.005, 10., "Time constant")?;
        check_num(self.dt, 0.002, 0.05, "Sample interval")?;
        check_num(self.duration, 0.2, 20., "Trial duration")?;
        check_num(self.max_output, 1., 127., "Output cap")?;
        check_num(self.deadzone, 0., 126., "Deadzone")?;
        if self.deadzone >= self.max_output {
            return Err("Output cap must exceed the deadzone".into());
        }
        check_num(self.initial.kp, 0., KP_LIMIT, "Initial kP")?;
        check_num(self.initial.ki, 0., KI_LIMIT, "Initial kI")?;
        check_num(self.initial.kd, 0., KD_LIMIT, "Initial kD")?;
        if !(16..=1000).contains(&self.budget) {
            return Err("Search budget must be between 16 and 1000 candidates".into());
        }
        Ok(())
    }
    fn plant(&self) -> Plant {
        Plant {
            max_velocity: self.max_velocity,
            time_constant: self.time_constant,
            deadzone: self.deadzone,
            dt: self.dt,
            max_output: self.max_output,
        }
    }
}
fn bounded(g: Gains) -> Gains {
    Gains {
        kp: g.kp.clamp(0., KP_LIMIT),
        ki: g.ki.clamp(0., KI_LIMIT),
        kd: g.kd.clamp(0., KD_LIMIT),
    }
}
impl Knot {
    fn at(x: f64, g: Gains) -> Self {
        let g = bounded(g);
        Self {
            setpoint: x,
            kp: g.kp,
            ki: g.ki,
            kd: g.kd,
        }
    }
    fn gains(self) -> Gains {
        Gains {
            kp: self.kp,
            ki: self.ki,
            kd: self.kd,
        }
    }
}
fn aggregate(scores: &[f64]) -> f64 {
    // Combining typical and worst-case error discourages sacrificing a short move for a long one.
    0.8 * scores.iter().sum::<f64>() / scores.len() as f64
        + 0.2 * scores.iter().copied().fold(0., f64::max)
}
fn sim_plant(
    r: &Request,
    plant: Plant,
    ks: &[Knot],
    t: f64,
    capture: bool,
) -> Result<(Metrics, Vec<Sample>), String> {
    let mut m = Metrics::default();
    let mut samples = if capture {
        vec![Sample::default(); (r.duration / r.dt).ceil() as usize + 2]
    } else {
        Vec::new()
    };
    let ptr = if capture {
        samples.as_mut_ptr()
    } else {
        std::ptr::null_mut()
    };
    // ks and samples remain owned/alive through this synchronous read-only FFI call.
    let n = unsafe {
        simulate(
            plant,
            ks.as_ptr(),
            ks.len(),
            r.mode.code(),
            t,
            r.duration,
            ptr,
            samples.len(),
            &mut m,
        )
    };
    if n <= 0 || !m.score.is_finite() || (capture && n as usize > samples.len()) {
        return Err(format!("Simulator rejected this trial ({n})"));
    }
    if capture {
        samples.truncate(n as usize);
    }
    Ok((m, samples))
}
fn sim(r: &Request, ks: &[Knot], t: f64, capture: bool) -> Result<(Metrics, Vec<Sample>), String> {
    sim_plant(r, r.plant(), ks, t, capture)
}
fn stress_plants(p: Plant) -> [Plant; 2] {
    [
        Plant {
            max_velocity: 0.9 * p.max_velocity,
            time_constant: 1.2 * p.time_constant,
            ..p
        },
        Plant {
            max_velocity: 1.1 * p.max_velocity,
            time_constant: 0.8 * p.time_constant,
            ..p
        },
    ]
}
fn quantum(r: &Request) -> f64 {
    // Conservative reference uncertainty, not a claim about the user's encoder resolution.
    // 5% of one full-speed sample's displacement scales across inches, degrees and mechanisms.
    (0.05 * r.max_velocity * r.dt).max(1e-5)
}
fn jitter_penalty(r: &Request, ks: &[Knot], t: f64) -> f64 {
    let sensitivity = |k: &Knot| k.kp + k.ki + 2. * k.kd;
    let peak = match r.mode {
        Mode::Static => sensitivity(&ks[0]),
        Mode::MotionSetpoint => ks
            .iter()
            .find(|k| k.setpoint == t.abs())
            .map(sensitivity)
            .unwrap_or(0.),
        Mode::ErrorMagnitude => ks
            .iter()
            .take_while(|k| k.setpoint <= t.abs())
            .map(sensitivity)
            .fold(0., f64::max),
    };
    let jitter = peak * quantum(r) / r.max_output;
    // Bounds high-frequency output sensitivity even if ideal noiseless curves look perfect.
    1.5 * jitter * jitter + 0.35 * jitter
}
fn stress_metrics(
    r: &Request,
    ks: &[Knot],
    t: f64,
    plant: Plant,
    delay: i32,
) -> Result<Metrics, String> {
    let mut m = Metrics::default();
    let n = unsafe {
        simulate_with_sensor_options(
            plant,
            ks.as_ptr(),
            ks.len(),
            r.mode.code(),
            t,
            r.duration,
            std::ptr::null_mut(),
            0,
            &mut m,
            quantum(r),
            delay,
        )
    };
    if n <= 0 || !m.score.is_finite() {
        return Err(format!("Stress simulation rejected this trial ({n})"));
    }
    Ok(m)
}
fn scores(r: &Request, ks: &[Knot]) -> Result<Vec<f64>, String> {
    let p = r.plant();
    let variants = stress_plants(p);
    r.targets
        .iter()
        .map(|&t| {
            let nominal = sim_plant(r, p, ks, t, false)?.0.score;
            let mut worst = nominal;
            for (i, v) in variants.iter().copied().enumerate() {
                worst = worst.max(stress_metrics(r, ks, t, v, i as i32 + 1)?.score);
            }
            Ok(0.70 * nominal + 0.30 * worst + jitter_penalty(r, ks, t))
        })
        .collect()
}
fn trace(r: &Request, ks: &[Knot], base: &[Knot], t: f64) -> Result<Trial, String> {
    let (m, ss) = sim(r, ks, t, true)?;
    let (b, bs) = sim(r, base, t, true)?;
    Ok(Trial {
        target: t,
        score: m.score,
        final_error: m.final_error,
        overshoot: m.overshoot,
        settling_time: m.settling_time,
        peak_output: m.peak_output,
        settled: m.settled != 0,
        baseline_score: b.score,
        samples: thin(ss),
        baseline_samples: thin(bs),
    })
}
// Full-rate metrics; bounded endpoint-preserving display traces (never used for scoring).
fn thin(samples: Vec<Sample>) -> Vec<Sample> {
    const LIMIT: usize = 401;
    if samples.len() <= LIMIT {
        return samples;
    }
    let end = samples.len() - 1;
    (0..LIMIT).map(|i| samples[i * end / (LIMIT - 1)]).collect()
}
fn all_at(xs: &[f64], g: Gains) -> Vec<Knot> {
    xs.iter().map(|&x| Knot::at(x, g)).collect()
}
// Seed the search with closed-loop pole placement for an integrator + velocity lag, then simulate:
// this seed approximation alone does not model deadzone, sampling, saturation, or schedules.
fn seed(r: &Request, w: f64, z: f64, i: f64) -> Gains {
    let kv = r.max_velocity / (127. - r.deadzone);
    bounded(Gains {
        kp: r.time_constant * w * w / kv,
        ki: i,
        kd: (2. * z * w * r.time_constant - 1.) / (kv * r.dt),
    })
}
// SplitMix64 seeded deterministically for reproducible local exploration, NOT security-sensitive.
struct Sequence(u64);
impl Sequence {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn signed(&mut self) -> f64 {
        self.unit() * 2. - 1.
    }
}
fn perturbed(g: Gains, axis: usize, step: f64, sgn: f64, model: &Request) -> Gains {
    // Add a small positive floor so a baseline with Ki or Kd = 0 can leave zero.
    let mut v = [g.kp, g.ki, g.kd];
    let q = (127. - model.deadzone) / model.max_velocity;
    let floors = [
        q.max(0.05),
        (q * model.dt).max(0.001),
        (q / model.dt * 0.03).max(0.5),
    ];
    v[axis] = ((v[axis] + floors[axis]) * (sgn * step).exp() - floors[axis]).max(0.);
    bounded(Gains {
        kp: v[0],
        ki: v[1],
        kd: v[2],
    })
}
fn equal(a: &[Knot], b: &[Knot]) -> bool {
    a == b
}

pub fn tune(r: &Request) -> Result<Response, String> {
    r.validate()?;
    let mut magnitudes: Vec<_> = r.targets.iter().map(|x| x.abs()).collect();
    magnitudes.sort_by(f64::total_cmp);
    magnitudes.dedup();
    let xs = match r.mode {
        Mode::Static => vec![0.],
        Mode::MotionSetpoint => magnitudes.clone(),
        Mode::ErrorMagnitude => std::iter::once(0.)
            .chain(magnitudes.iter().copied())
            .collect(),
    };
    let base = all_at(&xs, r.initial);
    let base_scores = scores(r, &base)?;
    let baseline_score = aggregate(&base_scores);
    let mut best = base.clone();
    let mut best_score = baseline_score;
    let mut best_per_target = base_scores;
    let mut rng = Sequence(0x6ac23a22f37d781d);
    let mut evaluated = 1usize;
    // Reserve search budget for joint and per-row refinement instead of just collecting guesses.
    let seeds = ((r.budget - 1) / 3).clamp(7, 36);
    let kcount = xs.len();
    for j in 0..r.budget - 1 {
        let mut candidate = best.clone();
        if j < seeds {
            // Damped and faster responses, with several integral starts. Units are discrete per tick.
            let ws = [4., 8., 12., 18., 25., 6., 15., 32., 10.];
            let zetas = [0.83, 0.69, 1.05, 0.57];
            let ints = [0., 0.008, 0.035, 0.09];
            let w = ws[j % ws.len()];
            let g = seed(
                r,
                w,
                zetas[(j / ws.len() + j % 3) % 4],
                ints[(j / ws.len()) % 4] * (127. - r.deadzone) / r.max_velocity,
            );
            candidate = all_at(&xs, g);
        } else {
            let h = j - seeds;
            let progress = h as f64 / (r.budget - seeds) as f64;
            let radius = 0.11 + 0.85 * (1. - progress).powi(2);
            let axis = (h / 2) % 3;
            let dir = if h.is_multiple_of(2) { 1. } else { -1. };
            if h % 11 == 8 && kcount > 1 {
                // Coupled perturbation: tilt all rows smoothly rather than create sharp boundaries.
                let pivot = rng.signed() * 0.5;
                for (i, k) in candidate.iter_mut().enumerate() {
                    let u = 2. * i as f64 / (kcount - 1) as f64 - 1. - pivot;
                    *k = Knot::at(k.setpoint, perturbed(k.gains(), axis, radius, u * dir, r));
                }
            } else if h % 4 == 3 {
                // Simultaneously vary P/D (and occasionally I) around the incumbent.
                let common = [rng.signed(), rng.signed(), rng.signed()];
                for k in &mut candidate {
                    let mut g = k.gains();
                    for (a, &d) in common.iter().enumerate() {
                        g = perturbed(g, a, radius, 0.75 * d + 0.25 * rng.signed(), r);
                    }
                    *k = Knot::at(k.setpoint, g);
                }
            } else if r.mode == Mode::ErrorMagnitude && !h.is_multiple_of(3) {
                // Alter a single row and score the COMPLETE interpolated table on every trajectory.
                let row = (h / 3) % kcount;
                let k = candidate[row];
                candidate[row] = Knot::at(k.setpoint, perturbed(k.gains(), axis, radius, dir, r));
            } else {
                for k in &mut candidate {
                    *k = Knot::at(k.setpoint, perturbed(k.gains(), axis, radius, dir, r));
                }
            }
        }
        if equal(&candidate, &best) {
            continue;
        }
        let val = scores(r, &candidate)?;
        evaluated += 1;
        if r.mode == Mode::MotionSetpoint {
            // Fixed phase anchors make each row independent at its requested magnitude, even when
            // signed repeats share a knot. Combine the best outcomes, never independent dynamic rows.
            for (row, &x) in xs.iter().enumerate() {
                let idx: Vec<_> = r
                    .targets
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| if t.abs() == x { Some(i) } else { None })
                    .collect();
                let prev: Vec<_> = idx.iter().map(|&i| best_per_target[i]).collect();
                let next: Vec<_> = idx.iter().map(|&i| val[i]).collect();
                let before = aggregate(&best_per_target);
                if aggregate(&next) < aggregate(&prev) {
                    for (&i, &v) in idx.iter().zip(&next) {
                        best_per_target[i] = v;
                    }
                    // Never trade off overall worst-target behavior for a lower local mean.
                    if aggregate(&best_per_target) <= before {
                        best[row] = candidate[row];
                    } else {
                        for (&i, &v) in idx.iter().zip(&prev) {
                            best_per_target[i] = v;
                        }
                    }
                }
            }
            best_score = aggregate(&best_per_target);
        } else {
            let score = aggregate(&val);
            if score < best_score {
                best = candidate;
                best_score = score;
            }
        }
    }
    let trials: Vec<_> = r
        .targets
        .iter()
        .map(|&t| trace(r, &best, &base, t))
        .collect::<Result<_, _>>()?;
    // Always recompute from actual final table; never report a componentwise predicted gain.
    let score = aggregate(&scores(r, &best)?);
    let nominal_score = aggregate(&trials.iter().map(|t| t.score).collect::<Vec<_>>());
    let nominal_baseline_score =
        aggregate(&trials.iter().map(|t| t.baseline_score).collect::<Vec<_>>());
    let mut validation_trials = Vec::new();
    for w in magnitudes.windows(2) {
        let m = 0.5 * (w[0] + w[1]);
        if r.targets.iter().any(|&t| t > 0.) {
            validation_trials.push(trace(r, &best, &base, m)?);
        }
        if r.targets.iter().any(|&t| t < 0.) {
            validation_trials.push(trace(r, &best, &base, -m)?);
        }
    }
    let mut notes = Vec::new();
    let unsettled = trials.iter().filter(|t| !t.settled).count();
    if unsettled > 0 {
        notes.push(format!(
            "{unsettled} requested move(s) did not settle before the time limit."
        ));
    }
    let mut variant_misses = 0usize;
    for (i, v) in stress_plants(r.plant()).iter().copied().enumerate() {
        for &t in &r.targets {
            if stress_metrics(r, &best, t, v, i as i32 + 1)?.settled == 0 {
                variant_misses += 1;
            }
        }
    }
    if variant_misses > 0 {
        notes.push(format!(
            "{variant_misses} varied-model trial(s) did not settle."
        ));
    }
    if validation_trials
        .iter()
        .any(|t| !t.settled || t.score > 1.10 * t.baseline_score)
    {
        notes.push("At least one untrained midpoint did not settle or scored over 10% worse than the baseline.".into());
    }
    if nominal_score > 1.05 * nominal_baseline_score {
        notes.push("The nominal model scored over 5% worse even though the robustness objective did not increase.".into());
    }
    if score >= baseline_score - 1e-9 {
        notes.push("No improvement over the starting gains was found within this budget.".into());
    }
    if (r.dt - 0.01).abs() > 1e-9 {
        notes.push("These gains are specific to the configured sample interval, not the usual PlusLib 10 ms tick.".into());
    }
    notes.push(
        "Model prediction, not a robot measurement. Verify at low output on your robot.".into(),
    );
    Ok(Response {
        knots: best,
        trials,
        validation_trials,
        evaluations: evaluated,
        baseline_score,
        score,
        nominal_score,
        nominal_baseline_score,
        warning: notes.join(" "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn req(mode: Mode) -> Request {
        Request {
            mode,
            targets: vec![12., -24., 48.],
            max_velocity: 60.,
            time_constant: 0.20,
            deadzone: 5.,
            dt: 0.01,
            max_output: 80.,
            duration: 4.,
            initial: Gains {
                kp: 8.,
                ki: 0.,
                kd: 4.,
            },
            budget: 120,
        }
    }
    #[test]
    fn bounded_correct_modes_and_midpoints() {
        for mode in [Mode::Static, Mode::MotionSetpoint, Mode::ErrorMagnitude] {
            let r = req(mode);
            let got = tune(&r).unwrap();
            assert_eq!(
                got.knots.len(),
                match mode {
                    Mode::Static => 1,
                    Mode::MotionSetpoint => 3,
                    Mode::ErrorMagnitude => 4,
                }
            );
            assert_eq!(
                got.knots[0].setpoint,
                if mode == Mode::MotionSetpoint {
                    12.
                } else {
                    0.
                }
            );
            assert!(
                got.score < got.baseline_score * 0.98,
                "{mode:?}: {} vs {}",
                got.score,
                got.baseline_score
            );
            assert!(got.evaluations <= r.budget);
            assert_eq!(
                got.validation_trials
                    .iter()
                    .map(|t| t.target)
                    .collect::<Vec<_>>(),
                [18., -18., 36., -36.]
            );
            for (trial, target) in got.trials.iter().zip(&r.targets) {
                assert_eq!(trial.target, *target);
                assert!(trial.samples.len() <= 401);
                assert_eq!(trial.samples[0].position, 0.);
                assert_eq!(trial.samples.last().unwrap().time, r.duration);
                assert!(trial
                    .samples
                    .iter()
                    .all(|s| s.output.abs() <= r.max_output && s.position.is_finite()));
            }
        }
    }
    #[test]
    fn deterministic_even_for_zero_seed() {
        let mut r = req(Mode::ErrorMagnitude);
        r.initial = Gains {
            kp: 0.,
            ki: 0.,
            kd: 0.,
        };
        r.budget = 40;
        let a = tune(&r).unwrap();
        let b = tune(&r).unwrap();
        assert_eq!(a.knots, b.knots);
        assert_eq!(a.score, b.score);
        assert!(a.score < a.baseline_score);
    }
    #[test]
    fn same_magnitude_reverse_shares_one_motion_row() {
        let mut r = req(Mode::MotionSetpoint);
        r.targets = vec![-12., 12., -48.];
        r.budget = 20;
        let got = tune(&r).unwrap();
        assert_eq!(got.knots.len(), 2);
        assert_eq!(got.trials.len(), 3);
        assert!(got.trials[0].samples[1].position < 0. && got.trials[1].samples[1].position > 0.);
    }
    #[test]
    fn rejects_bad_inputs_before_ffi() {
        for bad in [0., f64::NAN, f64::INFINITY, -1.] {
            let mut r = req(Mode::Static);
            r.dt = bad;
            assert!(tune(&r).is_err());
        }
        let mut r = req(Mode::Static);
        r.targets = vec![0.];
        assert!(tune(&r).is_err());
        r.targets = vec![12.; 2];
        assert!(tune(&r).is_err());
        r.targets = vec![12.];
        r.deadzone = r.max_output;
        assert!(tune(&r).is_err());
    }
    #[test]
    fn unreachable_target_gets_explicit_warning_and_finite_json() {
        let mut r = req(Mode::Static);
        r.max_velocity = 2.;
        r.targets = vec![50.];
        r.duration = 0.2;
        r.budget = 16;
        let got = tune(&r).unwrap();
        assert!(!got.trials[0].settled);
        assert!(got.warning.contains("did not settle"));
        assert!(serde_json::to_string(&got).is_ok());
    }
}
