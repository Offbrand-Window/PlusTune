# Tune from a V5 Controller over USB

**You need:** a PROS 4.x V5 practice project, the official PROS CLI (3.5.6 tested on macOS), a USB **data** cable, a paired primary Controller and Brain, and a position sensor for the axis. Wireless terminal support was added in [PROS CLI 3.2.0](https://pros.cs.purdue.edu/v5/releases/cli3.2.0.html). No PlusLib install is required just to collect data. The supported telemetry source is your robot program's output, not an automatic VEX-wide PID feed.

### One-time robot setup

1. Use a **separate practice project and unused slot**. Copy `include/plustune_logger.hpp` to your PROS project's `include/`. In its test `src/main.cpp`, adapt `examples/opcontrol.cpp`. Do not replace the driver loop of your competition project.
2. The example is **disarmed by default**. Configure the actual motor port(s), signs and gearing, calibrated wheel diameter (inches), and travel guard. The example measures average wheel travel, which does not account for wheel slip. A tracking wheel or independent position sensor is better if already calibrated. Motor measurements must increase for a positive command; check signs at low output first. Define the test region with extra physical stopping distance beyond the software limit. Never run a linear test with the cable in the wheel path.
3. To tune **turning**, supply *continuous, unwrapped* rotation in degrees and equal/opposite motor commands; do not feed a heading that jumps from 359° to 0°. For a general mechanism, provide its own signed sensor units, hard limits, and `permits()` checks. A gravity-loaded mechanism holding position needs a gravity/feedforward model that this simple drive model does **not** provide; do not use a gravity-loaded axis that could fall when `stop()` is called.
4. Check `max_travel`, `stop()`, and `permits()`, verify it is safe to release power, set `CALIBRATED_AND_CLEAR=true` **in your copy**, build and manually install in that spare slot using your normal PROS workflow. PlusTune does not upload firmware, start programs, send test commands, or apply gains to your robot.

### Each capture

1. Connect the powered V5 Controller to your computer using the USB data cable. Keep it paired to the powered Brain. **Do not connect competition field control.** Close existing PROS/VEXcode terminals using the same device. Allow for the controller's radio channel to reconnect before the test. For a higher bandwidth fallback connect the Brain's own USB user port directly; keep the tether clear and use the paired Controller for the deadman.
2. Run that practice slot in driver control; leave the robot stationary and release A. Open the app's USB capture option. **Leave the port blank (automatic)** for Controller USB: PROS uses `terminal --no-banner --backend solo v5` to detect the joystick and tunnel program output over its sole USB port. If you have several VEX devices, unplug the unrelated ones. A manual direct Brain user port bypasses joystick detection in CLI 3.5.6 and is **not** the controller port. Use the connection details below.
3. Start listening in the app, then **press and hold A on the physical Controller** in the safe, clear practice area. The ~4.3 s series uses raw commands 0, +24, 0, +48, 0, −24, 0, −48, 0 (max 48 of 127). It samples robot time and measured position every ~20 ms. Release A or press B to abort. A disconnected Controller, a field/disabled/autonomous state, invalid sensor, travel limit, timing gap, or supplied guard also abort the run. **Cancel in PlusTune stops listening only; release A on the physical Controller to stop the robot.** Never rely on computer connectivity for stopping.
4. The logger stops the axis **before transmitting** the 216 samples. Keep the radio/USB connected for the ~9 seconds of data transfer. The app only accepts a complete numbered frame and fits a model; missing or duplicated samples cause rejection rather than invented data. The physical test does not wait for display or serial I/O during movement. If it times out, check `pros lsusb`, cable/pairing, disarmed flag, other terminal use, and retry with a full new capture. Disconnect/reconnect the controller if a canceled terminal leaves its radio on the download channel.
5. Pick the same axis/unit that was recorded, inspect the measured-vs-model fit, run the fixed or gain-scheduled optimizer and review the proposed gains. The real-world inputs are measured; the evaluation of the **new** gains is still a model prediction. Validate exported gains in attended small moves, at capped output, then repeat at the actual distances, directions and loads used by your auton. No physical robot was connected for development validation.

### Computer connection options

All desktop editions use the same PROS terminal protocol and complete-frame validation. Install Python 3 and a working PROS CLI before opening USB capture. If autodetection fails, provide the absolute path to your PROS executable. Blank port is recommended for the USB-connected paired Controller.

| Computer | Optional direct Brain user port | CLI discovery and setup |
|---|---|---|
| Windows | `COM5`, `COM10`, etc. | Install Python 3 and PROS for VS Code or add the PROS executable to PATH. The extension's normal CLI location is `%APPDATA%/Code/User/globalStorage/sigbots.pros/install/pros-cli-windows/pros.exe`. Select the genuine executable, not a batch script. Check USB enumeration in PROS. |
| Linux | `/dev/ttyACM1`, `/dev/ttyUSB0` or `/dev/serial/by-id/…` | Install Python 3 and PROS. The helper checks PATH, `~/.local/bin/pros` and the VS Code extension under `~/.config/Code/User/globalStorage/sigbots.pros/install/pros-cli-linux/pros` (using XDG_CONFIG_HOME if set). Grant your normal account appropriate serial-device access according to your distribution; permissions often use dialout membership or udev rules. Do not run PlusTune as root. |
| macOS | `/dev/cu.usbmodem…` | Python 3 and PROS from Homebrew, PATH, the Apple command-line tools or VS Code's existing extension installation. |

The Windows helper gives the installed PROS CLI an isolated hidden console and captures its output pipe. On Linux and macOS the helper uses a pseudo-terminal. The official CLI handles device-specific communication. No desktop edition uses terminal keystrokes to command robot movement.

### Capturing or fitting without the app

From the project root (use `python` or `py -3` instead of `python3` on Windows if that is how your Python 3 launcher is installed):

```sh
python3 bridge/plus-capture --out my-robot.csv
# With a custom CLI location:
python3 bridge/plus-capture --pros "/full/path/to/pros" --out my-robot-2.csv
plus-tune --identify < my-robot.csv
# Verify the parsing path with the included simulation fixture; no hardware needed:
plus-tune --identify < bridge/synthetic-step.csv
python3 bridge/test_capture.py
```

The helper invokes the user's installed PROS in a compatible console, disables the start-up banner, and forwards **no keystrokes**; on shutdown it requests terminal cleanup and bounds the lifetime of the spawned child. PROS itself handles protocol negotiation, radio channel switching and telemetry reads. A complete capture atomically creates a new CSV; it refuses to overwrite an existing file. The default waiting limit is 100 s. Portable UI cancellation uses a local sentinel file; the helper also accepts `--cancel-file <path>` when scripting. `--replay captured-terminal.txt` replays a saved PT1 protocol dump without probing a device.

### CSV and fit contract

Plain-text UTF-8 CSV for import: `time,position,output`. **Time = seconds on the robot; position = signed inches, continuous degrees, or calibrated mechanism units; output = the actual applied raw command (−127...127) held from this row until the next.** For `move_voltage` convert mV to the equivalent raw command with your known voltage convention; do not log percentages or desired PID setpoints in the output column. No wall-clock/USB receipt times. Input timestamps must increase; 30–8192 rows, 1–120 s overall, start still at zero command for at least 150 ms. At least two different nonzero **magnitudes** spaced by 8 raw units, each held 150 ms or longer, are needed. Positive and negative tests help detect direction mismatch. Symmetric friction is assumed; a pure sign flip at one magnitude cannot determine deadband and speed separately.

Fit results report estimated physical max speed at command 127, first-order velocity lag (seconds), raw deadband, capture period, windowed velocity R² and position RMSE. The solver fits signed displacements over short windows using every robot-timestamped held input, avoiding noisy single-sample derivatives. Inputs below the fitted deadband have zero target velocity; above it velocity settles toward a linear map, with exact exponential position integration. It rejects weak, inverted or inadequate traces. Full-power speed from submaximal tests is **extrapolated**. This model does not capture gravity, backlash, motor heating, slip, battery sag, or hard stops. Capture period is not the PlusLib PID update period; keep exported gains paired with the controller period used in tuning (normally 10 ms).

`synthetic-step.csv` is generated, **not** hardware data: 216 samples at 20 ms from a model with 54 units/s, 180 ms velocity lag, and 7 raw units of deadband. Fit closeness on it checks the software, not your drivetrain.

**Protocol:** `PT1,BEGIN,<count>`, then `PT1,<zero-based index>,<elapsed ms>,<position>,<held output>`, then `PT1,END,<count>`. `PT1,ABORT` invalidates the capture. Non-PT1 lines are ignored. Only closed frames are usable. The transport carries no motion control.

**References:** [PROS debugging](https://pros.cs.purdue.edu/v5/pros-4/debugging.html) · [PROS terminal's actual controller selection path, v3.5.6](https://github.com/purduesigbots/pros-cli/blob/3.5.6/pros/cli/terminal.py) · [V5 wireless FIFO backend](https://github.com/purduesigbots/pros-cli/blob/3.5.6/pros/serial/ports/v5_wireless_port.py)
