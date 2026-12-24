//! Fit an integrating first-order velocity plant to a timestamped, held-input trace.
//! Fits window displacements rather than pointwise derivatives of noisy encoders.
use serde::Serialize;
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FittedPlant {
    pub trace: Vec<TraceSample>,
    pub max_velocity: f64,
    pub time_constant: f64,
    pub deadzone: f64,
    pub dt: f64,
    pub fit_r2: f64,
    pub position_rmse: f64,
    pub sample_count: usize,
    pub warning: String,
}
#[derive(Debug, Serialize)]
pub struct TraceSample {
    time: f64,
    position: f64,
    predicted: f64,
    output: f64,
}
#[derive(Clone, Copy)]
struct Row {
    t: f64,
    x: f64,
    u: f64,
}
const INVALID:&str="Use a step log with exactly time,position,output (seconds, measured position, raw command -127..127).";
fn rows(csv: &str) -> Result<Vec<Row>, String> {
    if csv.len() > 4 * 1024 * 1024 {
        return Err("Step log exceeds 4 MiB.".into());
    }
    let mut lines = csv
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|s| !s.trim().is_empty());
    let h = lines
        .next()
        .ok_or(INVALID)?
        .split(',')
        .map(str::trim)
        .collect::<Vec<_>>();
    if h != ["time", "position", "output"] {
        return Err(INVALID.into());
    }
    let mut v: Vec<Row> = Vec::new();
    for (i, l) in lines.enumerate() {
        if i >= 8192 {
            return Err("Limit each calibration to 8192 samples.".into());
        }
        let mut a = l
            .split(',')
            .map(|s| s.trim().parse::<f64>().ok().filter(|x| x.is_finite()));
        let r = Row {
            t: a.next().flatten().ok_or(INVALID)?,
            x: a.next().flatten().ok_or(INVALID)?,
            u: a.next().flatten().ok_or(INVALID)?,
        };
        if a.next().is_some() || r.u.abs() > 127.0 || r.x.abs() > 1e9 || r.t < 0.0 || r.t > 1e10 {
            return Err(format!("Invalid value on CSV line {}.", i + 2));
        }
        if let Some(prev) = v.last() {
            let dt = r.t - prev.t;
            if !(0.0005..=0.251).contains(&dt) {
                return Err(format!(
                    "Timestamps must rise by 0.5–250 ms (line {}).",
                    i + 2
                ));
            }
        }
        v.push(r)
    }
    if v.len() < 30 {
        return Err("Need at least 30 time samples.".into());
    }
    let first = v[0];
    for r in &mut v {
        r.t -= first.t;
        r.x -= first.x;
    }
    let total = v.last().unwrap().t;
    if !(1.0..=120.0).contains(&total) {
        return Err("Use a 1–120 second step log.".into());
    }
    if v.iter().take_while(|r| r.t < 0.15).any(|r| r.u.abs() > 0.5) {
        return Err("Start stationary with zero command for at least 150 ms.".into());
    }
    let (lo, hi) = v
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), r| {
            (lo.min(r.x), hi.max(r.x))
        });
    if hi - lo < 1e-4 {
        return Err("No measurable position change.".into());
    }
    if v.iter()
        .take_while(|r| r.t < 0.15)
        .any(|r| r.x.abs() > 0.015 * (hi - lo) + 1e-4)
    {
        return Err("Robot was moving at the start. Begin from rest.".into());
    }
    Ok(v)
}
#[derive(Clone, Copy)]
struct Candidate {
    cost: f64,
    tau: f64,
    d: f64,
    g: f64,
    r2: f64,
    rmse: f64,
}
fn estimate(v: &[Row], tau: f64, d: f64, step: &[f64]) -> Option<Candidate> {
    let mut vel = 0.;
    let mut x = 0.;
    let mut anchor = 0usize;
    let mut ax = 0.;
    let (mut xy, mut xx, mut yy, mut sy, mut n) = (0., 0., 0., 0., 0usize);
    let (mut px, mut pxx, mut pyy) = (0., 0., 0.);
    for (i, w) in v.windows(2).enumerate() {
        let dt = w[1].t - w[0].t;
        let u = w[0].u;
        let a = u.signum() * (u.abs() - d).max(0.) / (127. - d);
        let c = step[i];
        x += a * dt + (vel - a) * tau * c;
        vel += (a - vel) * c;
        px += x * w[1].x;
        pxx += x * x;
        pyy += w[1].x * w[1].x;
        // Normalize mean window speed; prevents final-position drift hiding a bad transient.
        let span = w[1].t - v[anchor].t;
        if span >= 0.075 || i + 2 == v.len() && span >= 0.035 {
            let p = (x - ax) / span;
            let y = (w[1].x - v[anchor].x) / span;
            xx += p * p;
            xy += p * y;
            yy += y * y;
            sy += y;
            n += 1;
            ax = x;
            anchor = i + 1;
        }
    }
    if n < 10 || xx < 1e-12 || yy < 1e-12 || xy <= 0. {
        return None;
    }
    let g = xy / xx;
    if !g.is_finite() || g < 0.0001 || g > 1e6 {
        return None;
    }
    let rss = (yy - 2. * g * xy + g * g * xx).max(0.);
    let tss = yy - sy * sy / (n as f64);
    if tss <= 1e-12 {
        return None;
    }
    let prss = (pyy - 2. * g * px + g * g * pxx).max(0.);
    let cost = rss / tss + 0.1 * prss / pyy.max(1e-10);
    Some(Candidate {
        cost,
        tau,
        d,
        g,
        r2: 1. - rss / tss,
        rmse: (prss / ((v.len() - 1) as f64)).sqrt(),
    })
}
pub fn identify(csv: &str) -> Result<FittedPlant, String> {
    let v = rows(csv)?;
    let mut times = v.windows(2).map(|w| w[1].t - w[0].t).collect::<Vec<_>>();
    times.sort_by(f64::total_cmp);
    let dt = times[times.len() / 2];
    let mut levels = Vec::new();
    let mut begin = 0;
    for end in 1..v.len() {
        if (v[end].u - v[begin].u).abs() > 0.5 || end + 1 == v.len() {
            if v[end].t - v[begin].t >= 0.15 && v[begin].u.abs() >= 6. {
                levels.push(v[begin].u)
            }
            begin = end;
        }
    }
    if levels.len() < 2 {
        return Err("Hold at least two distinct nonzero command magnitudes for 150 ms each (e.g. 24 and 48).".into());
    }
    let low = levels.iter().map(|v| v.abs()).fold(127., f64::min);
    let high = levels.iter().map(|v| v.abs()).fold(0., f64::max);
    if high - low < 8. {
        return Err("At least two held command magnitudes separated by 8 raw units are needed to estimate deadband.".into());
    }
    // Allow the lowest level to be below friction, but refuse estimates supported by only one actual moving level.
    let tmin = (dt * 0.35).max(0.005);
    let tmax = (v.last().unwrap().t * 0.5).min(4.);
    let mut best = Candidate {
        cost: f64::INFINITY,
        tau: 0.,
        d: 0.,
        g: 0.,
        r2: 0.,
        rmse: 0.,
    };
    let limit = (high - 2.).min(110.);
    let eval = |tau: f64, ds: Vec<f64>, best: &mut Candidate| {
        let step = v
            .windows(2)
            .map(|w| -(-(w[1].t - w[0].t) / tau).exp_m1())
            .collect::<Vec<_>>();
        for d in ds {
            if let Some(c) = estimate(&v, tau, d, &step) {
                if c.cost < best.cost {
                    *best = c;
                }
            }
        }
    };
    for i in 0..27 {
        let tau = tmin * (tmax / tmin).powf((i as f64) / 26.);
        eval(
            tau,
            (0..=20).map(|j| limit * j as f64 / 20.).collect(),
            &mut best,
        );
    }
    if !best.cost.is_finite() {
        return Err(
            "No positive model fit. Check sensor direction, units, and motor commands.".into(),
        );
    }
    let mut logstep = (tmax / tmin).ln() / 26.;
    let mut dstep = limit / 20.;
    for _ in 0..4 {
        let b = best;
        for i in -3..=3 {
            let t = (b.tau * ((i as f64) * logstep / 3.).exp()).clamp(tmin, tmax);
            eval(
                t,
                (-3..=3)
                    .map(|j| (b.d + j as f64 * dstep / 3.).clamp(0., limit))
                    .collect(),
                &mut best,
            );
        }
        logstep /= 2.7;
        dstep /= 2.7;
    }
    if best.r2 < 0.82 {
        return Err(format!("Low model fit (velocity R² {:.2}). Check encoder direction, traction, units and step timing; repeat before tuning.",best.r2));
    }
    let mut active = levels
        .iter()
        .map(|f| f.abs())
        .filter(|f| *f > best.d + 2.)
        .collect::<Vec<_>>();
    active.sort_by(f64::total_cmp);
    if active.is_empty() || active.last().unwrap() - active[0] < 6. {
        return Err("Not enough moving command levels above the fitted deadband; repeat with a second allowed amplitude.".into());
    }
    if best.tau >= tmax * 0.985 {
        return Err(
            "Lag estimate reached the search limit; a longer step capture is needed.".into(),
        );
    }
    let mut w=String::from("Model estimate only. Check candidate gains on the robot at a capped output before using them in an autonomous routine.");
    if best.tau < dt * 0.6 {
        w.push_str(" Lag is near the sampling limit.");
    }
    if !levels.iter().any(|v| *v < 0.) || !levels.iter().any(|v| *v > 0.) {
        w.push_str(" Only one motion direction was measured.");
    }
    if high < 100. {
        w.push_str(" Full-command speed is extrapolated beyond the captured levels.");
    }
    if best.g > 5000. || best.g < 0.05 {
        return Err("Fitted speed exceeds the tuner range. Use inches or degrees instead of raw encoder counts.".into());
    }
    let stride = (v.len() - 1).div_ceil(499);
    let mut trace = Vec::new();
    let (mut x, mut vel) = (0., 0.);
    for (i, r) in v.iter().enumerate() {
        if i % stride == 0 || i + 1 == v.len() {
            trace.push(TraceSample {
                time: r.t,
                position: r.x,
                predicted: x,
                output: r.u,
            });
        }
        if let Some(next) = v.get(i + 1) {
            let dt = next.t - r.t;
            let a = best.g * r.u.signum() * (r.u.abs() - best.d).max(0.) / (127. - best.d);
            let c = -(-dt / best.tau).exp_m1();
            x += a * dt + (vel - a) * best.tau * c;
            vel += (a - vel) * c;
        }
    }
    Ok(FittedPlant {
        trace,
        max_velocity: best.g,
        time_constant: best.tau,
        deadzone: best.d,
        dt,
        fit_r2: best.r2,
        position_rmse: best.rmse,
        sample_count: v.len(),
        warning: w,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_fixture() {
        let r = identify(include_str!("../../bridge/synthetic-step.csv")).unwrap();
        assert!((r.max_velocity - 54.).abs() < 1., "{r:?}");
        assert!((r.time_constant - 0.18).abs() < 0.01);
        assert!((r.deadzone - 7.).abs() < 0.5);
        assert!(r.fit_r2 > 0.995);
    }
    #[test]
    fn refuses_bad_logs() {
        for s in ["", "time,position,output\n0,nan,0", "bad,header\n1,2"] {
            assert!(identify(s).is_err())
        }
        let fixture = include_str!("../../bridge/synthetic-step.csv");
        // Work on CSV records rather than literal LF delimiters: Git may check
        // this fixture out as CRLF on Windows.
        let mut changed = 0;
        let corrupted: Vec<_> = fixture
            .lines()
            .map(|line| {
                if let Some(prefix) = line.strip_suffix(",24") {
                    changed += 1;
                    format!("{prefix},48")
                } else if let Some(prefix) = line.strip_suffix(",-24") {
                    changed += 1;
                    format!("{prefix},-48")
                } else {
                    line.to_owned()
                }
            })
            .collect();
        assert!(changed > 0, "fixture must contain the intended corruption");
        for newline in ["\n", "\r\n"] {
            let mut log = corrupted.join(newline);
            log.push_str(newline);
            assert!(identify(&log).is_err());
        }
    }
    #[test]
    fn accepts_crlf_fixture() {
        let fixture = include_str!("../../bridge/synthetic-step.csv");
        let log = fixture.lines().collect::<Vec<_>>().join("\r\n") + "\r\n";
        let fitted = identify(&log).unwrap();
        let expected = identify(fixture).unwrap();
        assert_eq!(fitted.sample_count, expected.sample_count);
        assert_eq!(fitted.max_velocity, expected.max_velocity);
        assert_eq!(fitted.time_constant, expected.time_constant);
        assert_eq!(fitted.deadzone, expected.deadzone);
    }
}
