# Control-loop simulator

This small C++17 library models one **position axis** of a VEX drivetrain or mechanism. It has a C-compatible ABI (`sim.h`) for Rust and no third-party dependencies. All runs begin stationary at coordinate 0 and apply one signed step target. There is no serial, motor, or hardware interface.

## Plant

For motor command `u` in raw VEX power units, steady-state velocity is zero in the dead zone and otherwise

```text
v_inf = sign(u) × max_velocity × (abs(u) − deadzone) / (127 − deadzone)
dv/dt = (v_inf − v) / time_constant;   dx/dt = v
```

Each interval is integrated analytically, with motor output held between PID updates. Units are consistent within a run: inches/inches per second for linear travel, or degrees/degrees per second for rotation. `max_velocity` means *at 127*, not at the slider's motor cap. `max_output` caps commands (it is not millivolts). The velocity lag models acceleration and deceleration, not detailed gearing, slip, backlash, battery sag, gravity, or yaw coupling. Measured characterization is preferable to presets. Use supervised low-power field validation after simulation.

## PID and schedules

The default controller models PlusLib 0.2.0's chassis-like per-tick gains: previous error and integral begin at zero, so the first derivative update includes the initial step. The default windup range is 3 position units and reset-on-sign-flip is enabled (zero is considered positive). The static controller accumulates raw error; the scheduled controller accumulates the currently weighted Ki contribution. It does not reweight past history. The output cap is applied *after* computing PID. There is no conditional integration on output clipping, no rate-based derivative scaling, no slew limiter, no gravity feedforward, and no artificial encoder noise. Field controllers must use the same cycle interval (normally 10 ms), windup settings and output cap. `simulate_with_pid_options` lets custom clients change the windup range and sign-flip behavior; the normal entry point uses defaults.

`SIM_STATIC` takes the first row's gains. `SIM_MOTION_SETPOINT` selects by abs(initial target displacement) once. `SIM_ERROR_MAGNITUDE` selects by abs(current error) every tick. Tables are expected in increasing order; coefficients are linearly interpolated and clamped to endpoints. All errors keep their signs.

## Sensor robustness variant

The optional `simulate_with_sensor_options` call (same ABI arguments, followed by measurement quantum and extra feedback-delay ticks) tests quantized position feedback and up to two ticks of simulated feedback latency. With both values zero, it is identical to `simulate`. All three gain-selection modes work using the resulting measured error, while the objective and returned trajectory still use the underlying true modeled position. This is one deterministic robustness check, not a substitute for measured uncertainty, random sensor noise, or physical testing.

## Samples and score

On success, `simulate` returns the number of samples (initial, every full tick and terminal; possibly one partial final interval). A sample holds the position at its timestamp and the command applied until the next sample. The terminal sample repeats the preceding interval's command. For scoring without allocations, pass null sample storage with capacity 0. Input and metrics must be valid. The function never writes beyond caller storage, and is reentrant. A negative result indicates invalid inputs, insufficient capacity, or a nonfinite computation; discard any trace on error.

Overshoot and final error are **absolute position units**, not percentages. Settling time is the first sampled point after which position stays inside ±max(2% of |target|, 0.05 units) for the rest of the run, with at least 150 ms observed in band. Unsettled runs set `settled=0` and `settling_time=duration`. Peak command is reported after clipping. The score, lower-is-better, combines normalized integrated absolute error, overshoot, terminal error, settling time, an unsettled penalty, small energy and command-variation costs. The weights and fixed tolerances are engineering preferences for **position** control, not guarantees of field accuracy.

```bash
clang++ -std=c++17 -O2 -Wall -Wextra -pedantic simulation.cpp tests/test_sim.cpp -o /tmp/pluslib-tuner-sim-test
/tmp/pluslib-tuner-sim-test
```
