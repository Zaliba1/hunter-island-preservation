// SPDX-License-Identifier: MPL-2.0
import Foundation
import CryptoKit
import Darwin

enum PreviewError: LocalizedError {
    case invalid(String)
    var errorDescription: String? { if case let .invalid(message) = self { return message }; return nil }
}
func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw PreviewError.invalid(message) }
}
// Seatbelt compares physical vnode paths. Foundation may keep /var instead
// of /private/var, especially when resolving a not-yet-created directory.
func physicalURL(_ url: URL) throws -> URL {
    guard let path = realpath(url.path, nil) else { throw PreviewError.invalid("Cannot resolve the local data path.") }
    defer { free(path) }
    return URL(fileURLWithPath: String(cString: path), isDirectory: true)
}
func runTool(_ executable: String, _ arguments: [String], limit: Int = 2 << 20,
             directory: URL? = nil, consume: ((Data) throws -> Void)? = nil) throws -> Data {
    let process = Process(), pipe = Pipe()
    let errorURL = FileManager.default.temporaryDirectory.appendingPathComponent("hunter-tool-" + UUID().uuidString)
    FileManager.default.createFile(atPath: errorURL.path, contents: Data())
    let errors = try FileHandle(forWritingTo: errorURL)
    defer { try? errors.close(); try? FileManager.default.removeItem(at: errorURL) }
    process.executableURL = URL(fileURLWithPath: executable); process.arguments = arguments
    if let directory = directory { process.currentDirectoryURL = directory }
    process.standardOutput = pipe; process.standardError = errors
    try process.run()
    let timer = DispatchSource.makeTimerSource(queue: .global())
    timer.schedule(deadline: .now() + 30)
    timer.setEventHandler { if process.isRunning { kill(process.processIdentifier, SIGKILL) } }
    timer.resume()
    defer { timer.cancel() }
    var data = Data(), received = 0
    do {
        while let part = try pipe.fileHandleForReading.read(upToCount: 65536), !part.isEmpty {
            received += part.count
            if received > limit {
                if process.isRunning { kill(process.processIdentifier, SIGKILL) }
                throw PreviewError.invalid("A tool exceeded its output limit.")
            }
            if let consume = consume { try consume(part) } else { data.append(part) }
        }
    } catch { if process.isRunning { kill(process.processIdentifier, SIGKILL) }; process.waitUntilExit(); throw error }
    process.waitUntilExit()
    if process.terminationStatus != 0 {
        let reader = try FileHandle(forReadingFrom: errorURL); defer { try? reader.close() }
        let detail = String(data: try reader.read(upToCount: 8192) ?? Data(), encoding: .utf8) ?? ""
        throw PreviewError.invalid("A required tool failed: \(URL(fileURLWithPath: executable).lastPathComponent) (status \(process.terminationStatus)). \(detail)")
    }
    return data
}

private func attributeLength(_ name: String, at url: URL) throws -> Int? {
    try url.withUnsafeFileSystemRepresentation { path in
        guard let path = path else { throw PreviewError.invalid("Invalid app bundle path.") }
        let size = name.withCString { getxattr(path, $0, nil, 0, 0, XATTR_NOFOLLOW) }
        if size >= 0 { return size }
        let code = errno
        if code == ENOATTR { return nil }
        throw POSIXError(POSIXErrorCode(rawValue: code) ?? .EIO)
    }
}

func verifyInstalledBundle(_ app: URL) throws {
    let codesign = "/usr/bin/codesign"
    do {
        _ = try runTool(codesign, ["--verify", "--deep", "--strict", app.path])
    } catch PreviewError.invalid(let message) {
        let strictFailure = PreviewError.invalid(message)
        let finderInfo = "com.apple.FinderInfo", resourceFork = "com.apple.ResourceFork"
        guard message.contains("resource fork, Finder information, or similar detritus not allowed"),
              try attributeLength(finderInfo, at: app) == 32,
              try attributeLength(resourceFork, at: app) == nil else {
            throw strictFailure
        }

        // Finder can add a 32-byte record to the outer directory. Recheck the
        // bundle without codesign's sideband rule only when this is the sole
        // such attribute. Keep signature, sealed-resource and symlink checks.
        var complete = true
        guard let entries = FileManager.default.enumerator(
            at: app, includingPropertiesForKeys: nil,
            options: [], errorHandler: { _, _ in complete = false; return false }
        ) else { throw strictFailure }
        for case let item as URL in entries {
            if try attributeLength(finderInfo, at: item) != nil || attributeLength(resourceFork, at: item) != nil {
                throw strictFailure
            }
        }
        guard complete else { throw strictFailure }
        _ = try runTool(codesign, ["--verify", "--deep", "--strict=symlinks", app.path])
    }
}

