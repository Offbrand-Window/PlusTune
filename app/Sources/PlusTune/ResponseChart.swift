import SwiftUI

/// A single optimizer-produced telemetry sample; all axes show native controller units.
struct ResponsePoint: Equatable, Sendable {
    let time: Double
    let target: Double
    let position: Double
    let output: Double
}

struct ResponseChart: View {
    let samples: [ResponsePoint]
    let unit: String
    let settlingTime: Double?
    let title: String
    let baselineSamples: [ResponsePoint]
    let calibration: Bool
    @State private var compare = true

    @Environment(\.colorScheme) private var scheme
    @State private var inspection: Double?

    init(samples: [ResponsePoint], unit: String, settlingTime: Double?, title: String = "Step response", baselineSamples: [ResponsePoint] = [], calibration: Bool = false) {
        self.samples = samples
        self.unit = unit
        self.settlingTime = settlingTime
        self.title = title
        self.baselineSamples = baselineSamples
        self.calibration = calibration
    }

    private var palette: TracePalette { TracePalette(dark: scheme == .dark) }
    private var validData: Bool {
        guard samples.count > 1, let a = samples.first, let b = samples.last else { return false }
        return b.time > a.time && [a.time, b.time, a.position, b.position, a.target, b.target].allSatisfy(\.isFinite)
    }

