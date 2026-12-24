#include "sim.h"
#include <algorithm>
#include <cmath>
#include <limits>

namespace {
constexpr std::size_t kMaxKnots = 2048;
constexpr double kMaxSteps = 1000000;

bool finite_plant(const Plant& p) {
    return std::isfinite(p.max_velocity) && p.max_velocity > 0 &&
           std::isfinite(p.time_constant) && p.time_constant > 0 &&
           std::isfinite(p.deadzone) && p.deadzone >= 0 && p.deadzone < 127 &&
           std::isfinite(p.dt) && p.dt > 0 &&
           std::isfinite(p.max_output) && p.max_output > 0 && p.max_output <= 127;
}

Knot at(const Knot* knots, std::size_t n, double x) {
    if (n == 1 || x <= knots[0].setpoint) return knots[0];
    if (x >= knots[n-1].setpoint) return knots[n-1];
    const Knot* hi = std::lower_bound(knots, knots+n, x,
        [](const Knot &k, double value) {return k.setpoint < value;});
    const Knot& lo = hi[-1];
    const double f = (x-lo.setpoint)/(hi->setpoint-lo.setpoint);
    // Convex interpolation also handles large opposite-sign finite input coefficients.
    const auto lerp = [f](double a, double b) {return (1-f)*a + f*b;};
    return {x, lerp(lo.kp, hi->kp), lerp(lo.ki, hi->ki), lerp(lo.kd, hi->kd)};
}

struct Propagation { double response, displacement; };
Propagation coeff(double tau, double t) {
    const double x = t/tau;
    // delta v = (v_inf-v0)*(1-exp(-t/tau));
    // delta p = v0*t + (v_inf-v0)*(t-tau*(1-exp(-t/tau))).
    // A series for the second coefficient avoids subtracting near-equals at tiny t/tau.
    const double a = -std::expm1(-x);
    const double b = x < 1e-4 ? t*x*(.5 - x/6 + x*x/24) : t-tau*a;
    return {a,b};
}
}

