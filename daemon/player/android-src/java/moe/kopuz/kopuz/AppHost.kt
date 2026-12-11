package moe.kopuz.kopuz

import android.util.Log

/**
 * What the daemon and the playback service ask of the activity hosting the app. A frontend
 * registers itself in [current]; with none registered, the legacy app's activity answers.
 */
interface AppHost {
    fun askBatteryExemption()
    fun sendToBack()

    /** Open the system folder picker; the answer arrives as a `MediaReceiver` action. */
    fun openFolderPicker(): Boolean

    companion object {
        @Volatile
        @JvmStatic
        var current: AppHost? = null

        @JvmStatic
        fun requestBatteryExemptionOnce() {
            current?.askBatteryExemption() ?: legacy("requestBatteryExemptionOnce")
        }

        @JvmStatic
        fun moveToBack() {
            current?.sendToBack() ?: legacy("moveToBack")
        }

        @JvmStatic
        fun pickFolder(): Boolean = current?.openFolderPicker() ?: (legacy("pickFolder") as? Boolean ?: false)

        private const val LEGACY_ACTIVITY = "dev.dioxus.main.MainActivity"

        private fun legacy(method: String): Any? = try {
            Class.forName(LEGACY_ACTIVITY).getMethod(method).invoke(null)
        } catch (error: ReflectiveOperationException) {
            Log.w("kopuz", "no app host for $method", error)
            null
        }
    }
}
