// PlusTune | bounded, locally supervised PROS 4.x calibration.
// Include in a separate opcontrol test slot. Never call from autonomous.
#pragma once
#include "pros/misc.hpp"
#include "pros/rtos.hpp"
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
namespace plustune {
// Returns true only after a complete, bounded multilevel test and dump.
// Call from a fresh A-button edge. The controller must REMAIN held throughout.
// measure(): signed position in the tuning axis's units, positive for positive command.
// command(int): apply raw power [-127,127] to the whole axis; stop() promptly stops it.
// permits(): optional mechanism-specific travel/current/safety guard; must be nonblocking.
// max_travel: maximum displacement from starting position, in the same physical units.
template<class Measure,class Command,class Stop,class Permits>
bool capture(pros::Controller& ctl, Measure measure, Command command, Stop stop, Permits permits, double max_travel) {
    struct Row{std::uint32_t ms;double x;int u;};
    std::array<Row,216> rows{};
    stop();
    auto enabled=[&]{return ctl.is_connected()==1 &&
        !pros::competition::is_connected() && !pros::competition::is_disabled() &&
        !pros::competition::is_autonomous() && ctl.get_digital(pros::E_CONTROLLER_DIGITAL_A)==1 &&
        ctl.get_digital(pros::E_CONTROLLER_DIGITAL_B)==0 && permits();};
    auto abort=[&]{stop();std::puts("PT1,ABORT");std::fflush(stdout);return false;};
    if(!enabled()||!std::isfinite(max_travel)||max_travel<=0) return abort();
    double origin=measure(); if(!std::isfinite(origin))return abort();
    const auto start=pros::millis();auto wake=start;
    for(unsigned i=0;i<rows.size();++i) {
        const auto when=pros::millis(); const auto ms=when-start;
        if(!enabled() || ms>4800 || (i>0 && ms-rows[i-1].ms>75)) return abort();
        const double x=measure()-origin;
        if(!std::isfinite(x)||std::fabs(x)>=max_travel)return abort();
        const int u=i<12?0:i<45?24:i<55?0:i<88?48:i<103?0:i<136?-24:i<146?0:i<179?-48:0;
        rows[i]={ms,x,u}; command(u); // captured position BEFORE this newly-held command
        if(i+1<rows.size())pros::Task::delay_until(&wake,20);
    }
    stop(); // never print or wait for radio/disk with the axis driven
    std::printf("PT1,BEGIN,%u\n",static_cast<unsigned>(rows.size()));std::fflush(stdout);
    for(unsigned i=0;i<rows.size();++i){
        const auto& r=rows[i];
        std::printf("PT1,%u,%lu,%.6f,%d\n",i,static_cast<unsigned long>(r.ms),r.x,r.u);
        std::fflush(stdout);pros::delay(40); // bounded burst and radio drain; host uses robot timestamps
    }
    std::printf("PT1,END,%u\n",static_cast<unsigned>(rows.size()));std::fflush(stdout);
    return true;
}
}  // namespace plustune
