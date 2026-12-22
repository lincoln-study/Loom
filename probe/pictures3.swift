import AppKit
import Accelerate
import CoreGraphics
import CoreImage
import IOSurface
import Metal
import MetalKit
import QuartzCore

func footprint() -> Double {
    var info = task_vm_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
    let result = withUnsafeMutablePointer(to: &info) { pointer in
        pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
    }
    return result == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : -1
}

struct Region { let tag: UInt32; let size: UInt64; let resident: UInt32; let dirty: UInt32; let shared: UInt8 }
func region(_ address: UnsafeRawPointer) -> Region {
    var at = mach_vm_address_t(UInt(bitPattern: address))
    var size: mach_vm_size_t = 0
    var info = vm_region_extended_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<vm_region_extended_info_data_t>.size / MemoryLayout<natural_t>.size)
    var name: mach_port_t = 0
    _ = withUnsafeMutablePointer(to: &info) { pointer in
        pointer.withMemoryRebound(to: Int32.self, capacity: Int(count)) { mach_vm_region(mach_task_self_, &at, &size, VM_REGION_EXTENDED_INFO, $0, &count, &name) }
    }
    return Region(tag: info.user_tag, size: size, resident: info.pages_resident, dirty: info.pages_dirtied, shared: info.share_mode)
}

func summary() -> [String: String] {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/vmmap")
    process.arguments = ["--summary", "\(getpid())"]
    let pipe = Pipe()
    process.standardOutput = pipe
    process.standardError = FileHandle.nullDevice
    try! process.run()
    let output = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
    process.waitUntilExit()
    var kept: [String: String] = [:]
    for line in output.split(separator: "\n") {
        for name in ["CG raster data", "CG image", "MALLOC_LARGE", "MALLOC_MEDIUM", "MALLOC_SMALL", "MALLOC metadata", "Core Animation", "IOSurface", "IOAccelerator", "VM_ALLOCATE", "ImageIO", "CoreImage", "Activity Tracing"] where line.hasPrefix(name) {
            let words = line.dropFirst(name.count).split(separator: " ").filter { $0.first?.isNumber == true }
            if words.count >= 3 { kept[name] = "\(words[0])/\(words[1])/\(words[2])" }
        }
    }
    return kept
}

let sRGB = CGColorSpace(name: CGColorSpace.sRGB)!
let bgra = CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
let mode = CommandLine.arguments.dropFirst().first ?? "data"
let source = CommandLine.arguments.dropFirst(2).first ?? "context"
let side = Int(CommandLine.arguments.dropFirst(3).first ?? "512")!
let row = side * 4
let amount = 64 * 1_048_576 / (row * side)
let device = MTLCopyAllDevices().first!
let queue = device.makeCommandQueue()!

func drawn(_ seed: Int, in context: CGContext) {
    context.setFillColor(CGColor(srgbRed: CGFloat(seed % 7) / 7, green: CGFloat(seed % 5) / 5, blue: 0.4, alpha: 1))
    context.fill(CGRect(x: 0, y: 0, width: side, height: side))
    context.setFillColor(CGColor(srgbRed: 0.1, green: 0.9, blue: CGFloat(seed % 3) / 3, alpha: 1))
    context.fillEllipse(in: CGRect(x: 0, y: 0, width: side, height: side))
}

func surface() -> IOSurfaceRef {
    IOSurfaceCreate([kIOSurfaceWidth: side, kIOSurfaceHeight: side, kIOSurfaceBytesPerElement: 4, kIOSurfacePixelFormat: 0x42475241] as CFDictionary)!
}

