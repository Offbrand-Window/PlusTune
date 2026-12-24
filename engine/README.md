# plus-tune engine

The desktop app launches this local Rust CLI. It never sends commands to a robot. The C++17 simulator is statically linked into the executable, not loaded from a plugin or remote service.

## Reproduce a run

```sh
cargo build --locked --release
printf '%s\n' '{"mode":"motionSetpoint","targets":[12,24,48],"maxVelocity":60,"timeConstant":0.2,"deadzone":5,"dt":0.01,"maxOutput":80,"duration":4,"initial":{"kp":8,"ki":0,"kd":4},"budget":120}' | target/release/plus-tune > result.json
target/release/plus-tune --identify < ../bridge/synthetic-step.csv
cargo test --locked
```

Use `--offline` once Cargo's locked dependencies are cached. The schema deliberately rejects unknown request fields to catch misspellings rather than quietly reverting to defaults. The process returns a single JSON object on success or a nonzero exit with a human-readable message on stderr.

### Inputs

- `mode`: `static`, `motionSetpoint`, or `errorMagnitude`.
- `targets`: 1–12 distinct signed motion deltas; magnitude 0.05–2000, all using the same units (e.g., inches *or* degrees). Multiple directions can share one magnitude.
- `maxVelocity`: positive estimated free speed at raw 127, in position units per second. `timeConstant`: velocity lag in seconds. `deadzone`: raw command below which the model cannot move.
- `maxOutput`: raw command cap (1–127 and above the deadzone). `duration`: trial horizon (0.2–20 s). `dt`: controller update interval (0.002–0.05 s). Do not copy gains between intervals; the PlusLib chassis typically runs at 0.01 s. A logger's timestamp spacing need not equal the controller interval.
- `initial`: known baseline gains. Nonnegative finite bounds: P ≤ 512, I ≤ 8, D ≤ 4096. These are numerical search ceilings, **not** suggested gains.
- `budget`: 16–1000 candidate-table proposals, including the baseline. Duplicate incumbent proposals are skipped.

### Search and interpretation

1. Evaluate the baseline at every requested signed target. Static PID produces one row. Motion-setpoint PID evaluates an independent fixed triplet at each requested magnitude (both directions share a row); the search combines the stronger rows without worsening the aggregate objective. Error-magnitude PID creates a zero row and a row for every requested magnitude; every change is scored across complete trajectories so switching gains during the stop is accounted for.
2. Seed candidates using approximate damped pole placements for a velocity lag and position integrator. Bounded deterministic search refines P/I/D individually and together. Scheduled search also tries smooth cross-table tilts. No random hardware excitation or neural service is involved; this finite search is not a proof of a globally optimal tune.
3. Each trial runs on the nominal plant and two deliberately perturbed models: 10% slower free speed/20% more lag with **one tick** of feedback delay, and 10% faster/20% less lag with **two ticks** of delay. Both stress cases use a reference measurement quantum of 5% of full-speed travel in one tick. The quantum is a modeling assumption, not a measured specification. A sensitivity penalty disfavors gains that amplify that small measurement error into large output changes. Stress tests are illustrative, not certified stability margins.
4. Per target, use 70% nominal response cost + 30% worst-case cost + the sensitivity penalty. Across targets, use 80% average + 20% worst. `baselineScore` and `score` use the exact same target/model set and cost. Lower is better. There is no equivalent “percent accurate” robot metric. See [simulator notes](cpp/README.md) for the response cost and controller equation.
5. `trials` contains nominal predictions, one per requested signed motion, in the requested order. `validationTrials` tests *untrained* midpoints for each direction represented. Nominal scores are provided separately. Overshoot and absolute final error are in position units, settling time in seconds. A trial's `settled` flag distinguishes an actual settling time from the horizon. The chart receives up to 401 samples per trace; all metrics are computed at native simulation rate.
6. Inspect the warnings, baseline traces, held-out midpoints, and worst individual runs. The objective can trade nominal performance for robustness and one target for another. Not all mechanisms match this model: backlash, gravity loads and wheel slip can dominate. Keep known-good gains and verify on your own robot at reduced output first.