func digest(_ url: URL) throws -> String {
    let handle = try FileHandle(forReadingFrom: url); defer { try? handle.close() }
    var hash = SHA256()
    while let data = try handle.read(upToCount: 1 << 20), !data.isEmpty { hash.update(data: data) }
    return hash.finalize().map { String(format: "%02x", $0) }.joined()
}
func safeArchiveName(_ name: String) -> Bool {
    let trimmed = name.hasSuffix("/") ? String(name.dropLast()) : name
    return !trimmed.isEmpty && !trimmed.hasPrefix("/") && !trimmed.contains("\\")
        && !trimmed.contains(":") && !trimmed.contains("\0")
        && trimmed.split(separator: "/", omittingEmptySubsequences: false).allSatisfy { !$0.isEmpty && $0 != "." && $0 != ".." }
}
struct ZIPEntry { let name: String; let size: Int }
// Check every backup member with one unzip process. Hash the output in central
// directory order, including empty members and boundaries inside a pipe read.
private func verifySavePayload(_ archive: StaticZIP, hashes: [String: String], limit: Int) throws {
    var index = 0, offset = 0, sha = SHA256()
    func accept(_ chunk: Data) throws {
        var start = chunk.startIndex
        while index < archive.entries.count {
            let entry = archive.entries[index]
            if offset == entry.size {
                let hex = sha.finalize().map { String(format: "%02x", $0) }.joined()
                try require(hashes[entry.name] == hex, "Save data does not match the archive manifest.")
                index += 1
                offset = 0
                sha = SHA256()
                continue
            }
            if start == chunk.endIndex { break }
            let count = min(entry.size - offset, chunk.endIndex - start)
            sha.update(data: chunk[start..<(start + count)])
            offset += count
            start += count
        }
        try require(start == chunk.endIndex, "Unexpected bytes in the save archive.")
    }
    _ = try runTool("/usr/bin/unzip", ["-p", archive.url.path], limit: limit, consume: accept)
    try accept(Data())
    try require(index == archive.entries.count, "Truncated save archive.")
}

