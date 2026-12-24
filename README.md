# PlusTune

A desktop workbench for tuning fixed and gain-scheduled PID loops on a VEX V5 competition robot. On macOS it uses a native SwiftUI interface; on Windows and Linux the native Rust launcher opens a bundled local-browser interface. Give it measured motion data or explore the example model. It searches candidate gains locally, compares predicted responses against your baseline, and exports C++ for [PlusLib](https://github.com/Offbrand-Window/PlusLib). It does **not** upload code, send gains to the robot, or claim that a simulated score is a field result.

[Documentation](https://offbrand-window.github.io/PlusTune/) · [Installation](https://offbrand-window.github.io/PlusTune/install.html) · [Download releases](https://github.com/Offbrand-Window/PlusTune/releases/latest) · [PlusLib](https://github.com/Offbrand-Window/PlusLib)

![PlusTune's native macOS interface showing a simulated movement, comparison with baseline gains, motor command plot and settling metrics.](docs/assets/PlusTune-Preview.png)

## Install

[Get the latest release](https://github.com/Offbrand-Window/PlusTune/releases/latest) and extract the package for your platform.

| Desktop platform | Archive | Run |
| --- | --- | --- |
| Apple silicon, macOS 13+ | `PlusTune-macOS-arm64.zip` | Open `PlusTune.app` |
| Windows x64 | `PlusTune-Windows-x64.zip` | Open `PlusTune.exe` |
| Linux x64 | `PlusTune-Linux-x64.tar.gz` | Run `./PlusTune` from the extracted folder |

The Mac app is locally signed, not notarized. The Windows and Linux launchers are portable executables, not installers. On Windows/Linux, a bundled browser interface loads from the computer's own loopback address; no cloud account or internet is required. A desktop browser is needed. If the browser does not open automatically, launch with `--serve` and open the local session URL printed in the terminal yourself. Stop a terminal-launched session with Ctrl+C. Do not share session URLs, expose this local workbench to the network, or weaken system security protections if a downloaded executable is blocked. You can build it yourself from source. For version, checksums and installation help see [the installation guide](https://offbrand-window.github.io/PlusTune/install.html). Windows/Linux packages are for x64 hosts; Intel Mac and ARM Windows/Linux packages are not provided.

## Start here

1. Open the extracted workbench for your platform. The example model is ready to use without a connected robot, Python or PROS.
2. Try **Fixed PID** with the example model first. Select a target to inspect the predicted position and control effort. Changing the model or controls changes what you are testing.
3. For your own robot, capture a short, supervised calibration trace using the instructions below. Fit the model before interpreting a tuning result. The fitted model uses the same units as the logged position: inches for lateral travel, degrees for turns, or the calibrated units of a standalone mechanism.
4. Enter movements you actually use, credible baseline gains, and the same output cap you use on the robot. The workbench uses the standard 10 ms PlusLib controller interval; the calibration logger samples separately. Run the tuner and inspect **each** response, not just the aggregate score. Compare overshoot, settling and final error.
5. Export the C++ snippet. Review it and try it on a clear practice field, starting at a conservative cap with an operator ready to stop. Compare *measured* overshoot, error and settling over repeated trials in both directions and at intermediate distances. Keep your old gains as a fallback.

## Wire in a robot

**Computer → USB data cable → paired V5 Controller → V5 radio → Brain.** Direct USB from the computer to the Brain is the fallback. The controller is a communications bridge; it doesn't supply motor response data by itself. The Brain program must log time, sensor position, and motor command.

- Follow [the capture companion guide](bridge/README.md) to configure the C++ logger for your actual motors, gearing and position sensor. Build/upload that project yourself, once, using PROS. The included example is not a drop-in replacement for your competition program.
- Use a data-capable cable. Power on the Brain and controller, pair the controller, and close other PROS terminals that own the port. Install Python 3 and a supported PROS CLI, and use the workbench's wired capture option. Leave the port blank for a paired Controller USB connection; for direct Brain capture select the appropriate user port (COM on Windows, /dev/ttyACM* on Linux or /dev/cu.* on Mac). Linux users need serial-device permission; do not run the app as root. See the companion guide for platform-specific setup. Motion, where configured, is **locally supervised**; opening the desktop workbench is never a movement command.
- You can import a prior CSV instead. Required columns: `time,position,output`. Time is seconds, position uses one consistent unit, and output is raw signed motor command in −127…127, **not millivolts**. Use several distinct held output levels and start from rest; a single constant command cannot identify a deadzone. Recheck the fit after wheel, gear, load or surface changes.
- The source includes [a synthetic CSV](bridge/synthetic-step.csv) for trying the workflow without hardware. It is labeled demonstration data; no real robot is required for the example.
- PROS documents the [serial debug terminal](https://pros.cs.purdue.edu/v5/tutorials/general/debugging.html) and [wireless terminal support](https://pros.cs.purdue.edu/v5/releases/cli3.2.0.html). Available ports depend on CLI, controller, radio and firmware. The recorded/replayed protocol path can be tested offline. Physical V5 USB/radio connections and motor response have not been verified on any platform; they must be verified on your setup.

## Three ways to tune

| Mode | What changes |
|------|---------------|
| Fixed | One P/I/D triplet is scored across the requested movements. |
| Motion setpoint | Each row is keyed by the magnitude of the starting movement. The gain stays fixed for that motion phase. Between rows, gains interpolate. Start here if you want short and long movements to tune differently. |
| Error magnitude | Gains vary with the current absolute error as the robot approaches the target. Small-error rows affect the end of every move; evaluate the schedule as a whole. |

A schedule uses magnitudes, not absolute coordinates. A reverse 24-inch move uses the same magnitude as a forward 24-inch move. Tune your angular and lateral loops separately. If the fixed PID already meets your error and settling needs, do not add a schedule just because its model score is slightly smaller.

## What's being optimized?

A deterministic Rust search calls a C++ simulation of a position loop. Its plant models command deadzone, a velocity scale, and a first-order lag. Predictions account for the selected cap and discrete control time step. The search also assesses model variation, delayed feedback and finite sensor resolution rather than rewarding extreme derivative gains on a perfect trace alone. A lower score ranks modeled candidates; it is **not** a percentage accuracy or confidence guarantee. The model omits slip, backlash, uneven motor groups, gravity, battery sag and nonlinear load changes. Verify the gains on hardware before competition. See the [simulator contract](engine/cpp/README.md) and [PlusLib gain-schedule API](https://offbrand-window.github.io/PlusLib/gain-scheduling.html).

## Build and verify

The same Rust optimizer and C++17 simulator serve both frontends. End users of a release do not need developer tools. To build from source, install Rust/Cargo plus a C++17 compiler, and Python 3 for verification and optional capture. A working PROS CLI is only required for wired capture. Once dependencies are cached or a release is installed, simulation needs no network, account or cloud service.

### macOS

Use a compatible Apple Swift toolchain with SwiftUI/Charts and Xcode's C++17 tools.

```sh
./scripts/build.sh
open ./dist/PlusTune.app
./scripts/verify.sh
```

The build script produces a Mac app ZIP, a clean source ZIP, and checksums under `dist/`.

### Windows / Linux

On Windows, install the MSVC Rust toolchain and Visual Studio's C++ Build Tools; on Linux install GCC/Clang and standard build tools. From the project root:

```sh
cargo test --locked --manifest-path engine/Cargo.toml
cargo test --locked --manifest-path portable/Cargo.toml
cargo build --locked --release --manifest-path portable/Cargo.toml
```

Launch `portable/target/release/plustune.exe` on Windows or `portable/target/release/plustune` on Linux. Pass `--self-test` to verify the embedded engine. The source tree separates the [Swift interface](app/), [portable launcher and browser UI](portable/), [Rust tuner](engine/src/), [C++ plant and controller](engine/cpp/), and [robot-side capture companion](bridge/).

To use the bundled Mac engine from a script (or build the standalone engine on Windows/Linux using Cargo with the manifest at `engine/Cargo.toml`):

```sh
ENGINE="./dist/PlusTune.app/Contents/Resources/plus-tune"
"$ENGINE" --identify < bridge/synthetic-step.csv
printf '%s\n' '{"mode":"motionSetpoint","targets":[12,24,48],"maxVelocity":60,"timeConstant":0.2,"deadzone":5,"dt":0.01,"maxOutput":80,"duration":4,"initial":{"kp":8,"ki":0,"kd":4},"budget":120}' | "$ENGINE"
```

The desktop frontends and command line all use the same engine. Raw captures stay local.

## Credits and dependencies

PlusTune is a separate application that exports [PlusLib](https://github.com/Offbrand-Window/PlusLib)-compatible C++ and uses PROS's existing serial-terminal tooling for optional VEX telemetry. The PlusLib and PROS projects remain separately licensed; this repository does not include their implementations or distribute the PROS CLI. See [third-party notices](THIRD_PARTY_NOTICES.md) for the bundled Rust dependencies and their original license text.
