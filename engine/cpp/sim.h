#ifndef PLUSLIB_TUNER_SIM_H
#define PLUSLIB_TUNER_SIM_H

#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

/* All state belongs to the caller. This interface never controls hardware. */
typedef struct Plant {
    double max_velocity;  /* units/s at 127 command units, not at the cap */
    double time_constant; /* seconds; first-order velocity lag */
    double deadzone;      /* raw positive motor command, [0, 127) */
    double dt;            /* controller update interval, seconds (normally .010) */
    double max_output;    /* absolute output cap, (0, 127] */
} Plant;

typedef struct Knot { double setpoint, kp, ki, kd; } Knot;
typedef struct Sample { double time, target, position, output; } Sample;
typedef struct Metrics {
    double score;         /* lower is better; time-normalized score */
    double final_error;   /* absolute position error, units */
    double overshoot;     /* maximum position beyond signed target, units */
    double settling_time; /* seconds to enter and remain in terminal band, duration if not settled */
    double peak_output;   /* absolute command */
    int settled;          /* 0 or 1 */
} Metrics;

enum { SIM_STATIC = 0, SIM_MOTION_SETPOINT = 1, SIM_ERROR_MAGNITUDE = 2 };
enum { SIM_INVALID = -1, SIM_BUFFER_SMALL = -2, SIM_NONFINITE = -3 };
/* Ordered non-negative setpoints; one or more. All gains must be finite.
   Sample[0] is the initial position and command at t=0; terminal sample is
   always present. Pass NULL,0 to run a metrics-only simulation. On success
   returns sample count, even in metrics-only mode. On error metrics is unchanged.
   Default PlusLib chassis options: windup range 3; reset integral on sign flip. */
int simulate(Plant plant, const Knot* knots, size_t count, int mode,
             double target, double duration, Sample* samples, size_t capacity, Metrics* metrics);

/* More control for standalone APIs. Zero windup_range disables range reset.
   sign_flip_reset must be 0 or 1. */
int simulate_with_pid_options(Plant plant, const Knot* knots, size_t count, int mode,
             double target, double duration, Sample* samples, size_t capacity, Metrics* metrics,
             double windup_range, int sign_flip_reset);

/* Simulated sensor stress only: quantized position feedback and up to two
   additional update intervals of feedback delay. Metrics and samples still
   report the actual model position. Zero quantum/delay reproduces simulate(). */
int simulate_with_sensor_options(Plant plant, const Knot* knots, size_t count, int mode,
             double target, double duration, Sample* samples, size_t capacity, Metrics* metrics,
             double measurement_quantum, int feedback_delay_ticks);

#ifdef __cplusplus
}
#endif
#endif