struct StaticZIP {
    let url: URL
    let entries: [ZIPEntry]
    init(_ url: URL) throws {
        let bytes = try Data(contentsOf: url, options: .mappedIfSafe)
        try require(bytes.count >= 22 && bytes.count <= 2 << 30, "Archive size is invalid.")
        func u16(_ p: Int) -> Int { Int(bytes[p]) | Int(bytes[p+1]) << 8 }
        func u32(_ p: Int) -> Int { u16(p) | u16(p+2) << 16 }
        let lower = max(0, bytes.count - 65557)
        guard let end = stride(from: bytes.count-22, through: lower, by: -1).first(where: {
            u32($0) == 0x06054b50 && $0 + 22 + u16($0+20) == bytes.count
        }) else { throw PreviewError.invalid("ZIP central directory was not found.") }
        let count = u16(end+10), length = u32(end+12), offset = u32(end+16)
        try require(u16(end+4) == 0 && u16(end+6) == 0 && u16(end+8) == count
                    && count > 0 && count <= 50000 && offset + length == end, "Unsupported ZIP directory.")
        var position = offset, total = 0, names = Set<String>(), result = [ZIPEntry]()
        for _ in 0..<count {
            try require(position >= 0 && position + 46 <= end, "Truncated ZIP record.")
            try require(u32(position) == 0x02014b50, "Invalid ZIP record.")
            let flags = u16(position+8), method = u16(position+10), size = u32(position+24)
            let n = u16(position+28), extra = u16(position+30), comment = u16(position+32)
            let next = position + 46 + n + extra + comment
            try require(next <= end && flags & 1 == 0 && (method == 0 || method == 8), "Encrypted or unsupported ZIP member.")
            guard let name = String(data: bytes.subdata(in: position+46..<position+46+n), encoding: .utf8) else {
                throw PreviewError.invalid("ZIP member names must use UTF-8.")
            }
            let mode = u32(position+38) >> 16
            try require(safeArchiveName(name) && names.insert(name.lowercased()).inserted
                        && mode & 0o170000 != 0o120000, "Unsafe, linked or duplicate ZIP member.")
            // unzip treats member names as patterns, so disallow pattern syntax.
            try require(!name.contains(where: { "*?[]".contains($0) }), "ZIP wildcard member names are unsupported.")
            let local = u32(position+42)
            try require(local + 30 <= offset && u32(local) == 0x04034b50, "Invalid local ZIP header.")
            let localName = u16(local+26), localExtra = u16(local+28)
            try require(local + 30 + localName + localExtra + u32(position+20) <= offset
                        && localName == n && bytes.subdata(in: local+30..<local+30+localName) == bytes.subdata(in: position+46..<position+46+n)
                        && u16(local+6) == flags && u16(local+8) == method, "Inconsistent ZIP headers.")
            total += size
            try require(size <= 512 << 20 && total <= 3 << 30, "Uncompressed archive exceeds the import limit.")
            result.append(ZIPEntry(name: name, size: size)); position = next
        }
        try require(position == end, "ZIP directory length mismatch.")
        self.url = url; self.entries = result
    }
    func read(_ entry: ZIPEntry, limit: Int) throws -> Data {
        try require(entry.size <= limit, "Archive member exceeds its size limit.")
        let data = try runTool("/usr/bin/unzip", ["-p", url.path, entry.name], limit: limit)
        try require(data.count == entry.size, "Archive member size or checksum is invalid.")
        return data
    }
}
func validateMachO(_ bytes: Data, depth: Int = 0) throws -> Bool {
    try require(depth < 3 && bytes.count >= 28, "Invalid Mach-O executable.")
    func le(_ p: Int) -> Int { (0..<4).reduce(0) { $0 | Int(bytes[p+$1]) << (8*$1) } }
    func be(_ p: Int) -> Int { (0..<4).reduce(0) { $0 << 8 | Int(bytes[p+$1]) } }
    if be(0) == 0xcafebabe {
        let count = be(4)
        try require(count > 0 && count <= 16 && 8 + count*20 <= bytes.count, "Invalid fat executable.")
        var arm = false
        for i in 0..<count {
            let p = 8 + i*20, offset = be(p+8), size = be(p+12)
            try require(offset >= 8 + count*20 && size >= 28 && offset + size <= bytes.count, "Invalid executable slice.")
            arm = try validateMachO(bytes.subdata(in: offset..<offset+size), depth: depth+1) || arm
        }
        return arm
    }
    try require(le(0) == 0xfeedface || le(0) == 0xfeedfacf, "Unsupported executable format.")
    let start = le(0) == 0xfeedfacf ? 32 : 28, count = le(16), end = start + le(20)
    try require(count <= 10000 && end <= bytes.count, "Truncated executable commands.")
    var p = start
    for _ in 0..<count {
        try require(p + 8 <= end, "Invalid executable command.")
        let command = le(p), size = le(p+4)
        try require(size >= 8 && p + size <= end, "Invalid executable command length.")
        if command == 0x21 || command == 0x2c {
            try require(size >= 20 && le(p+16) == 0, "The IPA executable is encrypted; provide your already decrypted copy.")
        }
        p += size
    }
    try require(p == end, "Executable command size mismatch.")
    return le(0) == 0xfeedface && le(4) == 12
}
struct GameInfo { let hash: String; let version: String }
func inspectIPA(_ url: URL) throws -> GameInfo {
    let archive = try StaticZIP(url)
    let infos = archive.entries.filter {
        let p = $0.name.split(separator: "/")
        return p.count == 3 && p[0] == "Payload" && p[1].hasSuffix(".app") && p[2] == "Info.plist"
    }
    try require(infos.count == 1, "Expected one iOS application in the IPA.")
    let raw = try archive.read(infos[0], limit: 1 << 20)
    guard let metadata = try PropertyListSerialization.propertyList(from: raw, format: nil) as? [String: Any],
          let executable = metadata["CFBundleExecutable"] as? String,
          let version = (metadata["CFBundleShortVersionString"] ?? metadata["CFBundleVersion"]) as? String else {
        throw PreviewError.invalid("Required app metadata is missing.")
    }
    try require(metadata["CFBundleIdentifier"] as? String == "pockettrend.hunterisland", "This is not Hunter Island.")
    try require(version == "2.02", "This Mac preview supports Hunter Island 2.02 only.")
    try require(!executable.isEmpty && executable != "." && executable != ".." && !executable.contains("/") && !executable.contains("\\"), "Unsafe executable name.")
    let member = String(infos[0].name.dropLast("Info.plist".count)) + executable
    guard let binary = archive.entries.first(where: { $0.name == member }) else { throw PreviewError.invalid("App executable is missing.") }
    try require(try validateMachO(archive.read(binary, limit: 128 << 20)), "A 32-bit ARM executable is required.")
    _ = try runTool("/usr/bin/unzip", ["-tqq", url.path])
    return try GameInfo(hash: digest(url), version: version)
}

