import Foundation
import Testing
@testable import Kopuz

@Test func launchResolvesPathsInOrderAndHonorsLiteralArguments() throws {
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: dir) }
    let songs = ["01 song.flac", "02.wav", "-03.mp3"].map { dir.appending(path: $0) }
    for song in songs { try Data().write(to: song) }
    let request = LaunchRequest(arguments: [
        "--unknown", "--offline", songs[0].absoluteString, "02.wav", "missing", "-03.mp3",
        "kopuz://open/albums", "--", "-03.mp3"
    ], route: "settings/sources", directory: dir)
    #expect(request.offline)
    #expect(request.files == songs.map { $0.resolvingSymlinksInPath().path })
    #expect(request.links == [.settings("sources"), .page(.albums)])
    #expect(!LaunchRequest(arguments: ["--", "--offline"]).offline)
}

@Test func externalDaemonRequiresHostAndPort() throws {
    #expect(try Daemon.endpoint("localhost:5000").port == 5000)
    #expect(try Daemon.endpoint("[::1]:5000").host == "::1")
    for value in ["", "localhost", ":80", "server:123/path", "example.org:66000"] {
        #expect(throws: URLError.self) { try Daemon.endpoint(value) }
    }
}
