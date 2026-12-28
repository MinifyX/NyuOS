// SPDX-License-Identifier: GPL-2.0-or-later
// Holt die Umrisse einer Schrift über macOS und schreibt sie in unser einfaches Format.
// Aufruf: swift umrisse.swift Schrift.woff2 Strichstärke Ziel.schrift
//
// Alles little-endian. Kopf: "NYSF", Einheiten je Geviert, Oberlänge, Unterlänge (positiv),
// Zahl der Zeichen (je u16). Dann je Zeichen: Unicode u32, Breite u16, 0 u16, Anfang u32.
// Zeichen sind Folgen von Befehlen: 0 Ende, 1 neuer Umriss (x y), 2 Linie (x y),
// 3 quadratische Kurve (2 Punkte), 4 kubische Kurve (3 Punkte). Koordinaten i16, y nach oben.
import CoreText
import Foundation

let arguments = CommandLine.arguments
let data = try! Data(contentsOf: URL(fileURLWithPath: arguments[1]))
let descriptor = (CTFontManagerCreateFontDescriptorsFromData(data as CFData) as! [CTFontDescriptor])[0]
let weight = 0x77676874 // "wght"
let varied = CTFontDescriptorCreateCopyWithAttributes(
    descriptor, [kCTFontVariationAttribute: [weight: Double(arguments[2])!]] as CFDictionary)
let probe = CTFontCreateWithFontDescriptor(varied, 1000, nil)
let units = CTFontGetUnitsPerEm(probe)
let font = CTFontCreateWithFontDescriptor(varied, CGFloat(units), nil)

func bytes<T: FixedWidthInteger>(_ value: T) -> [UInt8] { withUnsafeBytes(of: value.littleEndian, Array.init) }
func round(_ value: CGFloat) -> [UInt8] { bytes(Int16(value.rounded())) }

var table: [UInt8] = [], shapes: [UInt8] = [], count = 0
for code in [0x20...0x7e, 0xa0...0x24f, 0x370...0x3ff, 0x400...0x45f, 0x2000...0x22ff, 0x2500...0x25ff, 0xfffd...0xfffd].joined() {
    var unit = [UniChar(code)], glyph = [CGGlyph(0)]
    guard CTFontGetGlyphsForCharacters(font, &unit, &glyph, 1), glyph[0] != 0 else { continue }
    let advance = CTFontGetAdvancesForGlyphs(font, .horizontal, glyph, nil, 1)
    table += bytes(UInt32(code)) + bytes(UInt16(advance.rounded())) + bytes(UInt16(0)) + bytes(UInt32(shapes.count))
    CTFontCreatePathForGlyph(font, glyph[0], nil)?.applyWithBlock { element in
        let points = element.pointee.points
        let (command, used): (UInt8, Int) = switch element.pointee.type {
        case .moveToPoint: (1, 1)
        case .addLineToPoint: (2, 1)
        case .addQuadCurveToPoint: (3, 2)
        case .addCurveToPoint: (4, 3)
        default: (0, 0)
        }
        if command != 0 {
            shapes.append(command)
            for i in 0..<used { shapes += round(points[i].x) + round(points[i].y) }
        }
    }
    shapes.append(0)
    count += 1
}
let head = Array("NYSF".utf8) + bytes(UInt16(units)) + bytes(UInt16(CTFontGetAscent(font).rounded()))
    + bytes(UInt16(CTFontGetDescent(font).rounded())) + bytes(UInt16(count))
try! Data(head + table + shapes).write(to: URL(fileURLWithPath: arguments[3]))
print("\(CTFontCopyFullName(font)) \(arguments[2]): \(count) Zeichen, \(head.count + table.count + shapes.count) Bytes, Geviert \(units)")
