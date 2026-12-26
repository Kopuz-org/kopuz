package moe.kopuz.kopuz

/**
 * What the daemon and the playback service ask of the activity hosting the app.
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
            current?.askBatteryExemption()
        }

        @JvmStatic
        fun moveToBack() {
            current?.sendToBack()
        }

        @JvmStatic
        fun pickFolder(): Boolean = current?.openFolderPicker() ?: false
    }
}