let languageChoices = [("en", "English"), ("de", "Deutsch"), ("fr", "Français"), ("es", "Español"), ("it", "Italiano"), ("ja", "日本語"), ("system", "System language")]
func gameLanguage(_ selection: String?) -> String {
    languageChoices.first(where: { $0.0 == selection })?.0 ?? "en"
}
let roguelikeFlag = "--hunter-roguelike"
let hardmodeFlag = "--hunter-hardmode-v6"
let extraArenaFlag = "--hunter-additional-arena-fights"
let modChoices = [
    ("--zalibas-expansion", "Zalibas Expansion"),
    (roguelikeFlag, "Roguelike (separate campaign, Hardmode V6)"),
    (hardmodeFlag, "Hardmode V6 for Hunter, story and arena battles"),
    ("--hunter-xp-share", "Exp. Share (up to 25% for reserves)"),
    (extraArenaFlag, "Additional Arena Fights (Hardmode V6)"),
    ("--hunter-no-arena-cooldown", "No 12-hour colosseum cooldown"),
    ("--hunter-rare-dragons", "Starter dragons at their four locations (5% per wild battle)"),
    ("--hunter-silver-exchange", "Exchange silver for gold (50:1)"),
    ("--hunter-test-save", "Create / use separate full test save"),
    ("--hunter-level1-save", "New game with all monsters at level 1, no bonus resources"),
    ("--hunter-triple99-save", "New game with 3 of each monster, level 99, rank S"),
    ("--hunter-gravestone-codes", "Gravestone codes in Orlen (Monsterpedia 1–360)")
]
func modSelected(_ flag: String, _ mods: [String: Bool]) -> Bool {
    mods[flag] ?? (flag == hardmodeFlag && mods["--hunter-hardmode-v2"] == true)
}
let collectionProfiles = [("--hunter-test-save", "pockettrend.hunterisland-test-v1"), ("--hunter-level1-save", "pockettrend.hunterisland-level1-v1"), ("--hunter-triple99-save", "pockettrend.hunterisland-triple99-v1")]
let roguelikeConflicts = Set(collectionProfiles.map { $0.0 } + ["--hunter-rare-dragons", "--hunter-silver-exchange", "--hunter-gravestone-codes"])
func selectedProfileDirectory(_ mods: [String: Bool]) throws -> String {
    let suffix = mods["--zalibas-expansion"] == true ? "-expansion" : ""
    if mods[roguelikeFlag] == true {
        try require(!roguelikeConflicts.contains { mods[$0] == true }, "Roguelike cannot be combined with resource or collection mods.")
        return "pockettrend.hunterisland-roguelike-v1" + suffix
    }
    let selected = collectionProfiles.filter { mods[$0.0] == true }
    try require(selected.count <= 1, "Choose only one testing collection.")
    return (selected.first?.1 ?? "pockettrend.hunterisland") + suffix
}
let outputFilters = ["bilinear", "fsr", "fsr-sharpened", "anime4k", "fsrcnnx"]
func gameArguments(language: String?, device: String, mods: [String: Bool], fullscreen: Bool = false, integerScaling: Bool = false, hdTextures: Bool = false, internal2x: Bool = false, filter: String = "bilinear", campaign: String? = nil) -> [String] {
    var args = ["--no-error-popup", "--experimental-gles2", "--legacy-string-unsigned-int", "--legacy-deferred-texture-deletes", "--landscape-left", "--device-family=" + (device == "ipad" ? "ipad" : "iphone")]
    if filter != "bilinear" && outputFilters.contains(filter) { args.append("--upscale=" + filter) }
    if mods[roguelikeFlag] != true, mods["--zalibas-expansion"] == true, let choice = campaign, ["copy", "new"].contains(choice) {
        args.append("--expansion-" + choice + "-campaign")
    }
    if fullscreen { args.append("--fullscreen") }
    if integerScaling { args.append("--integer-scaling") }
    if internal2x { args.append("--scale-hack=2") }
    if hdTextures { args.append("--hunter-hd-textures") }
    let code = gameLanguage(language)
    if code != "system" { args.append("--preferred-languages=" + code) }
    for (flag, _) in modChoices where modSelected(flag, mods) { args.append(flag) }
    return args
}

