import Foundation
import LoomCompiler
import LoomCore
import LoomGame
import LoomTiledImport
import XCTest

final class TiledObjectTests: XCTestCase {
    func testTileObjectsFollowTheObjectAlignmentOfTheirTileset() throws {
        let box = #""x":100,"y":200,"width":16,"height":32"#
        let map = """
        {"width":1,"height":1,"tilewidth":16,"tileheight":16,"tilesets":[
          {"firstgid":1,"tilecount":4,"columns":4},
          {"firstgid":5,"tilecount":4,"columns":4,"objectalignment":"topleft"},
          {"firstgid":9,"tilecount":4,"columns":4,"objectalignment":"center"},
          {"firstgid":13,"tilecount":4,"columns":4,"objectalignment":"bottomright"},
          {"firstgid":17,"tilecount":4,"columns":4,"objectalignment":"unspecified"}
        ],"layers":[{"type":"objectgroup","offsetx":1,"objects":[
          {"id":1,"gid":4,\(box)},
          {"id":2,"gid":5,\(box)},
          {"id":3,"gid":\(12 | LoomTilemap.flipHorizontal),\(box)},
          {"id":4,"gid":13,\(box)},
          {"id":5,"gid":17,\(box)},
          {"id":6,\(box)}
        ]}]}
        """
        let objects = try LoomTiled.parse(map).objects
        XCTAssertEqual(objects.map(\.x), [101, 101, 93, 85, 101, 101])
        XCTAssertEqual(objects.map(\.y), [168, 200, 184, 168, 168, 200])

        let external = #"{"tilewidth":16,"tileheight":16,"tilecount":4,"columns":4,"objectalignment":"top"}"#
        let reference = #"{"width":1,"height":1,"tilewidth":16,"tileheight":16,"tilesets":[{"firstgid":1,"source":"props.tsj"}],"layers":[{"type":"objectgroup","objects":[{"id":1,"gid":2,\#(box)}]}]}"#
        let object = try XCTUnwrap(LoomTiled.parse(reference, mapPath: "level.tmj", externalTilesets: ["props.tsj": Data(external.utf8)]).objects.first)
        XCTAssertEqual(object.x, 92)
        XCTAssertEqual(object.y, 200)
    }

    func testCompilerRejectsATileWithMoreShapesThanTheRuntimeKeeps() throws {
        func shapes(_ count: Int) throws -> Int? {
            let objects = (0..<count).map { #"{"x":\#($0),"y":0,"width":1,"height":16}"# }.joined(separator: ",")
            let quotes = String(repeating: "\"", count: 3)
            let source = #"""
            tilemap level(tiled: \#(quotes){"width":1,"height":1,"tilewidth":16,"tileheight":16,"tilesets":[
              {"firstgid":1,"tilecount":4,"columns":4,"tiles":[{"id":2,"objectgroup":{"objects":[\#(objects)]}}]}
            ],"layers":[{"type":"tilelayer","data":[3]}]}\#(quotes))
            Tilemap("level")
            """#
            let document = try LoomCompiler.compile(source)
            let prop = try XCTUnwrap(document.nodes.flatMap(\.props).first { $0.key == .game })
            guard case let .constant(.record(game)) = prop.value else { return nil }
            return LoomGameValues.tilemap(game["map"])?.map.tilesets.first?.tiles[2]?.shapes.count
        }
        XCTAssertEqual(try shapes(8), 8)
        XCTAssertThrowsError(try shapes(9)) { error in
            XCTAssertTrue("\(error)".contains("tile 2 has 9 collision shapes, limit 8"), "\(error)")
        }
    }

    func testColourPropertiesUseTheChannelOrderOfLoomColours() throws {
        let map = #"""
        {"width":1,"height":1,"tilewidth":16,"tileheight":16,"layers":[{"type":"objectgroup","objects":[{"id":1,"x":0,"y":0,"properties":[
          {"name":"opaque","type":"color","value":"#ff00ff00"},
          {"name":"half","type":"color","value":"#80112233"},
          {"name":"short","type":"color","value":"#112233"},
          {"name":"unset","type":"color","value":""},
          {"name":"code","type":"string","value":"#ff00ff00"}
        ]}]}]}
        """#
        let properties = try XCTUnwrap(LoomTiled.parse(map).objects.first).properties
        XCTAssertEqual(properties, ["opaque": "#00ff00ff", "half": "#11223380", "short": "#112233", "unset": "", "code": "#ff00ff00"])
    }
}
