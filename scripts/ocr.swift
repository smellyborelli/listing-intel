// Native text extraction and OCR for saved records.
//
// Usage: listing-intel-ocr --output OUT.txt INPUT
//
// A PDF page with more than 20 non-whitespace characters keeps its embedded
// text. A scanned page is rendered at 2x and passed to Vision. An image is one
// page. The helper writes one page at a time, so memory stays bounded.

import AppKit
import Foundation
import PDFKit
import Vision

let nonWhitespace = CharacterSet.whitespacesAndNewlines

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func usage() -> Never {
    fail("usage: listing-intel-ocr --output OUT.txt INPUT")
}

/// Count the characters that are not whitespace.
func significantCount(_ text: String) -> Int {
    text.unicodeScalars.reduce(0) { count, scalar in
        nonWhitespace.contains(scalar) ? count : count + 1
    }
}

/// OCR one CGImage with the accurate Vision model.
func recognize(_ image: CGImage) throws -> String {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    request.recognitionLanguages = ["en-US"]

    let handler = VNImageRequestHandler(cgImage: image, options: [:])
    try handler.perform([request])

    let observations = request.results ?? []
    let ordered = observations.sorted { left, right in
        let leftY = left.boundingBox.midY
        let rightY = right.boundingBox.midY
        if abs(leftY - rightY) > 0.01 {
            return leftY > rightY
        }
        return left.boundingBox.minX < right.boundingBox.minX
    }

    return ordered
        .compactMap { $0.topCandidates(1).first?.string }
        .joined(separator: "\n")
}

/// Render one PDF page at 2x and OCR it.
func recognize(page: PDFPage) throws -> String {
    let bounds = page.bounds(for: .mediaBox)
    let target = CGSize(width: bounds.width * 2, height: bounds.height * 2)
    guard target.width > 0, target.height > 0 else {
        return ""
    }

    let thumbnail = page.thumbnail(of: target, for: .mediaBox)
    var rect = NSRect(origin: .zero, size: thumbnail.size)
    guard let image = thumbnail.cgImage(forProposedRect: &rect, context: nil, hints: nil)
    else {
        throw NSError(
            domain: "listing-intel-ocr", code: 1,
            userInfo: [NSLocalizedDescriptionKey: "could not render the PDF page"])
    }
    return try recognize(image)
}

/// OCR one image file.
func recognize(imageAt url: URL) throws -> String {
    guard let image = NSImage(contentsOf: url) else {
        throw NSError(
            domain: "listing-intel-ocr", code: 2,
            userInfo: [NSLocalizedDescriptionKey: "could not read the image"])
    }
    var rect = NSRect(origin: .zero, size: image.size)
    guard let cgImage = image.cgImage(forProposedRect: &rect, context: nil, hints: nil)
    else {
        throw NSError(
            domain: "listing-intel-ocr", code: 3,
            userInfo: [NSLocalizedDescriptionKey: "could not decode the image"])
    }
    return try recognize(cgImage)
}

/// Write one page block and keep a newline between pages.
func writePage(_ handle: FileHandle, number: Int, text: String) {
    var block = "--- page \(number) ---\n"
    block += text
    if !text.hasSuffix("\n") {
        block += "\n"
    }
    handle.write(Data(block.utf8))
}

// MARK: - Arguments

let arguments = Array(CommandLine.arguments.dropFirst())
var outputPath: String?
var inputPath: String?
var index = 0

while index < arguments.count {
    let argument = arguments[index]
    switch argument {
    case "--output":
        index += 1
        guard index < arguments.count else { usage() }
        outputPath = arguments[index]
    case "--version":
        print("listing-intel-ocr 0.4.0")
        exit(0)
    default:
        guard inputPath == nil else {
            fail("unexpected argument: \(argument)")
        }
        inputPath = argument
    }
    index += 1
}

guard let outputPath, let inputPath else { usage() }

let inputURL = URL(fileURLWithPath: inputPath)
let outputURL = URL(fileURLWithPath: outputPath)
let extensionName = inputURL.pathExtension.lowercased()

if !FileManager.default.fileExists(atPath: inputURL.path) {
    fail("no such file: \(inputPath)")
}

FileManager.default.createFile(atPath: outputURL.path, contents: nil)
guard let output = FileHandle(forWritingAtPath: outputURL.path) else {
    fail("could not open the output file: \(outputPath)")
}
defer {
    try? output.close()
}

do {
    if extensionName == "pdf" {
        guard let document = PDFDocument(url: inputURL) else {
            fail("could not read the PDF: \(inputPath)")
        }
        for pageIndex in 0..<document.pageCount {
            try autoreleasepool {
                guard let page = document.page(at: pageIndex) else {
                    return
                }
                let embedded = page.string ?? ""
                let text: String
                if significantCount(embedded) > 20 {
                    text = embedded
                } else {
                    text = try recognize(page: page)
                }
                writePage(output, number: pageIndex + 1, text: text)
            }
        }
    } else {
        let imageExtensions: Set<String> = [
            "jpg", "jpeg", "png", "tif", "tiff", "heic",
        ]
        guard imageExtensions.contains(extensionName) else {
            fail("unsupported file type: \(extensionName)")
        }
        let text = try autoreleasepool { try recognize(imageAt: inputURL) }
        writePage(output, number: 1, text: text)
    }
} catch {
    fail("text extraction failed: \(error.localizedDescription)")
}

exit(0)
