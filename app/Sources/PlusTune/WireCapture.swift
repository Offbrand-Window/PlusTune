import Foundation
import Combine
import AppKit

/// Receive-only official PROS terminal. No terminal keystrokes or motion commands are sent.
@MainActor
final class WireCapture: ObservableObject {
    @Published private(set) var active = false
    @Published private(set) var status = "Connect a paired V5 Controller to your Mac with a USB data cable."
    @Published private(set) var sampleCount = 0
    @Published private(set) var csv: Data?
    private var process: Process?
    private var current: UUID?
    private var terminationObserver: NSObjectProtocol?

    init() {
        terminationObserver = NotificationCenter.default.addObserver(forName: NSApplication.willTerminateNotification, object:nil, queue:.main) { [weak self] _ in
            MainActor.assumeIsolated { self?.stop() }
        }
    }

    func start(port: String, prosPath: String = "") {
        guard !active else {return}
        csv=nil; sampleCount=0
        let root=URL(fileURLWithPath:FileManager.default.currentDirectoryPath)
        let options=[Bundle.main.url(forResource:"plus-capture",withExtension:nil),root.appendingPathComponent("bridge/plus-capture"),root.deletingLastPathComponent().appendingPathComponent("bridge/plus-capture")]
        guard let script=options.compactMap({$0}).first(where:{FileManager.default.fileExists(atPath:$0.path)}) else {status="Capture helper not found. Open the packaged PlusTune app.";return}
        let python=["/opt/homebrew/bin/python3","/usr/local/bin/python3","/usr/bin/python3"].first(where: {FileManager.default.isExecutableFile(atPath:$0)})
        guard let python=python else {status="Python 3 is required for the PROS capture bridge.";return}
        let id=UUID();let dir=FileManager.default.temporaryDirectory.appendingPathComponent("PlusTune-USB-"+id.uuidString,isDirectory:true)
        let out=dir.appendingPathComponent("step.csv"), errors=dir.appendingPathComponent("capture.log")
        do {
            try FileManager.default.createDirectory(at:dir,withIntermediateDirectories:false,attributes:[.posixPermissions:0o700])
            guard FileManager.default.createFile(atPath:errors.path,contents:nil) else {throw CocoaError(.fileWriteUnknown)}
            let log=try FileHandle(forWritingTo:errors)
            let p=Process()
            p.executableURL=URL(fileURLWithPath:python);var args=[script.path,"--out",out.path]
            if !port.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty {args+=["--port",port.trimmingCharacters(in:.whitespacesAndNewlines)]}
            if !prosPath.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty {args+=["--pros",(prosPath.trimmingCharacters(in:.whitespacesAndNewlines) as NSString).expandingTildeInPath]}
            p.arguments=args;p.standardError=log;p.standardOutput=log;p.standardInput=FileHandle.nullDevice
            p.terminationHandler={ [weak self] finished in
                try? log.close()
                let data=try? Data(contentsOf:out)
                let note=String((try? String(contentsOf:errors,encoding:.utf8))?.suffix(800) ?? "").trimmingCharacters(in:.whitespacesAndNewlines)
                try? FileManager.default.removeItem(at:dir)
                Task { @MainActor in
                    guard let self=self,self.current==id else{return}
                    self.current=nil;self.process=nil;self.active=false
                    if finished.terminationStatus==0, let data=data,data.count<=4*1024*1024 {
                        self.sampleCount=max(0,data.reduce(0){$0+($1==10 ? 1 : 0)}-1)
                        self.status="Received \(self.sampleCount) samples from the robot.";self.csv=data
                    } else {self.status=note.isEmpty ? "Capture stopped without a complete robot trace." : note}
                }
            }
            try p.run();process=p;current=id;active=true
            status="Listening for the robot. In driver control, hold A for the test. Release A or press B to stop motion."
        } catch {
            try? FileManager.default.removeItem(at:dir)
            status="Could not start capture: "+error.localizedDescription
        }
    }
    func stop() {
        guard let process=process else{return}
        current=nil;self.process=nil;active=false
        if process.isRunning {process.terminate()}
        status="Capture canceled. Release A on the controller to stop the robot."
    }
}
