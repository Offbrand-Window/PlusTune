import Foundation
import AppKit
// Compiled only by verify.sh, never shipped as part of the runtime executable.
// Exercises real Swift capture/fit/tuning/export code against a synthetic terminal.
@main enum WorkflowCheck {
    @MainActor static func waitFor(_ timeout: Double, _ test: () -> Bool) async throws {
        let end=Date().addingTimeInterval(timeout)
        while !test() {
            if Date() >= end { throw BenchError("Workflow test timed out.") }
            try await Task.sleep(nanoseconds:20_000_000)
        }
    }
    @MainActor static func main() async throws {
        let args=CommandLine.arguments
        guard args.count==3 else{throw BenchError("Expected mock PROS and export directory")}
        let w=WireCapture(),s=BenchStore()
        w.start(port:"",prosPath:args[1])
        try await waitFor(15){!w.active}
        guard let csv=w.csv,w.sampleCount==216 else{throw BenchError("Mocked controller transfer: "+w.status)}
        s.fit(csv,name:"QA synthetic terminal trace")
        try await waitFor(15){!s.busy}
        guard let f=s.measured,f.fitR2>0.99,(53...55).contains(f.maxVelocity),abs(f.timeConstant-0.18)<0.01 else {throw BenchError("Model fit: "+s.problem)}
        for axis in Axis.allCases {
            s.choose(axis:axis)
            // The recorded fixture is a synthetic distance axis; only first fit is intended as plant QA.
            for mode in TuningMode.allCases {
                s.mode=mode; s.tune();try await waitFor(20){!s.busy}
                guard let session=s.session,session.request.mode==mode,session.axis==axis,s.problem.isEmpty,
                      session.result.trials.count==3, session.request.dt==0.01,
                      session.cpp().contains("pluslib::PID"),session.csv().contains("training,")
                else{throw BenchError("Tune and export: "+s.problem)}
                let output=URL(fileURLWithPath:args[2],isDirectory:true).appendingPathComponent("\(mode.rawValue)-\(axis.rawValue).cpp")
                try session.cpp().write(to:output,atomically:true,encoding:.utf8)
                print("\(axis.rawValue) / \(mode.rawValue): Swift workflow and C++ export passed.")
            }
        }
        print("Controller terminal (mock PTY) → Swift capture → CSV → Rust fitted model → optimizer → Swift C++ and CSV export passed.")
    }
}
