// Example only: adapt geometry, axis orientation, motor ports and travel to your robot.
// A dedicated driver-control TEST slot. Do not merge this loop into competition code.
// Default is disarmed. Check the configured axis and available run-out before opting in.
#include "main.h"
#include "plustune_logger.hpp"
#include <cmath>
namespace {
constexpr bool CALIBRATED_AND_CLEAR=false;
constexpr double PI=3.141592653589793, wheelDiameterIn=3.25, wheelRevsPerMotorRev=1.;
constexpr double maxTravelIn=22.; // starting point to either end; include stopping margin
}
void opcontrol() {
    if(!CALIBRATED_AND_CLEAR){std::puts("PlusTune disarmed. Review the example and calibrate the axis.");return;}
    // Example 2-motor practice drive, one motor reversed. Adapt before deployment.
    pros::Motor left(1,pros::MotorGears::green,pros::MotorUnits::degrees);
    pros::Motor right(-2,pros::MotorGears::green,pros::MotorUnits::degrees);
    pros::Controller ctl(pros::E_CONTROLLER_MASTER);
    auto stop=[&]{left.move(0);right.move(0);};
    auto pos=[&]{return (left.get_position()+right.get_position())*.5/360.*PI*wheelDiameterIn*wheelRevsPerMotorRev;};
    auto command=[&](int u){left.move(u);right.move(u);};
    auto permits=[&]{return left.is_installed()==1 && right.is_installed()==1;};
    stop();
    // Require released A after startup or previous run. A held at boot is not a start.
    bool released=false;
    for(;;){
        const int a=ctl.get_digital(pros::E_CONTROLLER_DIGITAL_A);
        if(ctl.is_connected()!=1||(a!=0 && a!=1)){released=false;stop();}
        else if(a==0){released=true;stop();}
        else if(released){released=false;plustune::capture(ctl,pos,command,stop,permits,maxTravelIn);}
        pros::delay(20);
    }
}
