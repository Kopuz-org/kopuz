package moe.kopuz.kopuz.compose.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import com.materialkolor.hct.Hct
import kopuz.v1.KopuzOuterClass as K
import moe.kopuz.kopuz.compose.RefreshKind
import moe.kopuz.kopuz.compose.markedGenerated
import moe.kopuz.kopuz.compose.refreshForTable
import org.junit.Assert.*
import org.junit.Test

class PlaybackTest {
    private val queue = listOf("a", "b", "a", "d").mapIndexed { index, key ->
        K.QueueItem.newBuilder().setIndex(index).setTrack(K.TrackInfo.newBuilder().setKey(key)).build()
    }

    @Test fun activeVersionIsTheOppositeOfTheCounterpart() {
        fun track(version: K.TrackVersion) = K.TrackInfo.newBuilder()
            .setCounterpart(K.TrackCounterpart.newBuilder().setVersion(version)).build()
        assertTrue(track(K.TrackVersion.TRACK_VERSION_SONG).isVideo)
        assertFalse(track(K.TrackVersion.TRACK_VERSION_VIDEO).isVideo)
        assertFalse(K.TrackInfo.getDefaultInstance().isVideo)
    }

    @Test fun albumBackgroundKeepsTheCoverColorAndTextContrast() {
        for (dark in listOf(true, false)) {
            for (seed in listOf(Color.Red, Color.Blue, Color.Green, Color.Yellow, Color.Magenta)) {
                val scheme = artworkColors(seed, dark)
                assertEquals(scheme.background, scheme.surface)
                val tint = Hct.fromInt(scheme.surfaceContainer.toArgb())
                assertTrue("Expected a visible tint for $seed, got ${tint.chroma}", tint.chroma > 8)
                for (surface in listOf(scheme.background, scheme.surfaceContainer, scheme.surfaceContainerHighest)) {
                    val fg = scheme.onSurface.luminance() + 0.05f
                    val bg = surface.luminance() + 0.05f
                    assertTrue(maxOf(fg, bg) / minOf(fg, bg) >= 4.5f)
                }
            }
        }
    }

    @Test fun reorderKeepsRepeatedTracksDistinct() {
        val moved = queue.moved(2, 0)
        assertEquals(listOf(2, 0, 1, 3), moved.map { it.index })
        assertEquals(queue, moved.moved(0, 2))
    }

    @Test fun selectionUsesQueueOrderAndPreservesDuplicates() {
        assertEquals(listOf("a", "a", "d"), queue.selectedTracks(setOf(3, 2, 0)).map { it.key })
        assertTrue(queue.selectedTracks(emptySet()).isEmpty())
    }

    @Test fun timestampsRoundTripWithoutLosingPrecision() {
        val result = checkNotNull(parseLyrics("[00:05.33] Late\n[00:02.4] Early\n[01:00.002] End"))
        assertEquals(listOf(2400L, 5330L, 60002L), result.rows().map { it.startMs })
        assertEquals(result, parseLyrics(result.editText()))
        assertNull(parseLyrics("[00:01] Yes\nno timestamp"))
        assertEquals("plain text", parseLyrics("plain text")?.plain)
    }

    @Test fun syllablesKeepOriginalWhitespaceAndPunctuation() {
        val line = K.LyricLine.newBuilder().setText("Sing, sing again")
        for (text in listOf("sing", "sing ", "a", "gain")) {
            line.addChunks(K.LyricChunk.newBuilder().setText(text))
        }
        assertEquals(listOf(4, 10, 12, 16), line.build().chunkEnds())
        assertTrue(line.setText("unrelated").build().chunkEnds().isEmpty())
    }

    @Test fun disclosuresDoNotMatchOrdinaryArtistNames() {
        assertTrue(markedGenerated("Artist (AI Cover)"))
        assertTrue(markedGenerated("made with Suno"))
        assertFalse(markedGenerated("Ai Otsuka"))
        assertFalse(markedGenerated("Hawaii cover"))
    }

    @Test fun invalidationRefreshesOnlyAffectedSlices() {
        assertEquals(emptySet<RefreshKind>(), refreshForTable(K.Table.TABLE_RECENTS))
        assertEquals(emptySet<RefreshKind>(), refreshForTable(K.Table.TABLE_STATIONS))
        assertEquals(emptySet<RefreshKind>(), refreshForTable(K.Table.TABLE_HUB))
        assertEquals(setOf(RefreshKind.Favorites), refreshForTable(K.Table.TABLE_FAVORITES))
        assertEquals(setOf(RefreshKind.Sources), refreshForTable(K.Table.TABLE_SERVERS))
        assertEquals(setOf(RefreshKind.Sources), refreshForTable(K.Table.TABLE_PLUGINS))
        assertEquals(setOf(RefreshKind.Library), refreshForTable(K.Table.TABLE_ARTISTS))
        assertEquals(setOf(RefreshKind.Library, RefreshKind.Favorites), refreshForTable(K.Table.TABLE_TRACKS))
    }

    @Test fun creditedArtistsDeduplicatesAndSkipsUnkeyedCredits() {
        val track = K.TrackInfo.newBuilder()
            .addCredits(K.ArtistCredit.newBuilder().setName("Alpha").setKey("a"))
            .addCredits(K.ArtistCredit.newBuilder().setName("Unkeyed"))
            .addCredits(K.ArtistCredit.newBuilder().setName("Beta").setKey("b"))
            .addCredits(K.ArtistCredit.newBuilder().setName("Alpha Again").setKey("a"))
            .build()
        assertEquals(listOf("a", "b"), creditedArtists(track).map { it.key })
        assertTrue(creditedArtists(K.TrackInfo.getDefaultInstance()).isEmpty())
    }

    @Test fun jamQueuePermissionsFollowHostAndPolicy() {
        assertFalse(canQueueJam(null))
        assertFalse(canQueueJam(K.JamStatus.getDefaultInstance()))
        val hostOnlyGuest = K.JamStatus.newBuilder().setActive(
            K.JamRoomState.newBuilder().setIsHost(false).setPolicy(K.JamControlPolicy.JAM_CONTROL_POLICY_HOST_ONLY),
        ).build()
        assertFalse(canQueueJam(hostOnlyGuest))
        val hostOnlyHost = K.JamStatus.newBuilder().setActive(
            K.JamRoomState.newBuilder().setIsHost(true).setPolicy(K.JamControlPolicy.JAM_CONTROL_POLICY_HOST_ONLY),
        ).build()
        assertTrue(canQueueJam(hostOnlyHost))
        val sharedGuest = K.JamStatus.newBuilder().setActive(
            K.JamRoomState.newBuilder().setIsHost(false).setPolicy(K.JamControlPolicy.JAM_CONTROL_POLICY_HOST_TRANSPORT_SHARED_QUEUE),
        ).build()
        assertTrue(canQueueJam(sharedGuest))
    }

    @Test fun spectrumValuesAreClampedToRenderBounds() {
        assertArrayEquals(floatArrayOf(0f, 0.5f, 1f), clampSpectrum(listOf(-0.2f, 0.5f, 1.8f)), 0.0001f)
        assertArrayEquals(floatArrayOf(-1f, 0f, 1f), clampSpectrum(listOf(-2f, 0f, 2f), -1f, 1f), 0.0001f)
    }

    @Test fun sampleRateFormatsHertzAsKilohertz() {
        assertEquals("44.1", formatKhz(44100))
        assertEquals("48", formatKhz(48000))
        assertEquals("96", formatKhz(96000))
    }
}
