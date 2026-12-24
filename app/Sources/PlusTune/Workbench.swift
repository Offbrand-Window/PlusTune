import SwiftUI
import AppKit

private let accent = Color(nsColor:NSColor(name:"PlusTuneAccent"){a in a.bestMatch(from:[.aqua,.darkAqua]) == .darkAqua ? NSColor(srgbRed:0.35,green:0.84,blue:0.74,alpha:1) : NSColor(srgbRed:0.035,green:0.38,blue:0.34,alpha:1)})
private let caption = Font.system(size:11,weight:.medium)
enum WorkspaceTab:String,CaseIterable {case response="Response",telemetry="Telemetry",gains="Gains"; var icon:String {switch self{case .response:return "waveform.path.ecg";case .telemetry:return "cable.connector";case .gains:return "slider.horizontal.3"}}}
struct BenchView: View {
    @ObservedObject var s:BenchStore
    @StateObject private var wire=WireCapture()
    @State private var tab:WorkspaceTab = .response
    @State private var advanced=false
    @State private var wireAdvanced=false
    @State private var port=""
    @State private var prosPath=""
    var body: some View {
        VStack(spacing:0) {
            HStack(spacing:0) {
                sidebar.frame(width:250)
                Divider()
                VStack(alignment:.leading,spacing:0){
                    HStack(spacing:6) {
                        ForEach(WorkspaceTab.allCases,id:\.self){t in
                            Button {tab=t} label:{Label(t.rawValue,systemImage:t.icon).font(.system(size:12,weight:tab==t ? .semibold:.medium)).padding(.horizontal,10).padding(.vertical,6).background(tab==t ? accent.opacity(0.10):Color.clear,in:RoundedRectangle(cornerRadius:6)).foregroundColor(tab==t ? accent : .secondary)}
                            .buttonStyle(.plain).accessibilityAddTraits(tab==t ? .isSelected:[])
                        }
                        Spacer()
                        Menu{Button("Copy PlusLib C++"){s.copyCode()};Divider();Button("Save C++ source…"){s.export(.cpp)};Button("Save predicted traces (.csv)…"){s.export(.csv)};Button("Save session (.json)…"){s.export(.json)}}label:{Label("Export",systemImage:"square.and.arrow.up")}
                        .menuStyle(.borderlessButton).fixedSize().disabled(s.session==nil || s.busy)
                    }.padding(.horizontal,20).frame(height:47)
                    Divider()
                    ScrollView {
                        VStack(alignment:.leading,spacing:17){
                            switch tab {case .response:response;case .gains:gains;case .telemetry:telemetry}
                        }.frame(maxWidth:.infinity,alignment:.leading).padding(.horizontal,25).padding(.vertical,24)
                    }
                }.frame(maxWidth:.infinity,maxHeight:.infinity)
            }
            Divider()
            HStack(spacing:7){
                if s.busy {ProgressView().controlSize(.mini)}else{Image(systemName:!s.problem.isEmpty ? "exclamationmark.triangle" : (s.session != nil ? "checkmark.circle":"circle.dotted"))}
                Text(status).lineLimit(1).truncationMode(.tail).help(status).accessibilityLabel(status)
                Spacer();Text("10 ms loop").monospacedDigit();Text("·");Text("PlusLib 0.2")
            }.font(.system(size:11)).foregroundStyle(s.problem.isEmpty ? AnyShapeStyle(.secondary):AnyShapeStyle(.orange)).padding(.horizontal,13).frame(height:29)
        }.background(Color(nsColor:.windowBackgroundColor)).tint(accent).frame(minWidth:865,minHeight:610).onDisappear{if s.busy{s.cancel()};if wire.active{wire.stop()}}
    }
    var status:String {
        if !s.problem.isEmpty{return s.problem};if s.running{return "Searching controller gains…"};if s.fitting{return "Fitting measured plant model…"};if wire.active{return wire.status};if !s.note.isEmpty{return s.note};return "Ready."
    }
    var sidebar:some View {
        VStack(alignment:.leading,spacing:0){
            HStack(spacing:10) {
                ZStack{RoundedRectangle(cornerRadius:8).fill(accent); Image(systemName:"waveform.path.ecg").foregroundStyle(.white).font(.system(size:20,weight:.semibold))}
                    .frame(width:36,height:36)
                VStack(alignment:.leading,spacing:1){Text("PlusTune").font(.system(size:21,weight:.semibold));Text("PID workbench").font(.system(size:11)).foregroundStyle(.secondary)}
            }.padding(.horizontal,18).frame(height:69)
            Divider()
            ScrollView{
                VStack(alignment:.leading,spacing:17){
                    VStack(alignment:.leading,spacing:6){
                        Text("Controller").font(caption).foregroundStyle(.secondary)
                        Picker("Controller",selection:$s.mode){ForEach(TuningMode.allCases){m in Text(m.name).tag(m)}}.labelsHidden().frame(maxWidth:.infinity).pickerStyle(.menu)
                        Text(s.mode.hint).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal:false,vertical:true)
                    }
                    VStack(alignment:.leading,spacing:6){Text("Axis").font(caption).foregroundStyle(.secondary);Picker("Axis",selection:Binding(get:{s.axis},set:{s.choose(axis:$0)})){ForEach(Axis.allCases){a in Text(a.rawValue).tag(a)}}.labelsHidden().pickerStyle(.segmented)}
                    VStack(alignment:.leading,spacing:6){Text("Targets (\(s.axis.unit))").font(caption).foregroundStyle(.secondary);TextField("12, 24, 48",text:$s.targetsText).textFieldStyle(.roundedBorder).accessibilityLabel("Signed targets").help("1–12 signed movement sizes, separated by commas.")}
                    Divider()
                    VStack(alignment:.leading,spacing:9){Text("Starting PID").font(.headline);HStack(spacing:7){smallField("P",$s.kp);smallField("I",$s.ki);smallField("D",$s.kd)}}
                    VStack(alignment:.leading,spacing:8){Text("Output limit").font(caption).foregroundStyle(.secondary);HStack{TextField("80",text:$s.cap).frame(width:58).textFieldStyle(.roundedBorder).accessibilityLabel("Output limit");Text("of 127").font(.caption).foregroundStyle(.secondary)}}
                    Divider()
                    DisclosureGroup(isExpanded:$advanced){VStack(alignment:.leading,spacing:9){
                        labeled("Full speed (\(s.axis.unit)/s)",$s.velocity);labeled("Time constant (s)",$s.tau);labeled("Deadzone (0–127)",$s.deadzone);labeled("Trial duration (s)",$s.duration)
                        Picker("Search budget",selection:$s.budget){Text("60").tag(60);Text("120").tag(120);Text("240").tag(240);Text("480").tag(480)}
                    }.padding(.top,7)} label:{Text("Plant & search settings").font(.system(size:12,weight:.semibold))}
                    if !s.problem.isEmpty{Label(s.problem,systemImage:"exclamationmark.triangle").font(.caption).foregroundStyle(.orange).fixedSize(horizontal:false,vertical:true).textSelection(.enabled)}
                }.padding(.horizontal,17).padding(.vertical,17).disabled(s.busy || wire.active)
            }
            Divider()
            VStack(alignment:.leading,spacing:7) {
                Button {if s.busy{s.cancel()}else{s.tune();tab = .response}} label:{Label(s.busy ? "Cancel":"Run autotune",systemImage:s.busy ? "stop.fill":"play.fill").font(.system(size:13,weight:.semibold)).frame(maxWidth:.infinity).padding(.vertical,4)}
                    .buttonStyle(BenchRunStyle(disabled:wire.active)).controlSize(.large).disabled(wire.active).keyboardShortcut(.return,modifiers:.command)
                Text("Local simulation · no motor commands").font(.system(size:10)).foregroundStyle(.secondary)
            }.padding(15)
        }.background(Color(nsColor:.controlBackgroundColor).opacity(0.78))
    }
    @ViewBuilder func smallField(_ name:String,_ value:Binding<String>)->some View{VStack(alignment:.leading,spacing:4){Text(name).font(caption).foregroundStyle(.secondary);TextField(name,text:value).textFieldStyle(.roundedBorder).accessibilityLabel("Starting "+name+" gain")}}
    func labeled(_ name:String,_ value:Binding<String>)->some View{HStack{Text(name).font(.system(size:11));Spacer();TextField(name,text:value).textFieldStyle(.roundedBorder).frame(width:62).accessibilityLabel(name)}}
    func heading(_ title:String,_ desc:String)->some View{VStack(alignment:.leading,spacing:4){Text(title).font(.system(size:26,weight:.semibold));Text(desc).font(.system(size:12)).foregroundStyle(.secondary).fixedSize(horizontal:false,vertical:true)}}
    var response:some View{
        Group {
            heading("Step response","Compare the requested target with the model’s predicted movement.")
            if let session=s.session,let trial=s.selectedTrial {
                HStack {
                    Picker("Trial",selection:$s.trialIndex){ForEach(Array(s.allTrials.indices),id:\.self){i in
                        let t=s.allTrials[i];Text("\(formatNumber(t.target)) \(session.axis.unit)"+(i>=session.result.trials.count ? " · intermediate":"")).tag(i)
                    }}.fixedSize()
                    Spacer();Text(session.request.mode.name+" · simulated").font(caption).foregroundStyle(.secondary)
                }
                ResponseChart(samples:trial.samples.map{ResponsePoint(time:$0.time,target:$0.target,position:$0.position,output:$0.output)},unit:session.axis.unit,settlingTime:trial.settled ? trial.settlingTime:nil,title:"Predicted movement",baselineSamples:(trial.baselineSamples ?? []).map{ResponsePoint(time:$0.time,target:$0.target,position:$0.position,output:$0.output)})
                Divider()
                HStack(spacing:15){metric("Settle time",trial.settled ? formatNumber(trial.settlingTime)+" s":"Not settled");metric("Overshoot",formatNumber(trial.overshoot)+" "+session.axis.unit);metric("Final error",formatNumber(abs(trial.finalError))+" "+session.axis.unit);metric("Peak output",formatNumber(trial.peakOutput)+" / 127")}
                Divider()
                HStack(alignment:.top,spacing:10){Image(systemName:"slider.horizontal.3").foregroundStyle(accent);VStack(alignment:.leading,spacing:3){Text("\(session.result.knots.count) gain \(session.result.knots.count == 1 ? "set":"sets") · \(session.result.evaluations) evaluations").font(.headline)
                        if let imp=session.improvement{Text("\(formatNumber(imp,digits:1))% lower modeled cost than starting PID across the tuning trials.").font(.caption).foregroundStyle(.secondary)}
                    };Spacer();Button("View gains"){tab = .gains}}
                runNotes(session)
            }else{
                ResponseChart(samples:[],unit:s.axis.unit,settlingTime:nil)
                Text("Choose a controller and target sizes, then run the autotuner. Import telemetry first if you have a measured step log.").font(.callout).foregroundStyle(.secondary)
            }
        }
    }
    func metric(_ title:String,_ value:String)->some View{VStack(alignment:.leading,spacing:5){Text(title).font(.caption).foregroundStyle(.secondary);Text(value).font(.system(size:17,weight:.medium)).monospacedDigit().lineLimit(1).minimumScaleFactor(0.7)}.frame(maxWidth:.infinity,alignment:.leading)}
    @ViewBuilder func runNotes(_ session:Session)->some View{
        VStack(alignment:.leading,spacing:5){
            if s.changed{Label("Settings changed. Run again to update this result.",systemImage:"arrow.clockwise").font(.caption).foregroundStyle(.orange)}
            if !session.result.warning.isEmpty{Text(session.result.warning).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal:false,vertical:true)}
            Text("Model: "+session.source+". Predictions are not hardware measurements.").font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
        }
    }
    var gains:some View {
        Group {
            heading("Controller gains","Use the fitted coefficients with your PlusLib controller.")
            if let session=s.session{
                HStack{Text(session.request.mode.name).font(.headline);Spacer();Button("Copy C++",action:s.copyCode)}
                Grid(alignment:.leading,horizontalSpacing:18,verticalSpacing:10){
                    GridRow{Text(session.request.mode == .static ? "Applied to":"Magnitude (\(session.axis.unit))");Text("kP");Text("kI");Text("kD")}.font(caption).foregroundColor(.secondary)
                    Divider()
                    ForEach(Array(session.result.knots.enumerated()),id:\.offset){_,k in GridRow{Text(session.request.mode == .static ? "All targets":formatNumber(k.setpoint));Text(formatNumber(k.kp,digits:5));Text(formatNumber(k.ki,digits:5));Text(formatNumber(k.kd,digits:5))}.font(.system(size:13,design:.monospaced))}
                }.padding(.vertical,8)
                Divider()
                Text("PlusLib implementation").font(.headline)
                ScrollView(.horizontal){Text(session.cpp()).font(.system(size:12,design:.monospaced)).textSelection(.enabled).padding(12)}.background(Color.secondary.opacity(0.06),in:RoundedRectangle(cornerRadius:8))
                runNotes(session)
            }else{Text("Run a tune to generate controller gains.").foregroundStyle(.secondary)}
        }
    }
    var telemetry:some View {
        Group {
            heading("Robot telemetry","Fit the plant to a real step-response recording before tuning.")
            Label("Read-only capture. Start motion on the robot, not from this app.",systemImage:"shield.lefthalf.filled").foregroundStyle(accent).font(.callout)
            Divider()
            Text("Capture through a V5 Controller").font(.headline)
            Text("Connect the controller to this Mac by USB and pair it with the Brain. Install the included logger in your PROS project, then start capture here before starting the supervised trial on the robot.").font(.callout).foregroundStyle(.secondary)
            if let guide=Bundle.main.resourceURL?.appendingPathComponent("bridge/README.md"),FileManager.default.fileExists(atPath:guide.path){
                Button { NSWorkspace.shared.activateFileViewerSelecting([guide]) } label:{Label("Show logger & setup guide",systemImage:"folder")}.help("Reveal the bundled C++ logger, example and instructions in Finder.")
            }
            DisclosureGroup("Connection options",isExpanded:$wireAdvanced){VStack(alignment:.leading,spacing:7){
                TextField("Direct Brain user port (optional)",text:$port).textFieldStyle(.roundedBorder)
                Text("Leave the port blank for controller USB.").font(.caption).foregroundStyle(.secondary)
                TextField("Absolute path to PROS CLI (optional)",text:$prosPath).textFieldStyle(.roundedBorder)
            }.padding(.top,6)}.disabled(wire.active)
            HStack{
                Button {if wire.active{wire.stop()}else{wire.start(port:port,prosPath:prosPath)}}label:{Label(wire.active ? "Stop capture":"Start USB capture",systemImage:wire.active ? "stop.fill":"cable.connector")}.disabled(s.busy)
                if wire.active{ProgressView().controlSize(.small)}
                if let data=wire.csv, !wire.active{Button("Fit capture"){s.fit(data,name:"USB capture")}.disabled(s.busy)
                    Button("Save CSV…"){do{_ = try BenchStore.save(data,name:"PlusTune-capture.csv",type:.commaSeparatedText)}catch{s.problem=error.localizedDescription}}}
            }
            if !wire.status.isEmpty{Text(wire.status).font(.caption).foregroundStyle(.secondary).textSelection(.enabled).fixedSize(horizontal:false,vertical:true)}
            Divider()
            Text("Import a step log").font(.headline)
            Text("CSV columns: time, position, output. Use seconds, \(s.axis.unit), and signed motor commands (−127 to 127). Choose the matching axis first.").font(.callout).foregroundStyle(.secondary)
            HStack{Button("Import CSV & fit…"){s.showImport()}.disabled(s.busy || wire.active)
                if let sample=exampleURL {Button("Try sample log"){do{s.fit(try Data(contentsOf:sample),name:"Synthetic example CSV")}catch{s.problem=error.localizedDescription}}.disabled(s.busy || wire.active).help("Use a synthetic fixture to try model fitting without hardware.")}}
            if let m=s.measured{
                Divider();Text("Fitted plant").font(.headline)
                Text("\(s.sourceName)  ·  \(m.sampleCount) samples at \(formatNumber(m.dt*1000,digits:1)) ms  ·  velocity R² \(formatNumber(m.fitR2,digits:3))  ·  position RMSE \(formatNumber(m.positionRmse,digits:3)) \(s.fittedAxis?.unit ?? s.axis.unit)").font(.callout).textSelection(.enabled)
                HStack{metric("Full speed",formatNumber(m.maxVelocity)+" "+s.axis.unit+"/s");metric("Time constant",formatNumber(m.timeConstant,digits:3)+" s");metric("Deadzone",formatNumber(m.deadzone))}
                if let trace=m.trace, !trace.isEmpty{CalibrationChart(points:trace,unit:s.fittedAxis?.unit ?? s.axis.unit)}
                if abs(m.dt - 0.01) > 0.003 {Text("The capture interval differs from 10 ms. The fitter uses log timestamps; exported PID gains assume a 10 ms control loop.").font(.caption).foregroundStyle(.secondary)}
                if !m.warning.isEmpty{Text(m.warning).font(.caption).foregroundStyle(.secondary)}
            }
        }
    }
    var exampleURL:URL?{guard let r=Bundle.main.resourceURL else{return nil};let url=r.appendingPathComponent("sample-step.csv");return FileManager.default.fileExists(atPath:url.path) ? url:nil}
}


private struct BenchRunStyle:ButtonStyle {
    var disabled:Bool
    func makeBody(configuration:Configuration)->some View {
        configuration.label
          .foregroundColor(.white).frame(maxWidth:.infinity,minHeight:29)
          .padding(.horizontal,6).background(Color(red:0.035,green:0.37,blue:0.33).opacity(disabled ? 0.45:(configuration.isPressed ? 0.82:1)),in:RoundedRectangle(cornerRadius:7))
    }
}