    private func closestIndex(_ fraction: Double) -> Int {
        guard let start = samples.first?.time, let end = samples.last?.time, end > start else { return 0 }
        let t = start + (end-start)*min(1, max(0, fraction))
        var lo = 0, hi = samples.count-1
        while lo < hi {
            let mid = (lo+hi)/2
            if samples[mid].time < t { lo = mid + 1 } else { hi = mid }
        }
        return lo > 0 && t-samples[lo-1].time < samples[lo].time-t ? lo-1 : lo
    }
    private var inspected: ResponsePoint? {
        guard validData, let inspection else { return nil }
        return samples[closestIndex(inspection)]
    }
    private func moveSample(_ delta: Int) {
        guard validData, let start = samples.first?.time, let end = samples.last?.time else { return }
        let i = min(samples.count-1, max(0, closestIndex(inspection ?? 0)+delta))
        inspection = (samples[i].time-start)/(end-start)
    }
    private var summary: String {
        guard validData, let first = samples.first, let last = samples.last else { return "No simulation results." }
        if calibration {
            let base = "Measured relative travel \(number(last.position)) \(unit), recorded over \(number(last.time-first.time)) seconds."
            if let p = inspected { return base + " Selected \(number(p.time)) seconds, measured \(number(p.position)), applied command \(number(p.output))." }
            return base
        }
        let end = "Target \(number(last.target)) \(unit). Final position \(number(last.position)) \(unit) after \(number(last.time-first.time)) seconds."
        let settle = settlingTime.map { "Settled at \(number($0)) seconds." } ?? "Did not settle within this run."
        if let p = inspected { return end + " " + settle + " Selected \(number(p.time)) seconds, position \(number(p.position)), motor command \(number(p.output))." }
        return end + " " + settle
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .firstTextBaseline) { header; Spacer(minLength: 12); legend }
                VStack(alignment: .leading, spacing: 5) { header; legend }
            }
            if validData {
                plot
                HStack(spacing: 8) {
                    Image(systemName: "scope").accessibilityHidden(true)
                    if let p = inspected {
                        Text("\(number(p.time)) s   ·   \(number(p.position)) \(unit)   ·   command \(number(p.output))")
                            .monospacedDigit()
                    } else {
                        Text("Hover to inspect samples")
                    }
                    Spacer(minLength: 4)
                    Text("Time (s)").fixedSize()
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            } else {
                VStack(spacing: 8) {
                    Image(systemName: "waveform.path.ecg").font(.system(size: 24, weight: .light)).foregroundStyle(palette.signal)
                    Text(calibration ? "No calibration samples" : "No response yet").font(.body.weight(.medium))
                    Text(calibration ? "Import a recorded step test to inspect the model fit." : "Run the tuner to plot position and motor output.").font(.callout).foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, minHeight: 186)
                .background(palette.backdrop, in: RoundedRectangle(cornerRadius: 8))
            }
        }
        .accessibilityElement(children: .contain)
    }

    private var header: some View { Text(title).font(.title3.weight(.semibold)) }
    private var legend: some View {
        HStack(spacing: 14) {
            legendItem(calibration ? "Measured" : "Position", color: palette.signal)
            if !calibration { legendItem("Target", color: palette.reference, dashed: true) }
            if !baselineSamples.isEmpty {
                Toggle(isOn: $compare) {
                    legendItem(calibration ? "Model fit" : "Baseline", color: palette.comparison, dashed: true)
                }
                .toggleStyle(.checkbox).controlSize(.mini)
                .help(calibration ? "Compare the recorded positions with the fitted plant." : "Compare against the simulated response with the starting gains.")
            }
            legendItem("Output", color: palette.effort)
        }
        .font(.caption).foregroundStyle(.secondary)
    }
    private func legendItem(_ title: String, color: Color, dashed: Bool = false) -> some View {
        HStack(spacing: 5) {
            Canvas { c, size in
                var p = Path()
                p.move(to: .init(x: 0, y: size.height/2))
                p.addLine(to: .init(x: size.width, y: size.height/2))
                c.stroke(p, with: .color(color), style: .init(lineWidth: 2, lineCap: .round, dash: dashed ? [3, 3] : []))
            }.frame(width: 17, height: 9).accessibilityHidden(true)
            Text(title).fixedSize()
        }
    }

    private var plot: some View {
        GeometryReader { proxy in
            let geometry = TraceGeometry(size: proxy.size)
            let selected = inspected
            Canvas { raw, size in
                let c = raw
                let g = TraceGeometry(size: size), pal = palette
                guard g.position.width > 12, g.effort.height > 4, let first = samples.first, let last = samples.last else { return }
                let axis = TraceAxis(samples, compare ? baselineSamples : [], withTarget: !calibration)
                let t0 = first.time, t1 = last.time, span = t1-t0
                func x(_ t: Double) -> CGFloat { g.position.minX + (t-t0)/span*g.position.width }
                func y(_ v: Double) -> CGFloat { g.position.maxY - (v-axis.lower)/(axis.upper-axis.lower)*g.position.height }
                func motorY(_ v: Double) -> CGFloat { g.effort.midY-min(127,max(-127,v))/254*g.effort.height }
                func label(_ s: String, _ at: CGPoint, anchor: UnitPoint = .leading, ink: Color = pal.label, weight: Font.Weight = .regular) {
                    let text = Text(s).font(.system(size: 10, weight: weight).monospacedDigit()).foregroundColor(ink)
                    c.draw(text, at: at, anchor: anchor)
                }
                func line(_ a: CGPoint, _ b: CGPoint, _ ink: Color, _ w: CGFloat = 1, dash: [CGFloat] = []) {
                    var p = Path(); p.move(to:a); p.addLine(to:b)
                    c.stroke(p, with:.color(ink), style:.init(lineWidth:w, dash:dash))
                }
                c.fill(Path(roundedRect: CGRect(origin:.zero, size:size), cornerSize:.init(width:7,height:7)), with:.color(pal.backdrop))
                label(calibration ? "Travel (\(unit))" : "Position (\(unit))", .init(x: g.position.minX, y: 9), weight:.semibold)
                label("Motor command", .init(x:g.effort.minX,y:g.effort.minY-13), weight:.semibold)
                for i in 0...axis.steps {
                    let v = axis.lower+Double(i)*axis.step, yy = y(v)
                    line(.init(x:g.position.minX,y:yy),.init(x:g.position.maxX,y:yy),pal.grid)
                    label(tick(v, step:axis.step), .init(x:g.position.minX-8,y:yy), anchor:.trailing)
                }
                for v in [-127.0, 0, 127.0] {
                    let yy = motorY(v)
                    line(.init(x:g.effort.minX,y:yy),.init(x:g.effort.maxX,y:yy),pal.grid)
                    label(v > 0 ? "+127" : (v == 0 ? "0" : "−127"),.init(x:g.effort.minX-8,y:yy),anchor:.trailing)
                }
                let intervals = g.position.width < 360 ? 3 : 5
                for i in 0...intervals {
                    let t=t0+Double(i)*span/Double(intervals), xx=x(t)
                    line(.init(x:xx,y:g.position.minY),.init(x:xx,y:g.position.maxY),pal.grid)
                    line(.init(x:xx,y:g.effort.minY),.init(x:xx,y:g.effort.maxY),pal.grid)
                    label(tick(t,step:span/Double(intervals)),.init(x:xx,y:g.effort.maxY+12),anchor:i == 0 ? .leading : (i == intervals ? .trailing : .center))
                }

                var target=Path(), response=Path(), effort=Path()
                // At the engine's 10 ms cadence each vertex is meaningful. Don't interpolate the
                // controller's discrete output with a spline, which invents actuator overshoot.
                var seen = false
                for s in samples where [s.time,s.target,s.position,s.output].allSatisfy(\.isFinite) {
                    let xx=x(s.time)
                    let tp=CGPoint(x:xx,y:y(s.target)), pp=CGPoint(x:xx,y:y(s.position)), ep=CGPoint(x:xx,y:motorY(s.output))
                    if seen { target.addLine(to:tp); response.addLine(to:pp); effort.addLine(to:ep) }
                    else { target.move(to:tp); response.move(to:pp); effort.move(to:ep); seen=true }
                }
                c.drawLayer { layer in
                    layer.clip(to:Path(g.position.insetBy(dx:-1,dy:-1)))
                    layer.stroke(response,with:.color(pal.signal),style:.init(lineWidth:2.4,lineCap:.round,lineJoin:.round))
                    if compare && !baselineSamples.isEmpty {
                        var comparisonPath = Path(), hasValue = false
                        for v in baselineSamples where v.position.isFinite && v.time.isFinite {
                            let point = CGPoint(x:x(v.time),y:y(v.position))
                            if hasValue { comparisonPath.addLine(to:point) }
                            else { comparisonPath.move(to:point); hasValue=true }
                        }
                        layer.stroke(comparisonPath,with:.color(pal.comparison),style:.init(lineWidth:1.8,lineCap:.round,dash:[1,3]))
                    }
                    if !calibration {
                        layer.stroke(target,with:.color(pal.reference),style:.init(lineWidth:1.15,dash:[5,4]))
                    }
                }
                c.drawLayer { layer in
                    layer.clip(to:Path(g.effort.insetBy(dx:-1,dy:-1)))
                    layer.stroke(effort,with:.color(pal.effort),style:.init(lineWidth:1.8,lineCap:.round,lineJoin:.round))
                }
                if let ts = settlingTime, ts.isFinite, ts>=t0, ts<=t1 {
                    let xx=x(ts)
                    line(.init(x:xx,y:g.position.minY),.init(x:xx,y:g.position.maxY),pal.signal.opacity(0.50),1,dash:[2,4])
                    let lx=min(g.position.maxX-4,max(g.position.minX+106,xx))
                    label("Settled",.init(x:lx,y:9),anchor:lx>g.position.maxX-60 ? .trailing : .leading,ink:pal.signal)
                }
                if let s = selected {
                    let xx=x(s.time), yy=y(s.position)
                    line(.init(x:xx,y:g.position.minY),.init(x:xx,y:g.effort.maxY),pal.reference.opacity(0.8))
                    for (pt,color) in [(CGPoint(x:xx,y:yy),pal.signal),(CGPoint(x:xx,y:motorY(s.output)),pal.effort)] {
                        c.fill(Path(ellipseIn:CGRect(x:pt.x-4.5,y:pt.y-4.5,width:9,height:9)),with:.color(pal.backdrop))
                        c.fill(Path(ellipseIn:CGRect(x:pt.x-3,y:pt.y-3,width:6,height:6)),with:.color(color))
                    }
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let p):
                    if p.x >= geometry.position.minX && p.x <= geometry.position.maxX {
                        inspection=(p.x-geometry.position.minX)/geometry.position.width
                    } else { inspection=nil }
                case .ended: inspection=nil
                }
            }
        }
        .frame(minHeight: 190, idealHeight: 224, maxHeight: 246)
        .focusable()
        .onMoveCommand { d in
            if d == .left { moveSample(-1) } else if d == .right { moveSample(1) }
        }
        .accessibilityElement(children:.ignore)
        .accessibilityLabel(calibration ? "Measured calibration and model fit chart" : "Simulated response chart")
        .accessibilityValue(summary)
        .accessibilityHint("Adjust to inspect adjacent samples.")
        .accessibilityAdjustableAction { d in
            switch d { case .increment: moveSample(1); case .decrement: moveSample(-1); @unknown default: break }
        }
    }
}

