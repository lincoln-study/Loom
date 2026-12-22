import AppKit
import Metal
import QuartzCore

func footprint() -> Double {
    var info = task_vm_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
    let result = withUnsafeMutablePointer(to: &info) { pointer in
        pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
    }
    return result == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : -1
}

func say(_ text: String) {
    print("TINY " + String(format: "%7.1f MB  ", footprint()) + text)
    fflush(stdout)
}

func rest(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }

let mode = CommandLine.arguments.dropFirst().first ?? "pass"
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
say("application, mode \(mode)")
let window = NSWindow(contentRect: NSRect(x: -12000, y: -12000, width: 960, height: 1360), styleMask: [.titled], backing: .buffered, defer: false)
window.contentView?.wantsLayer = true
window.orderFrontRegardless()
rest(0.3)
say("window without Metal")
let all = MTLCopyAllDevices()
print("TINY devices: \(all.map { "\($0.name) unified=\($0.hasUnifiedMemory) apple7=\($0.supportsFamily(.apple7)) mac2=\($0.supportsFamily(.mac2)) low=\($0.isLowPower)" })")
guard let device = MTLCreateSystemDefaultDevice() else {
    print("TINY no Metal device here")
    exit(3)
}
say("device \(device.name)")
let shared = device.makeCommandQueue()!
say("queue")

let source = """
#include <metal_stdlib>
using namespace metal;
struct Out { float4 position [[position]]; float2 uv; };
vertex Out corner(uint id [[vertex_id]]) {
    float2 p = float2((id << 1) & 2, id & 2);
    Out out; out.position = float4(p * 2 - 1, 0, 1); out.uv = p; return out;
}
fragment float4 paint(Out in [[stage_in]]) { return float4(in.uv, 0.5, 1); }
"""

func makePipeline() -> MTLRenderPipelineState {
    let library = try! device.makeLibrary(source: source, options: nil)
    let description = MTLRenderPipelineDescriptor()
    description.vertexFunction = library.makeFunction(name: "corner")
    description.fragmentFunction = library.makeFunction(name: "paint")
    description.colorAttachments[0].pixelFormat = .bgra8Unorm
    return try! device.makeRenderPipelineState(descriptor: description)
}

func makeLayer(count: Int) -> CAMetalLayer {
    let layer = CAMetalLayer()
    layer.device = device
    layer.pixelFormat = .bgra8Unorm
    layer.isOpaque = false
    layer.frame = window.contentView!.bounds
    layer.contentsScale = 2
    layer.drawableSize = CGSize(width: 1920, height: 2720)
    layer.maximumDrawableCount = count
    window.contentView!.layer!.addSublayer(layer)
    return layer
}

func draw(_ layer: CAMetalLayer, _ queue: MTLCommandQueue, _ pipeline: MTLRenderPipelineState?, waits: Bool) {
    autoreleasepool {
        guard let drawable = layer.nextDrawable() else { return print("TINY no drawable") }
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = drawable.texture
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        let buffer = queue.makeCommandBuffer()!
        let encoder = buffer.makeRenderCommandEncoder(descriptor: pass)!
        if let pipeline {
            encoder.setRenderPipelineState(pipeline)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        }
        encoder.endEncoding()
        buffer.present(drawable)
        buffer.commit()
        if waits { buffer.waitUntilCompleted() }
    }
}

func allocated() -> String { String(format: "Metal says %.1f MB", Double(device.currentAllocatedSize) / 1_048_576) }

switch mode {
case "pass":
    let layer = makeLayer(count: CommandLine.arguments.count > 2 ? Int(CommandLine.arguments[2])! : 3)
    for frame in 1 ... 60 {
        draw(layer, shared, nil, waits: frame == 1)
        rest(0.016)
        if [1, 2, 3, 10, 60].contains(frame) { say("clear passes: \(frame), \(allocated())") }
    }
    let pipeline = makePipeline()
    say("one runtime library and pipeline")
    for _ in 1 ... 10 { draw(layer, shared, pipeline, waits: false); rest(0.016) }
    say("10 passes with a triangle, \(allocated())")
    if let pause = ProcessInfo.processInfo.environment["TINY_PAUSE"].flatMap(Double.init) { rest(pause) }
default:
    let keeper = makePipeline()
    let steady = makeLayer(count: 2)
    for round in 0 ... 12 {
        autoreleasepool {
            let queue = mode == "queue" || mode == "all" ? device.makeCommandQueue()! : shared
            let pipeline = mode == "library" || mode == "all" ? makePipeline() : keeper
            let layer = mode == "layer" || mode == "all" ? makeLayer(count: 3) : steady
            for _ in 1 ... 10 { draw(layer, queue, pipeline, waits: false); rest(0.016) }
            if layer !== steady {
                layer.removeFromSuperlayer()
                layer.drawableSize = CGSize(width: 1, height: 1)
            }
            CATransaction.flush()
        }
        rest(0.1)
        say("round \(round) of new \(mode), \(allocated())")
    }
}