// A profile owns only its automatically named archives. Number new ones under
// the launcher's profile lock so clock changes cannot reorder them.
private struct ProfileBackup {
    let url: URL
    let number: UInt64
    let legacyDate: Date

    init?(_ file: URL) {
        let name = file.deletingPathExtension().lastPathComponent
        let prefix = "HunterIsland-"
        guard file.pathExtension == "zip", name.hasPrefix(prefix) else { return nil }
        let suffix = name.dropFirst(prefix.count)
        if suffix.hasPrefix("s") {
            guard let dash = suffix.firstIndex(of: "-"),
                  let n = UInt64(suffix[..<dash].dropFirst()), n > 0,
                  suffix[..<dash] == "s\(n)",
                  UUID(uuidString: String(suffix[suffix.index(after: dash)...])) != nil else { return nil }
            number = n
        } else {
            guard UUID(uuidString: String(suffix)) != nil else { return nil }
            number = 0
        }
        guard let attrs = try? file.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .creationDateKey]),
              attrs.isRegularFile == true, attrs.isSymbolicLink != true else { return nil }
        url = file
        legacyDate = number == 0 ? (attrs.creationDate ?? .distantPast) : .distantPast
    }

    static func older(_ a: Self, _ b: Self) -> Bool {
        if a.number != b.number { return a.number < b.number }
        if a.legacyDate != b.legacyDate { return a.legacyDate < b.legacyDate }
        return a.url.lastPathComponent < b.url.lastPathComponent
    }
}