namespace {
int simulate_internal(Plant p, const Knot* ks, size_t n, int mode,
             double target, double duration, Sample* samples, size_t cap, Metrics* metrics,
             double windup_range, int sign_flip_reset, double quantum, int delay_ticks) {
    if (!metrics || !ks || n == 0 || n > kMaxKnots || !finite_plant(p) ||
        mode < SIM_STATIC || mode > SIM_ERROR_MAGNITUDE ||
        !std::isfinite(target) || !std::isfinite(duration) || duration <= 0 ||
        !std::isfinite(windup_range) || windup_range < 0 ||
        (sign_flip_reset != 0 && sign_flip_reset != 1) || (!samples && cap != 0) ||
        !std::isfinite(quantum) || quantum<0 || delay_ticks<0 || delay_ticks>2)
        return SIM_INVALID;
    for (size_t i=0; i<n; ++i) {
        if (!std::isfinite(ks[i].setpoint) || ks[i].setpoint < 0 ||
            (i && ks[i].setpoint <= ks[i-1].setpoint) ||
            !std::isfinite(ks[i].kp) || !std::isfinite(ks[i].ki) || !std::isfinite(ks[i].kd))
            return SIM_INVALID;
    }
    const double ratio = duration/p.dt;
    if (!std::isfinite(ratio) || ratio > kMaxSteps) return SIM_INVALID;
    // Snap floating roundoff to the neighboring gridpoint without inventing a last tick.
    const auto steps = static_cast<size_t>(std::max(1.,std::ceil(ratio-8*std::numeric_limits<double>::epsilon()*std::max(1.,ratio))));
    if (samples && cap < steps+1) return SIM_BUFFER_SMALL;
    const double magnitude = std::fabs(target);
    const double scale = std::max(magnitude,0.05);
    const double tolerance = std::max(0.05,0.02*magnitude);
    const double direction = target < 0 ? -1 : 1;
    const Knot fixed = mode == SIM_STATIC ? ks[0] : at(ks,n,magnitude);
    const Propagation full = coeff(p.time_constant,p.dt);
    double position=0, velocity=0, previous_error=0, integral=0, u=0;
    double overshoot=0, peak=0, in_band_since=magnitude<=tolerance ? 0 : -1;
    double iae=0, effort=0, churn=0, last_u=0;
    // At rest, both preceding timestamps hold zero position. At each tick
    // retrieve the chosen delayed measurement before shifting this history.
    double previous_position=0, previous2_position=0;
    for (size_t i=0; i<steps; ++i) {
        const double t = i*p.dt;
        const double h = i+1==steps ? duration-t : p.dt;
        const auto c = i+1==steps ? coeff(p.time_constant,h) : full;
        const double true_error = target-position;
        double measured = delay_ticks==2 ? previous2_position : delay_ticks==1 ? previous_position : position;
        previous2_position=previous_position;
        previous_position=position;
        if (quantum>0) measured=std::round(measured/quantum)*quantum;
        const double error = target-measured;
        if (!std::isfinite(error)) return SIM_NONFINITE;
        const Knot k = mode == SIM_ERROR_MAGNITUDE ? at(ks,n,std::fabs(error)) : fixed;
        // Plain PID sums raw errors and multiplies by kI at output. Scheduled PID
        // sums each weighted error, so a changing kI never rescales history.
        integral += mode==SIM_STATIC ? error : k.ki*error;
        if ((sign_flip_reset && ((error<0)!=(previous_error<0))) ||
            (windup_range>0 && std::fabs(error)>windup_range)) integral=0;
        const double raw = k.kp*error + (mode==SIM_STATIC ? k.ki*integral : integral)
                                     + k.kd*(error-previous_error);
        if (!std::isfinite(raw) || !std::isfinite(integral)) return SIM_NONFINITE;
        u = std::clamp(raw,-p.max_output,p.max_output);
        if (samples) samples[i]={t,target,position,u};
        previous_error=error;
        const double speed_fraction = std::max(0.,std::fabs(u)-p.deadzone)/(127.-p.deadzone);
        const double v_inf = std::copysign(speed_fraction*p.max_velocity,u);
        const double dv = v_inf-velocity;
        position += velocity*h + dv*c.displacement;
        velocity += dv*c.response;
        if (!std::isfinite(position) || !std::isfinite(velocity)) return SIM_NONFINITE;
        const double abs_error = std::fabs(target-position);
        const double delta = (position-target)*direction;
        overshoot = std::max(overshoot,delta);
        peak = std::max(peak,std::fabs(u));
        if (abs_error>tolerance) in_band_since=-1;
        else if (in_band_since<0) in_band_since=i+1==steps ? duration : (i+1)*p.dt;
        iae += 0.5*h*(std::fabs(true_error)/scale + abs_error/scale);
        effort += h*(u/p.max_output)*(u/p.max_output);
        churn += std::fabs(u-last_u)/p.max_output;
        last_u=u;
    }
    if (samples) samples[steps]={duration,target,position,u}; // last interval's held input
    const bool settled = in_band_since>=0 && duration-in_band_since+1e-12>=0.15;
    const double settling = settled ? in_band_since : duration;
    const double final_error = std::fabs(target-position);
    const double score = iae/duration + 3*overshoot/scale + 2.5*final_error/scale +
                         0.3*settling/duration + (settled?0.:0.75) +
                         0.015*effort/duration + 0.002*churn;
    if (!std::isfinite(score)) return SIM_NONFINITE;
    *metrics={score,final_error,overshoot,settling,peak,settled?1:0};
    return static_cast<int>(steps+1);
}

} // namespace

extern "C" int simulate_with_pid_options(Plant p, const Knot* ks, size_t n, int mode,
             double target, double duration, Sample* samples, size_t cap, Metrics* metrics,
             double windup_range, int sign_flip_reset) {
    return simulate_internal(p,ks,n,mode,target,duration,samples,cap,metrics,windup_range,sign_flip_reset,0.,0);
}

extern "C" int simulate_with_sensor_options(Plant p, const Knot* ks, size_t n, int mode,
             double target, double duration, Sample* samples, size_t cap, Metrics* metrics,
             double measurement_quantum, int feedback_delay_ticks) {
    return simulate_internal(p,ks,n,mode,target,duration,samples,cap,metrics,3.,1,measurement_quantum,feedback_delay_ticks);
}

extern "C" int simulate(Plant p, const Knot* ks, size_t n, int mode,
             double target, double duration, Sample* samples, size_t cap, Metrics* metrics) {
    return simulate_with_pid_options(p,ks,n,mode,target,duration,samples,cap,metrics,3.,1);
}