func picture(_ seed: Int) -> CGImage {
    switch source {
    case "provider":
        let context = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: row, space: sRGB, bitmapInfo: bgra)!
        drawn(seed, in: context)
        let copy = Data(bytes: context.data!, count: row * side)
        return CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: row, space: sRGB, bitmapInfo: CGBitmapInfo(rawValue: bgra), provider: CGDataProvider(data: copy as CFData)!, decode: nil, shouldInterpolate: true, intent: .defaultIntent)!
    case "jpeg":
        let context = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: row, space: sRGB, bitmapInfo: bgra)!
        drawn(seed, in: context)
        let file = NSMutableData()
        let destination = CGImageDestinationCreateWithData(file, "public.jpeg" as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, context.makeImage()!, nil)
        CGImageDestinationFinalize(destination)
        return CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithData(file, nil)!, 0, nil)!
    default:
        let context = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: row, space: sRGB, bitmapInfo: bgra)!
        drawn(seed, in: context)
        return context.makeImage()!
    }
}

var values: [Double] = [footprint()]
var pictures = (0 ..< amount).map(picture)
values.append(footprint())
let before = summary()
let base = footprint()
var held: [Any] = []
var note = ""
let whole = CGRect(x: 0, y: 0, width: side, height: side)

func context(_ data: UnsafeMutableRawPointer?, height: Int = side, bytesPerRow: Int = row) -> CGContext {
    let made = CGContext(data: data, width: side, height: height, bitsPerComponent: 8, bytesPerRow: bytesPerRow, space: sRGB, bitmapInfo: bgra)!
    made.setBlendMode(.copy)
    return made
}

let started = CACurrentMediaTime()
switch mode {
case "data":
    for image in pictures { autoreleasepool { held.append(image.dataProvider!.data!) } }
    let first = held[0] as! CFData, again = pictures[0].dataProvider!.data!
    let place = region(UnsafeRawPointer(CFDataGetBytePtr(first)!))
    note = "tag \(place.tag), \(place.size / 1024) KB, share mode \(place.shared); a second read gives the \(CFDataGetBytePtr(first) == CFDataGetBytePtr(again) ? "same" : "another") address"
case "data as Data":
    for image in pictures { autoreleasepool { held.append(image.dataProvider!.data! as Data) } }
case "one buffer from data":
    let scratch = UnsafeMutableRawPointer.allocate(byteCount: row * side, alignment: 16384)
    for image in pictures { autoreleasepool { let data = image.dataProvider!.data!; memcpy(scratch, CFDataGetBytePtr(data)!, min(CFDataGetLength(data), row * side)) } }
    scratch.deallocate()
case "remap", "remap copy", "remap texture":
    let scratch = UnsafeMutableRawPointer.allocate(byteCount: row * side, alignment: 16384)
    let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: side, height: side, mipmapped: false)
    descriptor.storageMode = device.supportsFamily(.apple1) ? .shared : .managed
    let into = device.makeTexture(descriptor: descriptor)!
    var offsets = Set<UInt>(), failures = 0, wrong = 0
    for image in pictures { autoreleasepool {
        let data = image.dataProvider!.data!, length = CFDataGetLength(data)
        let start = UInt(bitPattern: CFDataGetBytePtr(data)!), page = UInt(vm_page_size)
        offsets.insert(start % page)
        let first = start / page * page, size = (start + UInt(length) + page - 1) / page * page - first
        var place: mach_vm_address_t = 0, current: vm_prot_t = 0, maximum: vm_prot_t = 0
        guard mach_vm_remap(mach_task_self_, &place, mach_vm_size_t(size), 0, VM_FLAGS_ANYWHERE, mach_task_self_, mach_vm_address_t(first), mode == "remap copy" ? 1 : 0, &current, &maximum, VM_INHERIT_NONE) == KERN_SUCCESS else { failures += 1; return }
        let pixels = UnsafeRawPointer(bitPattern: UInt(place) + start - first)!
        if mode == "remap texture" {
            into.replace(region: MTLRegionMake2D(0, 0, side, side), mipmapLevel: 0, withBytes: pixels, bytesPerRow: image.bytesPerRow)
        } else {
            memcpy(scratch, pixels, min(length, row * side))
            let middle = scratch.load(fromByteOffset: side / 2 * image.bytesPerRow + side / 2 * 4 + 1, as: UInt8.self)
            if middle != 230 { wrong += 1 }
        }
        mach_vm_deallocate(mach_task_self_, place, mach_vm_size_t(size))
    } }
    scratch.deallocate()
    note = "start of the pixels in a page: \(offsets.sorted().prefix(4)), failures \(failures), wrong pixels \(wrong), page \(vm_page_size)"