final class MacStore {
    let root: URL, run: URL, settingsURL: URL
    var settings: [String: Any]
    init(root explicit: URL? = nil) throws {
        let candidate = explicit ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("HunterIslandPreservation", isDirectory: true)
        try FileManager.default.createDirectory(at: candidate, withIntermediateDirectories: true)
        root = try physicalURL(candidate)
        run = root.appendingPathComponent("profiles/default/run", isDirectory: true)
        settingsURL = root.appendingPathComponent("settings.json")
        try FileManager.default.createDirectory(at: run, withIntermediateDirectories: true)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: root.path)
        if FileManager.default.fileExists(atPath: settingsURL.path) {
            guard let value = try JSONSerialization.jsonObject(with: Data(contentsOf: settingsURL)) as? [String: Any] else { throw PreviewError.invalid("Invalid local settings.") }
            settings = value
        } else { settings = [:] }
    }
    func needsCampaignChoice() -> Bool {
        let parent = run.appendingPathComponent("touchHLE_sandbox")
        func hasSave(_ profile: String) -> Bool {
            let documents = parent.appendingPathComponent(profile + "/Documents")
            let slots = (try? FileManager.default.contentsOfDirectory(at: documents, includingPropertiesForKeys: nil)) ?? []
            return slots.contains { slot in
                guard slot.lastPathComponent.range(of: "^saves[0-9]+$", options: .regularExpression) != nil else { return false }
                return ((try? FileManager.default.contentsOfDirectory(atPath: slot.path)) ?? []).contains { $0.range(of: "^sv_[0-9]+$", options: .regularExpression) != nil }
            }
        }
        return settings["expansionOrigin"] == nil &&
            !FileManager.default.fileExists(atPath: parent.appendingPathComponent("pockettrend.hunterisland-expansion/.campaign-origin-v1").path) &&
            !hasSave("pockettrend.hunterisland-expansion") && hasSave("pockettrend.hunterisland")
    }
    func save() throws {
        try JSONSerialization.data(withJSONObject: settings, options: [.prettyPrinted, .sortedKeys]).write(to: settingsURL, options: .atomic)
    }
    func importIPA(_ selected: URL) throws {
        let games = root.appendingPathComponent("games", isDirectory: true)
        try FileManager.default.createDirectory(at: games, withIntermediateDirectories: true)
        let copy = games.appendingPathComponent(UUID().uuidString + ".importing")
        defer { try? FileManager.default.removeItem(at: copy) }
        let size = try selected.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? Int.max
        try require(size <= 2 << 30, "IPA exceeds the import limit.")
        try FileManager.default.copyItem(at: selected, to: copy)
        let info = try inspectIPA(copy), target = games.appendingPathComponent(info.hash + ".ipa")
        let fm = FileManager.default
        if fm.fileExists(atPath: target.path) {
            let attributes = try target.resourceValues(forKeys: [.isSymbolicLinkKey, .isRegularFileKey])
            try require(attributes.isSymbolicLink != true && attributes.isRegularFile == true, "Invalid existing import.")
            let previous = try digest(target)
            if previous != info.hash {
                let backup = games.appendingPathComponent(info.hash + ".ipa." + UUID().uuidString + ".damaged")
                try fm.copyItem(at: target, to: backup)
                try require(try digest(backup) == previous, "Cannot preserve the damaged import.")
                try require(Darwin.rename(copy.path, target.path) == 0, "Could not replace the damaged import.")
            }
        } else { try fm.moveItem(at: copy, to: target) }
        settings["gameHash"] = info.hash; settings["gameVersion"] = info.version
        try save()
    }
    func game() throws -> URL {
        guard let hash = settings["gameHash"] as? String, hash.count == 64, hash.allSatisfy({ $0.isHexDigit && !$0.isUppercase }) else {
            throw PreviewError.invalid("Import your Hunter Island IPA first.")
        }
        let url = root.appendingPathComponent("games/" + hash + ".ipa")
        try require(try digest(url) == hash, "The imported IPA was modified. Please import it again.")
        let profile = try selectedProfileDirectory(settings["mods"] as? [String: Bool] ?? [:])
        if profile == "pockettrend.hunterisland-test-v1" || profile == "pockettrend.hunterisland-test-v1-expansion" {
            let parent = run.appendingPathComponent("touchHLE_sandbox")
            let marker = parent.appendingPathComponent(profile + "/test-profile.json")
            if !FileManager.default.fileExists(atPath: marker.path) {
                let documents = parent.appendingPathComponent((profile.hasSuffix("-expansion") ? "pockettrend.hunterisland-expansion" : "pockettrend.hunterisland") + "/Documents")
                let files = FileManager.default.enumerator(at: documents, includingPropertiesForKeys: nil)
                var found = false
                while let file = files?.nextObject() as? URL {
                    if file.deletingLastPathComponent().lastPathComponent.range(of: "^saves[0-9]+$", options: .regularExpression) != nil && file.lastPathComponent.range(of: "^sv_[0-9]+$", options: .regularExpression) != nil { found = true; break }
                }
                try require(found || (profile.hasSuffix("-expansion") && settings["expansionOrigin"] as? String == "copy"), "Start and save a normal game first, then enable the separate test save.")
            }
        }
        return url
    }
    func lock() throws -> Int32 {
        let fd = open(root.appendingPathComponent("session.lock").path, O_CREAT | O_RDWR, mode_t(0o600))
        try require(fd >= 0, "Cannot open profile lock.")
        if flock(fd, LOCK_EX | LOCK_NB) != 0 { close(fd); throw PreviewError.invalid("This profile is already in use. Close the other launcher/game first.") }
        return fd
    }
    func backup() throws {
        let fm = FileManager.default
        let profile = try selectedProfileDirectory(settings["mods"] as? [String: Bool] ?? [:])
        let bundle = run.appendingPathComponent("touchHLE_sandbox/" + profile, isDirectory: true)
        guard fm.fileExists(atPath: bundle.path) else { return }
        try require(try bundle.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink == false, "Invalid profile folder.")
        let backups = root.appendingPathComponent("backups/" + profile, isDirectory: true)
        try fm.createDirectory(at: backups, withIntermediateDirectories: true)
        let staging = backups.appendingPathComponent(".partial-" + UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: staging, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: staging) }
        let keys: [URLResourceKey] = [.isSymbolicLinkKey, .isRegularFileKey, .isDirectoryKey, .fileSizeKey, .contentModificationDateKey]
        var failed = false
        guard let items = fm.enumerator(at: bundle, includingPropertiesForKeys: keys, errorHandler: { _, _ in
            failed = true
            return false
        }) else { throw PreviewError.invalid("Cannot inspect save files.") }
        var records = [String: [String: Any]](), names = Set<String>(), total = 0, checkpoint = false, incomplete = false
        for case let file as URL in items {
            let attributes = try file.resourceValues(forKeys: Set(keys))
            try require(attributes.isSymbolicLink != true, "Linked save file.")
            if attributes.isDirectory == true { continue }
            let name = "guest-data/" + file.pathComponents.dropFirst(bundle.pathComponents.count).joined(separator: "/")
            let safe = name.split(separator: "/").allSatisfy { part in
                part.utf8.count <= 255 && !part.hasSuffix(".") && !part.hasSuffix(" ") &&
                part.range(of: #"^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\.|$)"#, options: [.regularExpression, .caseInsensitive]) == nil
            }
            try require(attributes.isRegularFile == true && safe && safeArchiveName(name) &&
                        !name.lowercased().hasSuffix(".ipa") && !name.contains(where: { "<>\"|*?[]".contains($0) }) &&
                        name.rangeOfCharacter(from: .controlCharacters) == nil && names.insert(name.lowercased()).inserted,
                        "Unsafe or duplicate save filename.")
            let count = attributes.fileSize ?? Int.max
            try require(records.count < 9999 && count >= 0 && count <= 128 << 20 && count <= (512 << 20) - total,
                        "Save files exceed the backup limits.")
            total += count
            let copy = staging.appendingPathComponent(name)
            try fm.createDirectory(at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
            try fm.copyItem(at: file, to: copy)
            let stamp = (attributes.contentModificationDate?.timeIntervalSince1970 ?? 0) * 1_000_000_000
            try require(stamp >= 0 && stamp < Double(Int64.max), "Invalid save timestamp.")
            try require(try copy.resourceValues(forKeys: [.fileSizeKey]).fileSize == count, "Save changed during backup.")
            records[name] = ["sha256": try digest(copy), "bytes": count, "mtime_ns": Int64(stamp)]
            if name.range(of: #"^guest-data/Documents/saves[0-9]+/sv_[0-9]+$"#, options: .regularExpression) != nil {
                let parts = name.split(separator: "/")
                if count > 0 && count <= 64 << 20 &&
                    UInt64(parts[2].dropFirst(5)) != nil && UInt64(parts[3].dropFirst(3)) != nil {
                    checkpoint = true
                } else { incomplete = true }
            }
        }
        try require(!failed, "Cannot read all save files.")
        guard !records.isEmpty else { return }
        let manifest: [String: Any] = [
            "schema": "hunter-game-save-debug-v1", "bundle": "pockettrend.hunterisland", "profile": profile,
            "emulator_savestate": false, "producer": "Hunter Island macOS",
            "kind": checkpoint && !incomplete ? "game-save-and-diagnostics" : "private-profile-recovery",
            "files": records, "save_files": records.keys.sorted()
        ]
        let data = try JSONSerialization.data(withJSONObject: manifest, options: [.sortedKeys, .withoutEscapingSlashes])
        try require(data.count <= 1 << 20, "Save manifest exceeds the import limit.")
        func matches(_ url: URL) throws -> Bool {
            let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? Int.max
            guard size <= 512 << 20 else { return false }
            let archive = try StaticZIP(url)
            guard archive.entries.count == records.count + 1,
                  let header = archive.entries.first(where: { $0.name == "manifest.json" }),
                  try archive.read(header, limit: 1 << 20) == data else { return false }
            var hashes = ["manifest.json": SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()]
            for entry in archive.entries where entry.name != "manifest.json" {
                guard let record = records[entry.name], record["bytes"] as? Int == entry.size,
                      let hash = record["sha256"] as? String else { return false }
                hashes[entry.name] = hash
            }
            try verifySavePayload(archive, hashes: hashes, limit: total + data.count)
            return true
        }
        let old = try fm.contentsOfDirectory(at: backups, includingPropertiesForKeys: [.creationDateKey, .isRegularFileKey, .isSymbolicLinkKey])
            .compactMap(ProfileBackup.init).sorted(by: ProfileBackup.older)
        if let latest = old.last, (try? matches(latest.url)) == true { return }
        let previous = old.last?.number ?? 0
        try require(previous < UInt64.max, "Backup sequence limit reached.")
        try data.write(to: staging.appendingPathComponent("manifest.json"), options: .atomic)
        let temp = staging.appendingPathComponent("verified.zip")
        _ = try runTool("/usr/bin/zip", ["-q", "-X", "-D", "-r", temp.path, "manifest.json", "guest-data"], directory: staging)
        try require(try matches(temp), "The save archive could not be verified.")
        let target = backups.appendingPathComponent("HunterIsland-s\(previous + 1)-" + UUID().uuidString + ".zip")
        try fm.moveItem(at: temp, to: target)
        for file in old.dropLast(19) { try fm.removeItem(at: file.url) }
    }
}

