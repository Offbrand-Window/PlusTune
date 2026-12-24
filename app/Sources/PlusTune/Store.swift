import SwiftUI
import AppKit
import UniformTypeIdentifiers

@MainActor final class BenchStore: ObservableObject {
    @Published var mode:TuningMode = .motionSetpoint
    @Published var axis:Axis = .distance
    @Published var targetsText="12, 24, 48"
    @Published var velocity="60"
    @Published var tau="0.20"
    @Published var deadzone="5"
    @Published var cap="80"
    @Published var duration="4"
    @Published var kp="8"
    @Published var ki="0"
    @Published var kd="4"
    @Published var budget=120
    @Published var running=false
    @Published var fitting=false
    @Published var note=""
    @Published var problem=""
    @Published var session:Session?
    @Published var trialIndex=0
    @Published var measured:FittedModel?
    @Published var sourceName=""
    @Published var fittedAxis:Axis?
    private var current:EngineJob?
    private var ticket=UUID()
    var modelSource:String {
        guard let m=measured, fittedAxis==axis else {return "Manual plant model"}
        let matches = Double(velocity)==m.maxVelocity && Double(tau)==m.timeConstant && Double(deadzone)==m.deadzone
        return matches ? "Fitted: "+sourceName : "Edited fit: "+sourceName
    }
    var busy:Bool {running || fitting}
    var changed:Bool {guard let s=session else{return false};return (try? request()) != s.request || s.axis != axis || s.source != modelSource }
    var allTrials:[Trial] {guard let result=session?.result else{return []};return result.trials+(result.validationTrials ?? [])}
    var selectedTrial:Trial? {allTrials.indices.contains(trialIndex) ? allTrials[trialIndex]:nil}
    func choose(axis new:Axis) {
        guard new != axis else{return}; axis=new; measured=nil;sourceName="";fittedAxis=nil
        switch new {
        case .distance: targetsText="12, 24, 48"; velocity="60"
        case .angle: targetsText="30, 90, 135";velocity="260"
        case .mechanism: targetsText="10, 30, 50";velocity="75"
        }
        tau="0.20";deadzone="5"
    }
    func request()throws->TuneRequest {
        let pieces=targetsText.components(separatedBy:",").map{$0.trimmingCharacters(in:.whitespacesAndNewlines)}
        guard (1...12).contains(pieces.count) else {throw BenchError("Enter 1–12 signed targets separated by commas.")}
        let ts=try pieces.map {t->Double in guard let x=Double(t),x.isFinite,(0.05...2000).contains(abs(x)) else{throw BenchError("Each target must be a nonzero distance or angle, magnitude 0.05–2,000. Separate targets with commas.")};return x}
        func field(_ s:String,_ name:String)throws->Double {guard let n=Double(s),n.isFinite else {throw BenchError("Enter a finite number for "+name+".")};return n}
        return try TuneRequest(mode:mode,targets:ts,maxVelocity:field(velocity,"full-speed rate"),timeConstant:field(tau,"time constant"),deadzone:field(deadzone,"deadzone"),dt:0.01,maxOutput:field(cap,"output limit"),duration:field(duration,"trial duration"),initial:Gains(kp:field(kp,"P"),ki:field(ki,"I"),kd:field(kd,"D")),budget:budget)
    }
    func cancel() { current?.cancel(); current=nil; ticket=UUID();running=false;fitting=false;note="Cancelled.";problem="" }
    func tune() {
        guard !busy else{return}
        do {
            let req=try request(), input=try JSONEncoder().encode(req),unit=axis,source=modelSource
            start(input,args:[],isFit:false) { data in
                let r=try JSONDecoder().decode(TuneResult.self,from:data)
                guard !r.knots.isEmpty,!r.trials.isEmpty,r.trials.allSatisfy({!$0.samples.isEmpty}) else{throw BenchError("The engine returned an incomplete response.")}
                self.session=Session(axis:unit,source:source,request:req,result:r);self.trialIndex=0
                self.note="Completed \(r.evaluations) evaluations."
            }
        } catch {problem=error.localizedDescription;note=""}
    }
    func start(_ input:Data,args:[String],isFit:Bool,then:@escaping @MainActor(Data)throws->Void) {
        guard !busy else{return}
        let job=EngineJob(), id=UUID();current=job;ticket=id;problem="";note=""
        running = !isFit;fitting=isFit
        Task {
            let value=await Task.detached(priority:.userInitiated) {Result {try job.execute(input,args:args)}}.value
            guard id==ticket else {return};running=false;fitting=false;current=nil
            do{try then(value.get())}catch{problem=error.localizedDescription}
        }
    }
    func fit(_ data:Data,name:String) {
        guard data.count<=4*1024*1024 else {problem="Use a CSV file smaller than 4 MiB.";return}
        let u=axis
        start(data,args:["--identify"],isFit:true){ bytes in
            let fit=try JSONDecoder().decode(FittedModel.self,from:bytes)
            self.velocity=String(fit.maxVelocity);self.tau=String(fit.timeConstant);self.deadzone=String(fit.deadzone)
            self.measured=fit;self.sourceName=name;self.fittedAxis=u;self.note="Measured model applied. Run a tune to predict gains."
        }
    }
    func showImport(){
        guard !busy else{return};let p=NSOpenPanel();p.allowedContentTypes=[.commaSeparatedText,.plainText,.text];p.title="Fit model from telemetry CSV";p.canChooseDirectories=false;p.allowsMultipleSelection=false
        if p.runModal() == .OK,let url=p.url {
            do {guard (try url.resourceValues(forKeys:[.fileSizeKey]).fileSize ?? 0)<=4*1024*1024 else{throw BenchError("Use a CSV file smaller than 4 MiB.")};fit(try Data(contentsOf:url),name:url.lastPathComponent)}catch{problem=error.localizedDescription}
        }
    }
    static func save(_ data:Data,name:String,type:UTType)throws->Bool {
        let panel=NSSavePanel();panel.nameFieldStringValue=name;panel.allowedContentTypes=[type];panel.canCreateDirectories=true
        guard panel.runModal() == .OK,let url=panel.url else{return false}
        try data.write(to:url,options:.atomic); return true
    }
    func export(_ kind:ExportKind) {
        guard let s=session else{return}
        do {
            let data:Data,name:String,type:UTType
            switch kind {
            case .cpp: data=Data(s.cpp().utf8);name="PlusTune-gains.cpp";type = .cPlusPlusSource
            case .csv: data=Data(s.csv().utf8);name="PlusTune-predictions.csv";type = .commaSeparatedText
            case .json:let encoder=JSONEncoder();encoder.outputFormatting=[.prettyPrinted,.sortedKeys];data=try encoder.encode(s);name="PlusTune-session.json";type = .json
            }
            if try Self.save(data,name:name,type:type){note="Saved "+name;problem=""}
        }catch{problem=error.localizedDescription}
    }
    func copyCode(){guard let s=session else{return};NSPasteboard.general.clearContents();NSPasteboard.general.setString(s.cpp(),forType:.string);note="PlusLib C++ copied.";problem=""}
}
