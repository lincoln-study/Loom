import XCTest
import LoomSIMD
@testable import Loom3DPhysics

final class HullEdgeContactTests: XCTestCase {
    private func world() -> P3World {
        var definition = P3WorldDef()
        definition.workers = 1
        return P3World(definition)
    }

    func testNeedleUnderABoxEdgeLeavesAcrossTheEdge() {
        let w = world()
        let body = w.createBody(.init(type: .static))
        let along = simd_normalize(V3(1, -1, 0)), out = simd_normalize(V3(1, 1, 0))
        var points: [V3] = []
        for side in [out, -out, V3(0, 0, 1), V3(0, 0, -1)] {
            points.append(along / 2 + side / 100)
            points.append(side / 100 - along / 2)
        }
        let shapes = [w.addShape(body, .box(halfExtents: V3(1, 1, 1))), w.addShape(body, .hull(points: points))]
        let box = w.polys[w.shapes[shapes[0]].poly], needle = w.polys[w.shapes[shapes[1]].poly]
        var scratch = P3Scratch()
        for (a, b, side) in [(box, needle, Float(1)), (needle, box, -1)] {
            var cache = P3SatCache()
            let xf = P3Transform(p: side * V3(0.95, 0.95, 0), q: p3Identity)
            let manifold = P3Collide.polys(a, b, w.geometryRows, xf, &scratch, &cache)
            XCTAssertEqual(manifold.count, 1)
            XCTAssertEqual(cache.feature >> 28, 3)
            XCTAssertEqual(manifold.p0.separation, -0.05 * Float(2).squareRoot() - 0.01, accuracy: 1e-5)
            XCTAssertLessThan(len3(manifold.normal - side * out), 1e-5)
        }
    }

    func testHullContactsUseTheWidestGapOfAllEdgePairs() {
        let w = world()
        let body = w.createBody(.init(type: .static))
        var random = P3Scenes.Random(0x3D9E)
        func vector(_ scale: Float) -> V3 {
            V3(random.range(-scale, scale), random.range(-scale, scale), random.range(-scale, scale))
        }
        let wedge = [V3(0, 0, 0), V3(1, 0, 0), V3(0, 0.6, 0), V3(0, 0, 0.8), V3(1, 0, 0.8), V3(0, 0.6, 0.8)]
        let geometries: [P3Geometry] = [
            .box(halfExtents: V3(0.5, 0.2, 0.3)), .box(halfExtents: V3(0.8, 0.03, 0.6)), .hull(points: wedge),
            .hull(points: (0..<8).map { _ in vector(0.6) }), .hull(points: (0..<8).map { _ in vector(0.4) }),
        ]
        let shapes = geometries.map { w.addShape(body, $0) }
        let polys = shapes.map { w.polys[w.shapes[$0].poly] }
        let rows = w.geometryRows
        func gap(_ axis: V3, _ low: [V3], _ high: [V3]) -> Float {
            high.reduce(.infinity) { min($0, dot3(axis, $1)) } - low.reduce(-.infinity) { max($0, dot3(axis, $1)) }
        }
        func normals(_ p: P3PolyData) -> [V3] {
            (0..<Int(p.fCount)).map { let plane = P3Rows(rows.planes, from: p.planeStart)[$0]; return V3(plane.x, plane.y, plane.z) }
        }
        func edges(_ p: P3PolyData, _ verts: [V3]) -> [V3] {
            (0..<Int(p.eCount)).map { let edge = P3Rows(rows.edges, from: p.eStart)[$0]; return verts[Int(edge.v2)] - verts[Int(edge.v1)] }
        }
        var scratch = P3Scratch()
        var touching = 0, apart = 0, faces = 0
        for a in polys {
            let vertsA = (0..<Int(a.vCount)).map { P3Rows(rows.verts, from: a.vStart)[$0] }
            for b in polys {
                for _ in 0..<16 {
                    let xf = P3Transform(p: vector(0.8), q: simd_quatf(angle: random.range(-3, 3), axis: simd_normalize(vector(1))))
                    let vertsB = (0..<Int(b.vCount)).map { xf.apply(P3Rows(rows.verts, from: b.vStart)[$0]) }
                    var face = -Float.infinity, edge = -Float.infinity
                    for normal in normals(a) { face = max(face, gap(normal, vertsA, vertsB)) }
                    for normal in normals(b) { face = max(face, gap(rotate(xf.q, normal), vertsB, vertsA)) }
                    for da in edges(a, vertsA) {
                        for db in edges(b, vertsB) {
                            let axis = simd_normalize(cross3(da, db))
                            edge = max(edge, gap(axis, vertsA, vertsB), gap(axis, vertsB, vertsA))
                        }
                    }
                    let limit = min(p3SpeculativeDistance, max(face, 1.05 * face) + 0.1 * p3LinearSlop)
                    if min(abs(edge - limit), abs(face - p3SpeculativeDistance)) < 1e-4 { continue }
                    var cache = P3SatCache()
                    let manifold = P3Collide.polys(a, b, rows, xf, &scratch, &cache)
                    let byEdge = face < p3SpeculativeDistance && edge > limit
                    XCTAssertEqual(cache.feature >> 28 == 3, byEdge)
                    if !byEdge {
                        faces += 1
                    } else if edge > p3SpeculativeDistance {
                        XCTAssertEqual(manifold.count, 0)
                        apart += 1
                    } else {
                        XCTAssertEqual(manifold.p0.separation, edge, accuracy: 1e-4)
                        touching += 1
                    }
                }
            }
        }
        XCTAssertGreaterThan(touching, 50)
        XCTAssertGreaterThan(apart, 5)
        XCTAssertGreaterThan(faces, 50)
    }
}