func sandboxArguments(app: URL, store: MacStore) throws -> [String] {
    return ["-f", app.appendingPathComponent("Contents/Resources/game.sb").path,
            "-D", "HOME_ROOT=" + (try physicalURL(FileManager.default.homeDirectoryForCurrentUser)).path,
            "-D", "APP_ROOT=" + (try physicalURL(app)).path, "-D", "DATA_ROOT=" + store.root.path,
            "-D", "RUN_ROOT=" + store.run.path]
}

func isolatedEngine(app: URL, store: MacStore, arguments: [String]) throws -> Process {
    let temp = store.run.appendingPathComponent("temp", isDirectory: true)
    try FileManager.default.createDirectory(at: temp, withIntermediateDirectories: true)
    let process = Process(); process.executableURL = URL(fileURLWithPath: "/usr/bin/sandbox-exec")
    process.arguments = try sandboxArguments(app: app, store: store) + [app.appendingPathComponent("Contents/MacOS/touchHLE").path] + arguments
    process.currentDirectoryURL = store.run
    process.environment = ["PATH": "/usr/bin:/bin", "HOME": store.run.path, "TMPDIR": temp.path, "TOUCHHLE_PRESERVATION_DATA": store.run.path, "RUST_BACKTRACE": "1"]
    process.standardInput = FileHandle.nullDevice
    return process
}

func verifyIsolation(app: URL, store: MacStore) throws {
    let canary = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".hunter-isolation-" + UUID().uuidString)
    let outside = canary.appendingPathExtension("write")
    try Data("Private isolation canary".utf8).write(to: canary, options: [.atomic])
    defer { try? FileManager.default.removeItem(at: canary); try? FileManager.default.removeItem(at: outside) }
    let output = try runTool("/usr/bin/sandbox-exec", sandboxArguments(app: app, store: store) + [app.appendingPathComponent("Contents/MacOS/isolation-probe").path, canary.path, outside.path, store.run.path])
    try require(String(data: output, encoding: .utf8)?.contains("HI_MAC_ISOLATION_PASS") == true, "Isolation check failed. The game was not started.")
}
