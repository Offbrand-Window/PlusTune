import SwiftUI
import AppKit
import Foundation

@main enum LaunchPlusTune {
    @MainActor static func main() {
        let args=CommandLine.arguments
        if args.contains("--verify-workbench") {
            do {
                let store=BenchStore()
                for m in TuningMode.allCases {
                    store.mode=m;let req=try store.request()
                    let data=try EngineJob().execute(JSONEncoder().encode(req))
                    let result=try JSONDecoder().decode(TuneResult.self,from:data)
                    let session=Session(axis:store.axis,source:store.modelSource,request:req,result:result)
                    guard !result.knots.isEmpty,result.trials.count==req.targets.count,
                          result.trials.allSatisfy({!$0.samples.isEmpty}),session.cpp().contains("pluslib::ControllerSettings"),
                          session.cpp().contains("pluslib::PID"),session.csv().hasPrefix("group,trial"),
                          result.score.isFinite, result.baselineScore.isFinite,
                          try JSONDecoder().decode(Session.self,from:JSONEncoder().encode(session)).request == req
                    else {throw BenchError("Unexpected output in workbench verification: "+m.rawValue)}
                    print("\(m.rawValue): \(result.knots.count) gain rows, \(result.trials.count) trials, \(result.evaluations) evaluations.")
                }
            }catch{FileHandle.standardError.write(Data((error.localizedDescription+"\n").utf8));exit(1)}
            return
        }
        if let index=args.firstIndex(of:"--render-preview"),index+1 < args.count {
            do {
                _=NSApplication.shared
                let store=BenchStore(),req=try store.request()
                let data=try EngineJob().execute(JSONEncoder().encode(req));let result=try JSONDecoder().decode(TuneResult.self,from:data)
                store.session=Session(axis:store.axis,source:store.modelSource,request:req,result:result)
                store.note="Completed \(result.evaluations) evaluations."
                let preview=NSHostingView(rootView:BenchView(s:store).frame(width:1080,height:700))
                let window=NSWindow(contentRect:NSRect(x:0,y:0,width:1080,height:700),styleMask:[.borderless],backing:.buffered,defer:false)
                window.appearance=NSAppearance(named:args.contains("--dark") ? .darkAqua:.aqua);window.contentView=preview
                preview.frame=window.contentRect(forFrameRect:window.frame);preview.layoutSubtreeIfNeeded();preview.displayIfNeeded()
                guard let rep=preview.bitmapImageRepForCachingDisplay(in:preview.bounds)else{throw BenchError("Preview unavailable.")}
                preview.cacheDisplay(in:preview.bounds,to:rep)
                guard let png=rep.representation(using:.png,properties:[:]) else{throw BenchError("PNG conversion failed.")}
                try png.write(to:URL(fileURLWithPath:args[index+1]));print("Rendered workbench preview.")
            }catch{FileHandle.standardError.write(Data((error.localizedDescription+"\n").utf8));exit(1)}
            return
        }
        PlusTuneApp.main()
    }
}
struct PlusTuneApp:App {
    var body: some Scene {
        WindowGroup("PlusTune") {WorkbenchWindow()}.defaultSize(width:1080,height:710)
    }
}
struct WorkbenchWindow:View {
    @StateObject private var store=BenchStore()
    @State private var launched=false
    var body:some View{
        BenchView(s:store)
            .task {
                guard !launched else{return};launched=true
                if ProcessInfo.processInfo.environment["PLUSTUNE_NO_DEMO"] != "1" {store.tune()}
            }
    }
}
