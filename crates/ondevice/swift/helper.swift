// Ovra's bridge to what macOS 26 does on the Mac itself: SpeechAnalyzer
// for dictation and Foundation Models for small text jobs. The Rust side
// (`src/lib.rs`) runs it and reads one JSON object per line from it:
//
//   helper can      -> {"dictation":true,"model":true}
//   helper name     <- {"instructions":"...","prompt":"...","kinds":[...]}
//                   -> {"name":"...","kind":"..."} or {"error":"..."}
//                      (guided generation: the kind is always one of kinds)
//   helper listen   -> {"listening":true}, then {"heard":"..."} as words
//                      come; a line or the end of stdin stops it, and
//                      {"done":true} or {"error":"..."} ends it.
//
// Built by `build.rs` with `swiftc` for macOS 26; on an older macOS it does
// not start, and Ovra treats that as "cannot".

import AVFoundation
import AppKit
import Carbon
import Foundation
import Speech

#if canImport(FoundationModels)
import FoundationModels
#endif

func say(_ object: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: object),
        let line = String(data: data, encoding: .utf8)
    else { return }
    print(line)
    fflush(stdout)
}

@main
struct Helper {
    static func main() async {
        switch CommandLine.arguments.dropFirst().first {
        case "can":
            say(["dictation": await dictationReady(), "model": modelReady()])
        case "name":
            await name()
        case "listen":
            await listen()
        default:
            say(["error": "usage: helper can | name | listen"])
            exit(2)
        }
        exit(0)
    }
}

// MARK: The model

func modelReady() -> Bool {
    #if canImport(FoundationModels)
    if case .available = SystemLanguageModel.default.availability {
        return true
    }
    #endif
    return false
}

func name() async {
    let input = FileHandle.standardInput.readDataToEndOfFile()
    guard let job = (try? JSONSerialization.jsonObject(with: input)) as? [String: Any],
        let instructions = job["instructions"] as? String,
        let prompt = job["prompt"] as? String,
        let kinds = job["kinds"] as? [String], !kinds.isEmpty
    else {
        say(["error": "no kinds"])
        return
    }
    #if canImport(FoundationModels)
    guard modelReady() else {
        say(["error": "this Mac's model is not ready"])
        return
    }
    do {
        let task = DynamicGenerationSchema(
            name: "Task",
            properties: [
                DynamicGenerationSchema.Property(
                    name: "name",
                    description: "Two to six words that say the task's goal",
                    schema: DynamicGenerationSchema(type: String.self, guides: [])
                ),
                DynamicGenerationSchema.Property(
                    name: "kind",
                    description: "The kind of work it is",
                    schema: DynamicGenerationSchema(type: String.self, guides: [.anyOf(kinds)])
                ),
            ]
        )
        let schema = try GenerationSchema(root: task, dependencies: [])
        let session = LanguageModelSession(instructions: instructions)
        let response = try await session.respond(to: prompt, schema: schema)
        let named = try response.content.value(String.self, forProperty: "name")
        let kind = try response.content.value(String.self, forProperty: "kind")
        say(["name": named, "kind": kind])
    } catch {
        say(["error": "\(error)"])
    }
    #else
    say(["error": "this build has no on-device model"])
    #endif
}

// MARK: Dictation

/// The language of the keyboard in use: the one the person writes in now.
func inputLocale() -> Locale {
    if let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
        let raw = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages)
    {
        let languages = Unmanaged<CFArray>.fromOpaque(raw).takeUnretainedValue() as? [String]
        if let first = languages?.first {
            return Locale(identifier: first)
        }
    }
    return Locale.current
}

/// A transcriber for `locale`: the newer one where it can, the one system
/// dictation uses for the rest of the languages.
struct Transcriber {
    let module: any SpeechModule
    /// Each result's text and whether it is final.
    let results: AsyncThrowingStream<(String, Bool), Error>
}

