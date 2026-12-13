package io.github.michaelmassoni.famille

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import androidx.core.content.edit

/**
 * The app icon in the launcher. Each is a launcher alias of [FamilleActivity] in the manifest,
 * and exactly one is enabled, so the package manager itself remembers the choice.
 *
 * Android removes a task whose launcher alias is disabled, so turning one off while Famille is on
 * screen would close it. A choice is therefore kept as pending and applied when Famille leaves
 * the screen ([applyPending], from `onStop`).
 */
enum class AppIcon(val alias: String, val label: String) {
    System("MainActivity", "Match the system"),
    Light("LauncherLight", "Light"),
    Dark("LauncherDark", "Dark"),
    ;

    private fun component(context: Context) =
        ComponentName(context, "${FamilleActivity::class.java.`package`!!.name}.$alias")

    companion object {
        private const val PENDING = "app-icon-pending"

        private fun prefs(context: Context) = context.getSharedPreferences("famille", 0)

        /** The icon chosen: the pending one, else the enabled alias. */
        fun current(context: Context): AppIcon {
            prefs(context).getString(PENDING, null)
                ?.let { name -> entries.firstOrNull { it.name == name } }
                ?.let { return it }
            val pm = context.packageManager
            return entries.firstOrNull { icon ->
                when (pm.getComponentEnabledSetting(icon.component(context))) {
                    PackageManager.COMPONENT_ENABLED_STATE_ENABLED -> true
                    PackageManager.COMPONENT_ENABLED_STATE_DEFAULT -> icon == System
                    else -> false
                }
            } ?: System
        }

        /** Chooses [icon]; it reaches the launcher when Famille next leaves the screen. */
        fun choose(context: Context, icon: AppIcon) {
            prefs(context).edit { putString(PENDING, icon.name) }
        }

        /**
         * Shows the pending icon in the launcher. Every alias is set, not only the ones that
         * change, so a switch cut short earlier is repaired. The new alias is enabled first, so
         * there is always a way back into the app.
         */
        fun applyPending(context: Context) {
            val name = prefs(context).getString(PENDING, null) ?: return
            val icon = entries.firstOrNull { it.name == name } ?: return
            val pm = context.packageManager
            fun state(of: AppIcon, on: Boolean) = pm.setComponentEnabledSetting(
                of.component(context),
                if (on) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP,
            )
            state(icon, true)
            entries.filter { it != icon }.forEach { state(it, false) }
            prefs(context).edit { remove(PENDING) }
        }
    }
}