private struct TraceGeometry {
    let position: CGRect
    let effort: CGRect
    init(size: CGSize) {
        let l:CGFloat=49, r:CGFloat=13, t:CGFloat=25
        let w=max(1,size.width-l-r), h=max(185,size.height)
        let outputH=max(31,min(48,h*0.18)), bottom=h-23, outputTop=bottom-outputH
        position = .init(x:l,y:t,width:w,height:max(1,outputTop-32-t))
        effort = .init(x:l,y:outputTop,width:w,height:outputH)
    }
}

private struct TraceAxis {
    let lower: Double, upper: Double, step: Double, steps: Int
    init(_ samples: [ResponsePoint], _ comparison: [ResponsePoint], withTarget: Bool) {
        var low=0.0, high=0.0
        for s in samples {
            if withTarget && s.target.isFinite { low=min(low,s.target); high=max(high,s.target) }
            if s.position.isFinite { low=min(low,s.position); high=max(high,s.position) }
        }
        for s in comparison where s.position.isFinite { low=min(low,s.position); high=max(high,s.position) }
        if high-low < 0.000001 { low -= 0.5; high += 0.5 }
        let rough = (high-low)/3.65
        let decade = pow(10.0,floor(log10(rough))), norm=rough/decade
        let step = (norm<=1 ? 1 : norm<=2 ? 2 : norm<=2.5 ? 2.5 : norm<=5 ? 5 : 10)*decade
        let floorVal=floor(low/step)*step
        var ceilVal=ceil(high/step)*step
        if ceilVal-floorVal < step { ceilVal=floorVal+step }
        self.lower=floorVal; self.upper=ceilVal; self.step=step
        self.steps=max(1,min(8,Int(((ceilVal-floorVal)/step).rounded())))
    }
}

