import Foundation
import KopuzProto
import Testing
@testable import Kopuz

@Test func changedTagsKeepCreditsAndClearOnlyEditedNumbers() throws {
    let track = Track.with {
        $0.title = "Quiet Sky"
        $0.credits = [.with { $0.name = "A" }, .with { $0.name = "B" }]
        $0.trackNumber = 3
        $0.discNumber = 1
    }
    var draft = TagDraft(track)
    #expect(draft.patch(for: track) == nil)
    draft.number = ""
    let patch = try #require(draft.patch(for: track))
    #expect(patch.artist == "A, B")
    #expect(patch.clearTrackNumber_p && !patch.hasTrackNumber)
    #expect(!patch.hasDiscNumber && !patch.clearDiscNumber_p)
    #expect(!patch.hasAlbum && !patch.hasTitle && !patch.hasCover)
    for invalid in ["+4", "1a", "1.1", "4294967296", "-1"] {
        draft.disc = invalid
        #expect(draft.patch(for: track) == nil)
    }
    draft.disc = "2"
    draft.unreadableCover = true
    #expect(draft.patch(for: track) == nil)
    draft.unreadableCover = false
    draft.cover = .with { $0.set = Data([1, 2]) }
    #expect(draft.patch(for: track)?.cover.set == Data([1, 2]))
    draft.cover = .with { $0.remove = .init() }
    #expect(draft.patch(for: track)?.cover.change == .remove(.init()))
}
