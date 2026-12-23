import LoomGeometry
import Foundation
import LoomCore

typealias ChartPlotGeometry = ChartPlotLayout<CoreGraphicsChartPaths>
typealias ChartPlotPath = ChartSeriesPath<CGPath>

extension LoomStrokeCap {
    var lineCap: CGLineCap {
        switch self {
        case .butt: return .butt
        case .round: return .round
        case .square: return .square
        }
    }
}

extension LoomStrokeJoin {
    var lineJoin: CGLineJoin {
        switch self {
        case .miter: return .miter
        case .round: return .round
        case .bevel: return .bevel
        }
    }
}

enum CoreGraphicsChartPaths: ChartPathBuilder {
    static func polyline(_ points: [CGPoint], closed: Bool) -> CGPath {
        let path = CGMutablePath()
        path.addLines(between: points)
        if closed { path.closeSubpath() }
        return path
    }

    static func outline(_ line: CGPath, as style: ChartSeriesLine) -> CGPath {
        line.copy(strokingWithWidth: style.width, lineCap: style.cap.lineCap, lineJoin: style.join.lineJoin, miterLimit: ChartSeriesLine.miterLimit)
    }

    static func underlay(_ line: CGPath, end: CGPoint, start: CGPoint) -> CGPath? {
        guard let fill = line.mutableCopy() else { return nil }
        fill.addLine(to: end)
        fill.addLine(to: start)
        fill.closeSubpath()
        return fill
    }

    static func rectangles(_ rects: [CGRect]) -> CGPath {
        let path = CGMutablePath()
        path.addRects(rects)
        return path
    }

    static func rectangle(_ rect: CGRect) -> CGPath {
        CGPath(rect: rect, transform: nil)
    }
}

extension ChartPlotLayout where Builder == CoreGraphicsChartPaths {
    func preview(_ input: ChartPlotInput, colors: [CGColor], space: CGColorSpace) -> CGImage? {
        let pixels = LoomChartPreviewSizePlan.pixelSize(size: input.size, scale: input.scale)
        let width = pixels.width
        let height = pixels.height
        guard LoomChartPreviewSizePlan.isValidPreviewSize(width: width, height: height) else { return nil }
        let dims = LoomChartPreviewSizePlan.bitmapDimensions(width: width, height: height)
        guard let bitmap = LoomBitmap(width: dims.width, height: dims.height, space: space) else { return nil }
        let ctx = bitmap.context
        ctx.translateBy(x: 0, y: height)
        ctx.scaleBy(x: input.scale, y: -input.scale)
        let line = ChartSeriesLine(type: input.type, preview: true)
        ctx.setLineWidth(line.width)
        ctx.setLineCap(line.cap.lineCap)
        ctx.setLineJoin(line.join.lineJoin)
        for part in makePaths(input) {
            ctx.addPath(part.path)
            if part.stroke {
                ctx.setStrokeColor(colors[part.seriesIndex])
                ctx.strokePath()
            } else {
                ctx.setFillColor(colors[part.seriesIndex])
                ctx.fillPath()
            }
        }
        return bitmap.makeImage()
    }
}
