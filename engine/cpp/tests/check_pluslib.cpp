// Optional cross-check against an actual PlusLib v0.2.0 checkout. See check_pluslib.py.
#include "../sim.h"
#include "lemlib/pid.hpp"
#include <algorithm>
#include <cassert>
#include <cmath>
#include <cstdio>
#include <vector>

int main() {
    const Plant model{120,.20,7,.01,89};
    const Knot knots[]={{0,7,.031,20},{8,10,.023,35},{26,9,.015,40},{75,6,.006,52}};
    std::vector<lemlib::GainPoint> points;
    for(auto k:knots) points.push_back({float(k.setpoint),float(k.kp),float(k.ki),float(k.kd)});
    std::vector<Sample> trajectory(601);
    Metrics m{}; double max_error=0; size_t count=0;
    for(int mode=0;mode<=2;++mode) for(double target:{-88.,-26.,-19.,-1.,1.,10.,26.,67.,88.}) {
        const int n=simulate(model,knots,4,mode,target,6,trajectory.data(),trajectory.size(),&m);
        assert(n==601);
        auto schedule=mode==SIM_STATIC ? lemlib::GainSchedule{} :
            lemlib::GainSchedule(points,mode==SIM_MOTION_SETPOINT ?
                lemlib::GainScheduleMode::MotionSetpoint : lemlib::GainScheduleMode::ErrorMagnitude);
        lemlib::PID pid(points[0].kP,points[0].kI,points[0].kD,3,true,schedule);
        pid.reset(float(target));
        for(int i=0;i<n-1;++i) {
            const double expected=std::clamp(double(pid.update(float(target-trajectory[i].position))),-model.max_output,model.max_output);
            const double d=std::fabs(trajectory[i].output-expected);
            max_error=std::max(max_error,d); ++count;
            assert(d<.0005);
        }
    }
    std::printf("PASS: %zu sampled commands matched PlusLib's actual PID (max absolute command difference %.7f)\n",count,max_error);
}
