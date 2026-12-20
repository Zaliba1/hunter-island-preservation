// SPDX-License-Identifier: MPL-2.0
import Foundation
import Darwin

@main struct CoreTests {
    static func checkInstalledBundle(_ app: URL) throws {
        let attributes = "/usr/bin/xattr"
        let name = "com.apple.FinderInfo"
        let value = "0000000000000000001000000000000000000000000000000000000000000000"
        let temporary = FileManager.default.temporaryDirectory.appendingPathComponent("hunter-signature-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: temporary, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: temporary) }
        let fixture = temporary.appendingPathComponent("Copied Hunter Island.app")
        try FileManager.default.copyItem(at: app, to: fixture)
        try verifyInstalledBundle(fixture)

        func rejects(_ operation: () throws -> Void) -> Bool {
            do { try operation(); return false } catch { return true }
        }

        _ = try runTool(attributes, ["-wx", name, value, fixture.path])
        let storedAttribute = try runTool(attributes, ["-px", name, fixture.path])
        try require(rejects {
            _ = try runTool("/usr/bin/codesign", ["--verify", "--deep", "--strict", fixture.path])
        }, "The FinderInfo reproduction did not trigger the strict check.")
        try verifyInstalledBundle(fixture)
        let after = try runTool(attributes, ["-px", name, fixture.path])
        try require(after == storedAttribute, "Verification changed the installed bundle metadata.")

        let resource = fixture.appendingPathComponent("Contents/Resources/game.sb")
        _ = try runTool(attributes, ["-wx", name, value, resource.path])
        try require(rejects { try verifyInstalledBundle(fixture) }, "FinderInfo inside the signed bundle was accepted.")
        _ = try runTool(attributes, ["-d", name, resource.path])
        let handle = try FileHandle(forWritingTo: resource)
        try handle.seekToEnd()
        try handle.write(contentsOf: Data("\n; modified resource for signature test\n".utf8))
        try handle.close()
        try require(rejects { try verifyInstalledBundle(fixture) }, "A modified signed resource was accepted.")
        print("Installed Mac bundle signature checks passed with FinderInfo and tampered-resource fixtures.")
    }

    static func main() throws {
        let args = CommandLine.arguments
        if args.count == 3 && args[1] == "--signature" {
            try checkInstalledBundle(URL(fileURLWithPath: args[2]))
            return
        }
        if args.count == 3 && args[1] == "--graphics" {
            guard let directory = ProcessInfo.processInfo.environment["HI_MAC_GRAPHICS_DATA"] else { throw PreviewError.invalid("Missing private graphics fixture directory.") }
            let store = try MacStore(root: URL(fileURLWithPath: directory))
            let process = try isolatedEngine(app: URL(fileURLWithPath: args[2]), store: store, arguments: ["--test-gles2-shaders"])
            try process.run()
            let timer = DispatchSource.makeTimerSource(queue: .global())
            timer.schedule(deadline: .now() + 120)
            timer.setEventHandler { if process.isRunning { kill(process.processIdentifier, SIGKILL) } }
            timer.resume(); defer { timer.cancel() }
            process.waitUntilExit()
            try require(process.terminationStatus == 0, "Isolated graphics probe failed with status \(process.terminationStatus).")
            print("Packaged isolated engine graphics probe passed."); return
        }
        if args.count == 3 && args[1] == "--isolation" {
            for parent in [FileManager.default.temporaryDirectory, FileManager.default.homeDirectoryForCurrentUser] {
                let data = parent.appendingPathComponent("hunter-isolation-test-"+UUID().uuidString)
                let store = try MacStore(root: data); defer { try? FileManager.default.removeItem(at: data) }
                try verifyIsolation(app: URL(fileURLWithPath: args[2]), store: store)
            }
            print("Packaged isolation probe passed for temporary and home profiles."); return
        }
        let root = URL(fileURLWithPath: args[1])
        let cases = try JSONSerialization.jsonObject(with: Data(contentsOf: root.appendingPathComponent("cases.json"))) as! [[String: Any]]
        for fixture in cases {
            var accepted = false
            do { _ = try inspectIPA(root.appendingPathComponent(fixture["file"] as! String)); accepted = true } catch {}
            try require(accepted == fixture["accepted"] as! Bool, "Fixture result mismatch: \(fixture)")
        }
        let temporary = FileManager.default.temporaryDirectory.appendingPathComponent("hunter-store-test-"+UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: temporary) }
        let store = try MacStore(root: temporary)
        let fd = try store.lock()
        var duplicate = false
        do { let other = try store.lock(); close(other); duplicate = true } catch {}
        try require(!duplicate, "Concurrent profile lock was accepted.")
        flock(fd, LOCK_UN); close(fd)
        try store.importIPA(root.appendingPathComponent("xml.ipa")); let first = try store.game()
        let before = try Data(contentsOf: store.settingsURL)
        do { try store.importIPA(root.appendingPathComponent("wrong-game.ipa")); throw PreviewError.invalid("Wrong game accepted") } catch {}
        try require(try Data(contentsOf: store.settingsURL) == before && store.game() == first, "Failed import changed existing game.")
        let pristine = try Data(contentsOf: first)
        try Data([1, 2, 3]).write(to: first)
        try store.importIPA(root.appendingPathComponent("xml.ipa"))
        try require(try Data(contentsOf: store.game()) == pristine, "Reimport did not repair the private copy.")
        let damaged = try FileManager.default.contentsOfDirectory(at: first.deletingLastPathComponent(), includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "damaged" }
        try require(damaged.count == 1, "Missing reversible copy of the damaged import.")
        try require(try Data(contentsOf: damaged[0]) == Data([1, 2, 3]), "Damaged copy changed.")
        for flags: [String: Bool] in [[:], [roguelikeFlag: true], ["--hunter-level1-save": true], ["--zalibas-expansion": true]] {
            store.settings["mods"] = flags
            let profile = try selectedProfileDirectory(flags)
            let slot = store.run.appendingPathComponent("touchHLE_sandbox/" + profile + "/Documents/saves0")
            try FileManager.default.createDirectory(at: slot, withIntermediateDirectories: true)
            try Data(profile.utf8).write(to: slot.appendingPathComponent("sv_1"))
            try store.backup()
            try store.backup()
            let files = try FileManager.default.contentsOfDirectory(at: temporary.appendingPathComponent("backups/" + profile), includingPropertiesForKeys: nil)
            try require(files.count == 1, "Backup rotation or deduplication failed.")
            let archive = try StaticZIP(files[0])
            try require(Set(archive.entries.map { $0.name }) == Set(["manifest.json", "guest-data/Documents/saves0/sv_1"]), "Invalid backup contents.")
            if flags.isEmpty {
                let fm = FileManager.default, folder = files[0].deletingLastPathComponent()
                func inventory() throws -> Set<URL> {
                    Set(try fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil))
                }
                // Reuse a matching archive from before per-profile sequence numbers.
                let unnumbered = folder.appendingPathComponent("HunterIsland-\(UUID().uuidString).zip")
                try fm.moveItem(at: files[0], to: unnumbered)
                try store.backup()
                try require(try inventory() == [unnumbered], "Existing profile backup was not reused.")
                let manual = folder.appendingPathComponent("HunterIsland-manual.zip")
                let unassigned = folder.appendingPathComponent(UUID().uuidString + ".zip")
                try Data([7, 8]).write(to: manual)
                try Data([9]).write(to: unassigned)
                // A repacked file has a correct CRC, but is no longer the save named in the manifest.
                let altered = temporary.appendingPathComponent("changed")
                let member = "guest-data/Documents/saves0/sv_1"
                let changed = altered.appendingPathComponent(member)
                try fm.createDirectory(at: changed.deletingLastPathComponent(), withIntermediateDirectories: true)
                try Data(repeating: 0x61, count: profile.utf8.count).write(to: changed)
                _ = try runTool("/usr/bin/zip", ["-q", "-X", "-D", unnumbered.path, member], directory: altered)
                try store.backup()
                let repaired = try inventory()
                try require(repaired.count == 4, "Modified archive hid a changed save.")
                let extra = slot.appendingPathComponent("empty")
                try Data().write(to: extra)
                let overflow = slot.appendingPathComponent("sv_18446744073709551616")
                try Data([1]).write(to: overflow)
                try Data(repeating: 0xaa, count: 131103).write(to: slot.appendingPathComponent("sv_1"))
                try store.backup()
                let recovered = try fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil).filter { !repaired.contains($0) }
                try require(recovered.count == 1, "Missing private recovery copy.")
                let recovery = try StaticZIP(recovered[0])
                guard let entry = recovery.entries.first(where: { $0.name == "manifest.json" }) else {
                    throw PreviewError.invalid("Missing recovery manifest.")
                }
                let raw = try recovery.read(entry, limit: 1 << 20)
                let info = try JSONSerialization.jsonObject(with: raw) as? [String: Any]
                try require(info?["kind"] as? String == "private-profile-recovery", "Invalid checkpoint marked transferable.")
                try fm.removeItem(at: overflow)
                var previous = try inventory()
                var created = [URL]()
                for i in 0..<23 {
                    try Data([UInt8(i)]).write(to: slot.appendingPathComponent("sv_1"))
                    try store.backup()
                    let current = try inventory()
                    let additions = current.subtracting(previous)
                    guard additions.count == 1, let latest = additions.first else {
                        throw PreviewError.invalid("Expected one new automatic backup.")
                    }
                    created.append(latest)
                    // Simulate the clock moving backwards. Only touch the test archive.
                    let date = Date(timeIntervalSince1970: 1609459200 - Double(i) * 3600)
                    try fm.setAttributes([.creationDate: date], ofItemAtPath: latest.path)
                    if i == 0 || i == 9 || i == 22 {
                        let reopened = try MacStore(root: store.root)
                        try reopened.backup()
                        try require(try inventory() == current, "Clock correction created a duplicate after restart.")
                    }
                    previous = current
                }
                try require(previous == Set(created.suffix(20)).union([manual, unassigned]), "Incorrect backup rotation after clock correction.")
                try require(try Data(contentsOf: manual) == Data([7, 8]), "Manual ZIP changed.")
                try require(try Data(contentsOf: unassigned) == Data([9]), "Unassigned ZIP changed.")
                print("Backup order passed with decreasing timestamps, reopen, reuse and 20-archive rotation.")
            }
        }
        store.settings.removeValue(forKey: "mods")
        for (language, _) in languageChoices {
            let arguments = gameArguments(language: language, device: "ipad", mods: [:])
            let actual = arguments.filter { $0.hasPrefix("--preferred-languages=") }
            try require(actual == (language == "system" ? [] : ["--preferred-languages="+language]), "Wrong language arguments.")
        }
        try require(gameArguments(language: "invalid", device: "iphone", mods: ["--unapproved": true]).contains("--preferred-languages=en"), "English fallback failed.")
        try require(gameArguments(language: nil, device: "ipad", mods: [:]).contains("--preferred-languages=en"), "English default failed.")
        for internal2x in [false, true] {
            for hd in [false, true] {
                let args = gameArguments(language: nil, device: "ipad", mods: [:], hdTextures: hd, internal2x: internal2x)
                try require(args.contains("--scale-hack=2") == internal2x && args.contains("--hunter-hd-textures") == hd, "Incorrect artwork or internal resolution settings.")
            }
        }
        for fullscreen in [false, true] {
            let hdArgs = gameArguments(language: nil, device: "ipad", mods: [:], hdTextures: true)
            try require(hdArgs.contains("--hunter-hd-textures"), "Missing HD texture flag.")
            for integerScaling in [false, true] {
                let arguments = gameArguments(language: nil, device: "ipad", mods: [:], fullscreen: fullscreen, integerScaling: integerScaling)
                try require(arguments.contains("--fullscreen") == fullscreen, "Incorrect fullscreen startup flag.")
                try require(arguments.contains("--integer-scaling") == integerScaling, "Incorrect integer scaling startup flag.")
            }
        }
        let legacy = gameArguments(language: "en", device: "iphone", mods: ["--hunter-hardmode-v2": true])
        try require(legacy.contains(hardmodeFlag), "Previous Hardmode settings should load V6.")
        for mask in 0..<(1 << modChoices.count) {
            let flags = Dictionary(uniqueKeysWithValues: modChoices.enumerated().map { ($0.element.0, mask & (1 << $0.offset) != 0) })
            let arguments = gameArguments(language: "en", device: "iphone", mods: flags)
            for (flag, _) in modChoices { try require(arguments.contains(flag) == flags[flag], "Wrong mod arguments.") }
        }
        store.settings["language"] = "ja"; try store.save()
        try require(try selectedProfileDirectory([:]) == "pockettrend.hunterisland", "Wrong normal profile.")
        try require(try selectedProfileDirectory([roguelikeFlag: true]) == "pockettrend.hunterisland-roguelike-v1", "Wrong Roguelike profile.")
        let rogueExpansion = [roguelikeFlag: true, "--hunter-xp-share": true, "--zalibas-expansion": true, "--hunter-no-arena-cooldown": true]
        try require(gameArguments(language: "en", device: "ipad", mods: rogueExpansion, campaign: "copy").contains("--hunter-xp-share"), "Exp. Share argument is missing.")
        try require(try selectedProfileDirectory(rogueExpansion) == "pockettrend.hunterisland-roguelike-v1-expansion", "Wrong Roguelike Expansion profile.")
        try require(gameArguments(language: "en", device: "ipad", mods: rogueExpansion, campaign: "copy").contains(roguelikeFlag), "Roguelike argument is missing.")
        try require(!gameArguments(language: "en", device: "ipad", mods: rogueExpansion, campaign: "copy").contains("--expansion-copy-campaign"), "Roguelike must start its own campaign.")
        try require(try selectedProfileDirectory(["--zalibas-expansion": true]) == "pockettrend.hunterisland-expansion", "Wrong expansion profile.")
        try require(try selectedProfileDirectory(["--zalibas-expansion": true, "--hunter-level1-save": true]) == "pockettrend.hunterisland-level1-v1-expansion", "Wrong expansion testing profile.")
        try require(try selectedProfileDirectory(["--hunter-level1-save": true]) == "pockettrend.hunterisland-level1-v1", "Wrong level-one profile.")
        try require(try selectedProfileDirectory(["--hunter-triple99-save": true]) == "pockettrend.hunterisland-triple99-v1", "Wrong triple-99 profile.")
        for mask in 0..<(1 << collectionProfiles.count) {
            let selected = collectionProfiles.enumerated().filter { mask & (1 << $0.offset) != 0 }.map { $0.element }
            let flags = Dictionary(uniqueKeysWithValues: selected.map { ($0.0, true) })
            if selected.count <= 1 {
                try require(try selectedProfileDirectory(flags) == (selected.first?.1 ?? "pockettrend.hunterisland"), "Wrong independent save profile.")
            } else {
                do {
                    _ = try selectedProfileDirectory(flags)
                    throw PreviewError.invalid("Incompatible testing profiles accepted")
                } catch PreviewError.invalid(let message) { try require(message == "Choose only one testing collection.", "Wrong conflict error.") }
            }
        }
        do {
            _ = try selectedProfileDirectory(["--hunter-level1-save": true, "--hunter-test-save": true])
            throw PreviewError.invalid("Incompatible testing profiles accepted")
        } catch PreviewError.invalid(let message) { try require(message == "Choose only one testing collection.", "Wrong conflict error.") }
        try require(try MacStore(root: temporary).settings["language"] as? String == "ja", "Language did not persist.")
        try require(!String(data: before, encoding: .utf8)!.contains(root.path), "Import retained its original source path.")
        print("Mac core tests passed: \(cases.count) import fixtures, profile lock, transactional import, language/mod settings.")
    }
}
