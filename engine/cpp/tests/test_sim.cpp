#include "../sim.h"
#include <algorithm>
#include <cassert>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <future>
#include <limits>
#include <vector>

namespace {
const Plant plant{60,.14,5,.010,85};
bool close(double a,double b,double e=1e-9) {return std::fabs(a-b) <= e*(1+std::max(std::fabs(a),std::fabs(b)));}
struct Run { std::vector<Sample> samples; Metrics metrics; };
Run run(Plant p,std::vector<Knot> knots,int mode,double target,double duration) {
    Run r{};
    int size = simulate(p,knots.data(),knots.size(),mode,target,duration,nullptr,0,&r.metrics);
    assert(size>0);
    r.samples.resize(static_cast<std::size_t>(size));
    Metrics no_trace = r.metrics;
    int filled = simulate(p,knots.data(),knots.size(),mode,target,duration,r.samples.data(),r.samples.size(),&r.metrics);
    assert(filled==size);
    assert(r.metrics.score==no_trace.score && r.metrics.final_error==no_trace.final_error);
    return r;
}
void first_order_analytical_response() {
    Plant p=plant; p.max_output=63.5; p.dt=.01;
    const auto r=run(p,{{0,1e5,0,0}}, SIM_STATIC,10000,1.013);
    const double ss = (p.max_output-p.deadzone)/(127-p.deadzone)*p.max_velocity;
    const double t=r.samples.back().time;
    assert(r.samples.size()==103);
    assert(close(r.samples[0].time,0) && r.samples[0].position==0);
    assert(close(t,1.013));
    for (auto s:r.samples) {
        const double expected=ss*(s.time-p.time_constant*(1-std::exp(-s.time/p.time_constant)));
        assert(close(s.position,expected) && s.output==p.max_output);
    }
    assert(r.metrics.settled==0 && r.metrics.settling_time==t);
    const auto micro=run({60,10000,0,.0001,100},{{0,1e5,0,0}},SIM_STATIC,1000,.002);
    const double small_t=micro.samples.back().time, tau=10000, v=60*100./127;
    const long double exact=v*(small_t+tau*std::expm1(-static_cast<long double>(small_t)/tau));
    assert(micro.samples.back().position>0 && std::fabs(micro.samples.back().position-exact)<1e-15);
}
void gain_modes() {
    const std::vector<Knot> ks={{0,1,.004,3},{20,5,.02,7},{40,7,.04,11}};
    auto fixed=run(plant,ks,SIM_MOTION_SETPOINT,30,2);
    auto interp=run(plant,{{0,6,.03,9}},SIM_STATIC,30,2);
    auto dynamic=run(plant,ks,SIM_ERROR_MAGNITUDE,30,2);
    double max_diff=0;
    for(size_t i=0;i<fixed.samples.size();++i) {
        assert(close(fixed.samples[i].output,interp.samples[i].output));
        max_diff=std::max(max_diff,std::fabs(dynamic.samples[i].position-fixed.samples[i].position));
    }
    assert(max_diff>0.3);
    // Clamp the fixed-anchor lookup past the last setpoint.
    auto last=run(plant,{{0,7,.04,11}},SIM_STATIC,76,3);
    auto clamped=run(plant,ks,SIM_MOTION_SETPOINT,76,3);
    assert(close(last.metrics.score,clamped.metrics.score));
    // With constant gains, all strategies are equivalent.
    auto s=run(plant,{{0,3,.02,8}},SIM_STATIC,7,4);
    auto d=run(plant,{{0,3,.02,8}},SIM_ERROR_MAGNITUDE,7,4);
    assert(close(s.metrics.score,d.metrics.score));
    // The controller uses differences PER TICK, not a derivative divided by dt.
    auto kick=run(plant,{{0,1,0,2}},SIM_STATIC,2,.02);
    assert(kick.samples[0].output==6);
    auto weighted=run(plant,{{0,0,.01,0},{2,0,.11,0}},SIM_ERROR_MAGNITUDE,1,.02);
    assert(close(weighted.samples[0].output,.06));
    assert(close(weighted.samples[1].output,.12)); // under the plant deadzone, position unchanged
    auto reverse=run(plant,{{0,0,.06,0}},SIM_STATIC,-1,.02);
    assert(reverse.samples[0].output==0 && close(reverse.samples[1].output,-.06)); // sign-flip-reset
    auto wi=run(plant,{{0,0,2,0}},SIM_STATIC,8,1);
    assert(wi.metrics.peak_output==0); // integral outside windup range is cleared
}
void score_and_bounds() {
    const std::vector<Knot> good={{0,15,.05,85}};
    auto stable=run(plant,good,SIM_STATIC,24,4);
    auto stiff=run(plant,{{0,120,1,0}},SIM_STATIC,24,4);
    auto stuck=run(plant,{{0,0,0,0}},SIM_STATIC,24,4);
    assert(stable.metrics.settled);
    assert(stable.metrics.score < stuck.metrics.score && stable.metrics.score < stiff.metrics.score);
    assert(stable.metrics.settling_time < 4 && stable.metrics.final_error <= 0.48);
    assert(stiff.metrics.overshoot>stable.metrics.overshoot);
    assert(stable.metrics.peak_output<=plant.max_output);
    assert(stuck.metrics.final_error==24 && !stuck.metrics.settled);
    auto zero=run(plant,good,SIM_STATIC,0,1);
    assert(zero.metrics.score==0 && zero.metrics.settled && zero.metrics.settling_time==0);
    auto short_run=run(plant,good,SIM_STATIC,0,.13);
    assert(!short_run.metrics.settled);
    auto a=run(plant,{{0,9,0,50}},SIM_STATIC,14,3);
    auto b=run(plant,{{0,9,0,50}},SIM_STATIC,-14,3);
    assert(close(a.metrics.score,b.metrics.score));
    for (size_t i=0;i<a.samples.size();++i) {
        assert(close(a.samples[i].position,-b.samples[i].position));
        assert(close(a.samples[i].output,-b.samples[i].output));
    }
}
void sensor_options() {
    const Knot gain{0,8,.05,13};
    Metrics original{}, unchanged{}, stressed{};
    Sample a[201]{}, b[201]{}, c[201]{};
    assert(simulate(plant,&gain,1,SIM_STATIC,24,2,a,201,&original)==201);
    assert(simulate_with_sensor_options(plant,&gain,1,SIM_STATIC,24,2,b,201,&unchanged,0,0)==201);
    assert(original.score==unchanged.score);
    for(int i=0;i<201;++i) assert(a[i].position==b[i].position && a[i].output==b[i].output);
    assert(simulate_with_sensor_options(plant,&gain,1,SIM_ERROR_MAGNITUDE,24,2,c,201,&stressed,.06,2)==201);
    assert(stressed.score!=original.score);
    double prev=0, integral=0, iae=0;
    for(int i=0;i<200;++i) {
        const double actual_error=24-c[i].position;
        const double e=24-std::round((i<2?0.:c[i-2].position)/.06)*.06;
        integral+=gain.ki*e;
        if((e<0)!=(prev<0) || std::fabs(e)>3.) integral=0;
        const double u=std::clamp(gain.kp*e+integral+gain.kd*(e-prev),-plant.max_output,plant.max_output);
        assert(close(c[i].output,u));
        prev=e;
        iae+=.01*(std::fabs(actual_error)+std::fabs(24-c[i+1].position))/2.;
    }
    assert(close(stressed.final_error,std::fabs(24-c[200].position)));
    assert(simulate_with_sensor_options(plant,&gain,1,SIM_STATIC,24,2,nullptr,0,&stressed,1,3)==SIM_INVALID);
    assert(simulate_with_sensor_options(plant,&gain,1,SIM_STATIC,24,2,nullptr,0,&stressed,-1,1)==SIM_INVALID);
    assert(simulate_with_sensor_options(plant,&gain,1,SIM_STATIC,24,2,nullptr,0,&stressed,0,-1)==SIM_INVALID);
    (void)iae;
}
void invalid_input() {
    Knot k[2]={{0,2,.4,9},{12,2,.4,9}};
    Metrics m{42,42,42,42,42,42};
    Sample s[4]={{123.,0.,0.,0.}};
    assert(simulate(plant,k,2,0,10,2,s,4,&m)==SIM_BUFFER_SMALL);
    assert(m.score==42 && s[0].time==123.);
    const auto invalid=[&](Plant p) {return simulate(p,k,2,0,2,1,nullptr,0,&m)==SIM_INVALID;};
    Plant p=plant; p.dt=0; assert(invalid(p));
    p=plant; p.max_output=128; assert(invalid(p));
    p=plant; p.time_constant=std::nan(""); assert(invalid(p));
    p=plant; p.deadzone=127; assert(invalid(p));
    p=plant; p.dt=1e-12; assert(invalid(p));
    assert(simulate(plant,k,2,-1,4,1,nullptr,0,&m)==SIM_INVALID);
    assert(simulate(plant,k,2,0,4,1,nullptr,1,&m)==SIM_INVALID);
    assert(simulate(plant,k,2,0,4,1,nullptr,0,nullptr)==SIM_INVALID);
    assert(simulate(plant,nullptr,2,0,4,1,nullptr,0,&m)==SIM_INVALID);
    k[1].setpoint=0; assert(invalid(plant)); k[1].setpoint=12;
    k[0].kp=std::numeric_limits<double>::infinity(); assert(invalid(plant)); k[0].kp=2;
    k[0].kd=std::numeric_limits<double>::max();
    assert(simulate(plant,k,2,0,99,2,nullptr,0,&m)==SIM_NONFINITE);
    assert(m.score==42);
}
}
int main() {
    first_order_analytical_response(); gain_modes(); score_and_bounds(); sensor_options(); invalid_input();
    std::vector<std::future<double>> tasks;
    for (int i=0;i<8;++i) tasks.emplace_back(std::async(std::launch::async,[]() {
        return run(plant,{{0,5,.02,50},{12,9,.01,65}},SIM_ERROR_MAGNITUDE,6,2.5).metrics.score;
    }));
    const double expected=tasks[0].get();
    for (size_t i=1;i<tasks.size();++i) assert(tasks[i].get()==expected);
    std::puts("PASS: analytical plant, reference gain modes, interpolation, sign, scoring, validation, replay, concurrent determinism");
}