case "no-copy buffer":
    let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: side, height: side, mipmapped: false)
    descriptor.storageMode = .private
    let into = device.makeTexture(descriptor: descriptor)!
    var failures = 0
    for image in pictures { autoreleasepool {
        let data = image.dataProvider!.data!, length = CFDataGetLength(data)
        let start = UInt(bitPattern: CFDataGetBytePtr(data)!), page = UInt(vm_page_size)
        let first = start / page * page, size = (start + UInt(length) + page - 1) / page * page - first
        guard let buffer = device.makeBuffer(bytesNoCopy: UnsafeMutableRawPointer(bitPattern: first)!, length: Int(size), options: device.hasUnifiedMemory ? .storageModeShared : .storageModeShared, deallocator: nil) else { failures += 1; return }
        let commands = queue.makeCommandBuffer()!, blit = commands.makeBlitCommandEncoder()!
        blit.copy(from: buffer, sourceOffset: Int(start - first), sourceBytesPerRow: image.bytesPerRow, sourceBytesPerImage: image.bytesPerRow * side, sourceSize: MTLSize(width: side, height: side, depth: 1), to: into, destinationSlice: 0, destinationLevel: 0, destinationOrigin: MTLOrigin(x: 0, y: 0, z: 0))
        blit.endEncoding()
        commands.commit()
        commands.waitUntilCompleted()
    } }
    note = "failures \(failures)"
case "second image":
    for image in pictures { autoreleasepool { held.append(image.copy(colorSpace: CGColorSpaceCreateDeviceRGB())!.dataProvider!.data!) } }
case "cropped image":
    for image in pictures { autoreleasepool { held.append(image.cropping(to: whole)!.dataProvider!.data!) } }
case "one pixel":
    for image in pictures { autoreleasepool { held.append(image.cropping(to: CGRect(x: 3, y: side - 3, width: 1, height: 1))!.dataProvider!.data!) } }
case "draw":
    for image in pictures { let into = context(nil); into.draw(image, in: whole); held.append(into) }
case "draw one buffer":
    let into = context(nil)
    for image in pictures { into.draw(image, in: whole) }
case "staging buffer":
    let stride = (row + 255) / 256 * 256
    let buffer = device.makeBuffer(length: stride * side, options: .storageModeShared)!
    let into = context(buffer.contents(), bytesPerRow: stride)
    for image in pictures { into.draw(image, in: whole) }
case "surface":
    let shared = surface()
    IOSurfaceLock(shared, [], nil)
    let into = context(IOSurfaceGetBaseAddress(shared), bytesPerRow: IOSurfaceGetBytesPerRow(shared))
    for image in pictures { into.draw(image, in: whole) }
    IOSurfaceUnlock(shared, [], nil)
case "vImage":
    for image in pictures {
        var format = vImage_CGImageFormat(bitsPerComponent: 8, bitsPerPixel: 32, colorSpace: sRGB, bitmapInfo: CGBitmapInfo(rawValue: bgra))!
        var into = vImage_Buffer()
        _ = vImageBuffer_InitWithCGImage(&into, &format, nil, image, vImage_Flags(kvImageNoFlags))
        free(into.data)
    }
case "texture loader":
    let loader = MTKTextureLoader(device: device)
    for image in pictures { autoreleasepool { held.append(try! loader.newTexture(cgImage: image, options: [.SRGB: false, .textureStorageMode: MTLStorageMode.private.rawValue])) } }
