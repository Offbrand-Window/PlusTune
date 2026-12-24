# PlusTune for Windows and Linux

This package includes a native x64 Rust/C++ executable and the bundled local-browser workbench. There is no installer or cloud service. The full tuning algorithm and your calibration data remain on this computer. See the [installation guide](https://offbrand-window.github.io/PlusTune/install.html).

## Launch

- **Windows x64:** extract `PlusTune-Windows-x64.zip`, then double-click `PlusTune.exe`.
- **Linux x64:** extract `PlusTune-Linux-x64.tar.gz`, and run `./PlusTune` from its extracted folder. If extraction did not retain the executable permission, use `chmod +x PlusTune`.

The launcher opens your default desktop browser to a local session. Keep the launcher running while working. If the browser does not open automatically, run the executable with `--serve` from a terminal and open the printed local session URL yourself. Do not share the URL or expose the loopback service. Use **Quit** in the app, or Ctrl+C in the launcher terminal, to end the session. Closing a browser tab alone may leave the launcher running.

If a security policy blocks the downloaded binary, inspect and build the source yourself instead of disabling security protections. The Windows binary is not Authenticode-signed. A compatible modern desktop browser and OS runtime are required. The published packages target x64 only.

## First tune

1. Choose an axis, a controller mode (Fixed PID, Motion setpoint, or Error magnitude), and signed movement targets.
2. Use the sample model, or import a measured CSV with `time,position,output` (seconds, calibrated position units and raw motor command). Use the telemetry tab's synthetic example to explore fitting without hardware.
3. Enter the baseline P/I/D, movement output cap and plant parameters; click Run autotune.
4. Compare predicted position and motor effort with the baseline. Inspect gains and export C++ for PlusLib 0.2.0 or later; predictions CSV and session JSON can also be saved. Predicted score is not measured robot performance.

## Optional USB capture

Install Python 3 and a compatible PROS CLI only if you want direct USB telemetry. You also need the separately configured, locally supervised PROS practice program described in the [bridge guide](https://github.com/Offbrand-Window/PlusTune/tree/main/bridge). Leave the app's port field blank for a USB-connected paired V5 Controller. For direct Brain capture use its user port (COM on Windows, serial device under /dev on Linux). Supply a PROS executable path if auto-detection is unavailable, and set up ordinary USB/serial access appropriate to your system. Do not run this app as administrator or root to work around device permissions.

**Release A or stop using the physical V5 Controller to stop movement.** Stopping or canceling capture in PlusTune only stops listening. The workbench never uploads firmware, sends new gains, or issues movement commands. Physical VEX motor behavior and USB/radio connections remain unverified.

## Build from source

Install Rust/Cargo and a C++17 compiler (MSVC Build Tools on Windows; GCC or Clang on Linux). From the source repository root:

```sh
cargo build --locked --release --manifest-path portable/Cargo.toml
```

Run `portable/target/release/plustune.exe` on Windows or `portable/target/release/plustune` on Linux. Pass `--self-test` to check the embedded native engine without starting a UI. Python 3 is also required for optional capture and some validation scripts, not ordinary simulation and tuning.

See [tuning](https://offbrand-window.github.io/PlusTune/tuning.html) and [compatibility](https://offbrand-window.github.io/PlusTune/compatibility.html) for model assumptions, limitations, and how to validate gains on your robot.