func transcriber(for wanted: Locale) async -> Transcriber? {
    if SpeechTranscriber.isAvailable,
        let locale = await SpeechTranscriber.supportedLocale(equivalentTo: wanted)
    {
        let module = SpeechTranscriber(
            locale: locale,
            transcriptionOptions: [],
            reportingOptions: [.volatileResults],
            attributeOptions: []
        )
        let results = AsyncThrowingStream<(String, Bool), Error> { out in
            Task {
                do {
                    for try await result in module.results {
                        out.yield((String(result.text.characters), result.isFinal))
                    }
                    out.finish()
                } catch {
                    out.finish(throwing: error)
                }
            }
        }
        return Transcriber(module: module, results: results)
    }
    if let locale = await DictationTranscriber.supportedLocale(equivalentTo: wanted) {
        let module = DictationTranscriber(
            locale: locale,
            contentHints: [],
            transcriptionOptions: [.punctuation],
            reportingOptions: [.volatileResults],
            attributeOptions: []
        )
        let results = AsyncThrowingStream<(String, Bool), Error> { out in
            Task {
                do {
                    for try await result in module.results {
                        out.yield((String(result.text.characters), result.isFinal))
                    }
                    out.finish()
                } catch {
                    out.finish(throwing: error)
                }
            }
        }
        return Transcriber(module: module, results: results)
    }
    return nil
}

func dictationReady() async -> Bool {
    await transcriber(for: inputLocale()) != nil
}

/// `buffer` in `format`; `nil` when it cannot be converted.
func converted(
    _ buffer: AVAudioPCMBuffer, by converter: AVAudioConverter?, to format: AVAudioFormat
) -> AVAudioPCMBuffer? {
    guard let converter else { return buffer }
    let ratio = format.sampleRate / buffer.format.sampleRate
    let capacity = AVAudioFrameCount(Double(buffer.frameLength) * ratio) + 1
    guard let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: capacity) else {
        return nil
    }
    var given = false
    var problem: NSError?
    let status = converter.convert(to: out, error: &problem) { _, inputStatus in
        if given {
            inputStatus.pointee = .noDataNow
            return nil
        }
        given = true
        inputStatus.pointee = .haveData
        return buffer
    }
    return status == .error ? nil : out
}

func listen() async {
    guard await AVCaptureDevice.requestAccess(for: .audio) else {
        // One press less for the person: the switch is right there.
        if let pane = URL(
            string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        {
            NSWorkspace.shared.open(pane)
        }
        say(["error": "Ovra may not use the microphone. Turn Ovra on in the Microphone list that opened, then try again."])
        return
    }
    let wanted = inputLocale()
    guard let transcriber = await transcriber(for: wanted) else {
        say(["error": "This Mac cannot take dictation in \(wanted.identifier)."])
        return
    }
    do {
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [
            transcriber.module
        ]) {
            try await request.downloadAndInstall()
        }
        guard
            let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [
                transcriber.module
            ])
        else {
            say(["error": "This Mac has no speech model for \(wanted.identifier)."])
            return
        }
        let engine = AVAudioEngine()
        let input = engine.inputNode
        let inputFormat = input.outputFormat(forBus: 0)
        let converter = inputFormat == format ? nil : AVAudioConverter(from: inputFormat, to: format)
        let (sequence, builder) = AsyncStream.makeStream(of: AnalyzerInput.self)
        input.installTap(onBus: 0, bufferSize: 4096, format: inputFormat) { buffer, _ in
            if let ready = converted(buffer, by: converter, to: format) {
                builder.yield(AnalyzerInput(buffer: ready))
            }
        }
        let analyzer = SpeechAnalyzer(modules: [transcriber.module])
        try await analyzer.start(inputSequence: sequence)
        engine.prepare()
        try engine.start()
        say(["listening": true])

        let reading = Task { () -> String? in
            var settled = ""
            do {
                for try await (text, final) in transcriber.results {
                    let joined = join(settled, text)
                    if final {
                        settled = joined
                    }
                    say(["heard": joined])
                }
                return nil
            } catch {
                return "\(error)"
            }
        }
        // A line, or the end of stdin when Ovra lets go, stops it.
        let stop = AsyncStream<Void> { out in
            Thread.detachNewThread {
                _ = readLine()
                out.yield()
                out.finish()
            }
        }
        for await _ in stop { break }
        engine.stop()
        input.removeTap(onBus: 0)
        builder.finish()
        try await analyzer.finalizeAndFinishThroughEndOfInput()
        if let problem = await reading.value {
            say(["error": problem])
        } else {
            say(["done": true])
        }
    } catch {
        say(["error": "\(error)"])
    }
}

/// `next` after `settled`, with one space between them.
func join(_ settled: String, _ next: String) -> String {
    if settled.isEmpty { return next.trimmingCharacters(in: .whitespaces) }
    if settled.hasSuffix(" ") || next.hasPrefix(" ") { return settled + next }
    return settled + " " + next
}