case "core image":
    let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: side, height: side, mipmapped: false)
    descriptor.usage = [.shaderRead, .shaderWrite, .renderTarget]
    descriptor.storageMode = .private
    let into = device.makeTexture(descriptor: descriptor)!
    let renderer = CIContext(mtlCommandQueue: queue, options: [.cacheIntermediates: false, .workingColorSpace: NSNull()])
    for image in pictures { autoreleasepool {
        let buffer = queue.makeCommandBuffer()!
        renderer.render(CIImage(cgImage: image), to: into, commandBuffer: buffer, bounds: whole, colorSpace: sRGB)
        buffer.commit()
        buffer.waitUntilCompleted()
    } }
case "layer renderer":
    let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: side, height: side, mipmapped: false)
    descriptor.usage = [.shaderRead, .renderTarget]
    descriptor.storageMode = .private
    let into = device.makeTexture(descriptor: descriptor)!
    let renderer = CARenderer(mtlTexture: into, options: [kCARendererMetalCommandQueue: queue])
    let layer = CALayer()
    layer.frame = whole
    renderer.layer = layer
    renderer.bounds = whole
    for image in pictures { autoreleasepool {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.contents = image
        CATransaction.commit()
        CATransaction.flush()
        renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
        renderer.addUpdate(whole)
        renderer.render()
        renderer.endFrame()
        let buffer = queue.makeCommandBuffer()!
        buffer.commit()
        buffer.waitUntilCompleted()
    } }
    layer.contents = nil
    let check = device.makeBuffer(length: 256 * side * 4, options: .storageModeShared)!
    let buffer = queue.makeCommandBuffer()!
    let blit = buffer.makeBlitCommandEncoder()!
    blit.copy(from: into, sourceSlice: 0, sourceLevel: 0, sourceOrigin: MTLOrigin(x: side / 2, y: side / 2, z: 0), sourceSize: MTLSize(width: 1, height: 1, depth: 1), to: check, destinationOffset: 0, destinationBytesPerRow: 256, destinationBytesPerImage: 256)
    blit.endEncoding()
    buffer.commit()
    buffer.waitUntilCompleted()
    let pixel = check.contents().bindMemory(to: UInt8.self, capacity: 4)
    note = "middle pixel BGRA \(pixel[0]) \(pixel[1]) \(pixel[2]) \(pixel[3])"
case "window layer":
    let window = NSWindow(contentRect: whole, styleMask: [.titled], backing: .buffered, defer: false)
    window.contentView!.wantsLayer = true
    for image in pictures { let layer = CALayer(); layer.frame = whole; layer.contents = image; window.contentView!.layer!.addSublayer(layer) }
    window.orderFrontRegardless()
    CATransaction.flush()
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.5))
    held.append(window)
default: break
}
let took = (CACurrentMediaTime() - started) * 1000
values.append(footprint() - base)
let after = summary()
held.removeAll()
for _ in 0 ..< 3 { autoreleasepool { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) } }
values.append(footprint() - base)
pictures.removeAll()
values.append(footprint() - base)
let changed = Set(before.keys).union(after.keys).filter { before[$0] != after[$0] }.sorted().map { "\($0) \(before[$0] ?? "0") -> \(after[$0] ?? "0")" }.joined(separator: "; ")
func column(_ text: String, _ width: Int) -> String { text.padding(toLength: width, withPad: " ", startingAt: 0) }
print("TAB | \(column(source, 8)) | \(column("\(side)", 4)) | \(column(mode, 15)) | " + values.enumerated().map { String(format: $0.offset < 2 ? "%6.1f" : "%+6.1f", $0.element) }.joined(separator: " | ") + String(format: " | %6.1f ms", took))
print("REG | \(source) \(side) \(mode) | \(changed)\(note.isEmpty ? "" : " | " + note)")
