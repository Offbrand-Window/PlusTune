import AppKit
import Foundation

// Native bitmap iconset: a scope trace with a quiet target line and a sharp first crest.
// Draw in a normalized 1024-point space so even Finder's smallest size stays legible.
let dest = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
try FileManager.default.createDirectory(at: dest, withIntermediateDirectories: true)
func color(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: r, green: g, blue: b, alpha: a)
}
for base in [16, 32, 128, 256, 512] { for scale in [1, 2] {
    let side = base * scale
    guard let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0), let ctx = NSGraphicsContext(bitmapImageRep: bitmap) else {
        fatalError("Could not allocate icon bitmap")
    }
    NSGraphicsContext.saveGraphicsState(); NSGraphicsContext.current = ctx
    ctx.cgContext.scaleBy(x: CGFloat(side)/1024, y: CGFloat(side)/1024)
    let glass = NSBezierPath(roundedRect: NSRect(x: 87,y: 87,width: 850,height: 850), xRadius: 191,yRadius: 191)
    NSGradient(starting:color(0.055,0.085,0.115),ending:color(0.135,0.207,0.239))!.draw(in:glass,angle:66)
    color(0.50,0.76,0.78,0.28).setStroke(); glass.lineWidth = 5; glass.stroke()
    NSGraphicsContext.saveGraphicsState(); glass.addClip()
    if side >= 128 {
        let fine = NSBezierPath()
        for x in stride(from:204,through:820,by:102){ fine.move(to:.init(x:x,y:200)); fine.line(to:.init(x:x,y:822)) }
        for y in stride(from:204,through:820,by:102){ fine.move(to:.init(x:200,y:y)); fine.line(to:.init(x:822,y:y)) }
        color(0.58,0.78,0.78,0.12).setStroke(); fine.lineWidth = 3; fine.stroke()
    }
    let target = NSBezierPath()
    for x in stride(from:190,through:800,by:62) { target.move(to:.init(x:x,y:579)); target.line(to:.init(x:x+28,y:579)) }
    color(0.98,0.75,0.42,0.80).setStroke(); target.lineWidth = side < 64 ? 14:9; target.lineCapStyle = .round; target.stroke()
    let trace = NSBezierPath()
    trace.move(to:.init(x:184,y:327)); trace.line(to:.init(x:275,y:327))
    trace.curve(to:.init(x:476,y:716),controlPoint1:.init(x:337,y:327),controlPoint2:.init(x:369,y:719))
    trace.curve(to:.init(x:641,y:567),controlPoint1:.init(x:530,y:718),controlPoint2:.init(x:553,y:540))
    trace.curve(to:.init(x:801,y:579),controlPoint1:.init(x:720,y:597),controlPoint2:.init(x:753,y:575))
    trace.lineCapStyle = .round; trace.lineJoinStyle = .round
    if side >= 64 { color(0.22,0.82,0.74,0.16).setStroke(); trace.lineWidth = 61; trace.stroke() }
    color(0.43,0.94,0.81).setStroke(); trace.lineWidth = side < 64 ? 48:33; trace.stroke()
    let node = NSBezierPath(ovalIn:.init(x:781,y:559,width:40,height:40)); color(0.88,0.98,0.94).setFill(); node.fill()
    NSGraphicsContext.restoreGraphicsState(); NSGraphicsContext.restoreGraphicsState()
    let suffix = scale == 1 ? "" : "@2x"
    guard let data = bitmap.representation(using:.png,properties:[:]) else { fatalError("Cannot encode icon") }
    try data.write(to:dest.appendingPathComponent("icon_\(base)x\(base)\(suffix).png"))
} }
