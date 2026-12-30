import AppKit

_ = NSApplication.shared
let shaper = KitShaper()
let lines = KitLines(shaper)
lines.writeLines()
lines.writeNarrow()
lines.writeWords()
try shaper.write(to: URL(fileURLWithPath: CommandLine.arguments[1]).appendingPathComponent("lines.jsonl"))
print("rows \(shaper.rows.count)")
