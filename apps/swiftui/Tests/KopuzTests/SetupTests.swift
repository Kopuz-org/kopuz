import KopuzProto
import Testing
@testable import Kopuz

@Test @MainActor func setupRequiresExplicitCompletion() {
    #expect(!Setup.complete([]))
    #expect(!Setup.complete([.with { $0.key = "setup_complete"; $0.value = "false" }]))
    #expect(Setup.complete([.with { $0.key = "setup_complete"; $0.value = "true" }]))
    #expect(SetupStep.allCases.dropLast().map(\.title) == ["Language", "Music", "Appearance", "Playback", "Services", "Privacy"])
}

@Test func setupProgressWaitsForEveryTotalAndWeightsJobsEqually() {
    let first = Kopuz_V1_JobProgress.with { $0.current = 1; $0.total = 4 }
    let second = Kopuz_V1_JobProgress.with { $0.current = 80; $0.total = 100 }
    #expect(SetupStep.fraction([]) == nil)
    #expect(SetupStep.fraction([first, .init()]) == nil)
    #expect(SetupStep.fraction([first, second]) == 0.525)
}

@Test func setupOnlySkipsMusicForUsableLibraries() {
    var source = Source()
    #expect(!SetupStep.hasMusic(source, tracks: 1))
    source.authenticated = true
    #expect(!SetupStep.hasMusic(source, tracks: 0))
    #expect(SetupStep.hasMusic(source, tracks: 1))
    source.capabilities.scanFolders = true
    #expect(!SetupStep.hasMusic(source, tracks: 1))
    source.settings = [.with { $0.kind.tag = .directories; $0.value = #"["/Music"]"# }]
    #expect(SetupStep.hasMusic(source, tracks: 1))
    source.settings[0].value = "[]"
    #expect(!SetupStep.hasMusic(source, tracks: 1))
}

@Test func linkOffersNeverPrefillSecretsOrLocalFolders() {
    let offer = SourceOffer(service: "test", username: "test", password: "example",
                            values: ["address": "https://example.com", "key": "ignore", "folders": #"["/Music"]"#])
    let fields: [FieldSpec] = [
        .with { $0.key = "address"; $0.kind.tag = .url },
        .with { $0.key = "key"; $0.kind.tag = .secret },
        .with { $0.key = "folders"; $0.kind.tag = .directories }
    ]
    let answers = offer.answers(for: fields)
    #expect(answers["address"] == "https://example.com")
    #expect(answers["key"].isEmpty)
    #expect(answers["folders"].isEmpty)
}

@Test @MainActor func reconnectDoesNotRestartSetupOrLoseTheSourceToUndo() {
    let setup = Setup()
    setup.restore([])
    let run = setup.run
    setup.step = .music
    setup.added = "added"
    setup.previous = "previous"
    setup.originalIDs = ["previous"]
    setup.restore([])
    #expect(setup.run == run)
    #expect(setup.step == .music)
    #expect(setup.added == "added")
    #expect(setup.previous == "previous")
    #expect(!setup.originalIDs.contains("added"))
    setup.restore([.with { $0.key = "setup_complete"; $0.value = "true" }])
    #expect(setup.run == nil)
    setup.restore([])
    #expect(setup.run != run)
    #expect(setup.step == .language)
    #expect(setup.added == nil)
}