private struct TracePalette {
    let signal: Color, comparison: Color, effort: Color, reference: Color, grid: Color, backdrop: Color, label: Color
    init(dark: Bool) {
        comparison = dark ? Color(red:0.78,green:0.69,blue:0.91) : Color(red:0.44,green:0.34,blue:0.58)
        signal = dark ? Color(red:0.36,green:0.86,blue:0.73) : Color(red:0.02,green:0.43,blue:0.36)
        effort = dark ? Color(red:0.96,green:0.68,blue:0.36) : Color(red:0.66,green:0.34,blue:0.08)
        reference = dark ? Color(white:0.79) : Color(white:0.36)
        grid = dark ? Color(white:0.26) : Color(white:0.85)
        backdrop = dark ? Color(red:0.12,green:0.14,blue:0.15) : Color(red:0.974,green:0.975,blue:0.966)
        label = dark ? Color(white:0.82) : Color(white:0.33)
    }
}

private func number(_ value: Double) -> String {
    value.formatted(.number.precision(.fractionLength(0...2)))
}
private func tick(_ value: Double, step: Double) -> String {
    let digits = min(4,max(0,Int(ceil(-log10(max(step,0.000001))))+1))
    return value.formatted(.number.precision(.fractionLength(0...digits)))
}

/// A downsampled, measured excitation trace paired with the fitted model's prediction.
/// Raw positions may have a sensor offset. For visual comparison, both traces are
/// shown as travel from their own first sample, on the capture's elapsed-time axis.
struct CalibrationPoint: Codable, Equatable, Sendable {
    let time: Double
    let position: Double
    let predicted: Double
    let output: Double
}

struct CalibrationChart: View {
    let points: [CalibrationPoint]
    let unit: String
    init(points: [CalibrationPoint], unit: String) { self.points = points; self.unit = unit }
    init(samples: [CalibrationPoint], unit: String) { self.init(points:samples, unit:unit) }

    var body: some View {
        let t0=points.first?.time ?? 0
        let p0=points.first?.position ?? 0
        let f0=points.first?.predicted ?? 0
        let measured = points.map { ResponsePoint(time:$0.time-t0,target:0,position:$0.position-p0,output:$0.output) }
        let fitted = points.map { ResponsePoint(time:$0.time-t0,target:0,position:$0.predicted-f0,output:$0.output) }
        ResponseChart(samples:measured, unit:unit, settlingTime:nil, title:"Measured step test", baselineSamples:fitted, calibration:true)
    }
}
