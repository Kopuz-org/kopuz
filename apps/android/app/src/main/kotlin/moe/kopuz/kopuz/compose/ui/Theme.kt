package moe.kopuz.kopuz.compose.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import kopuz.v1.KopuzOuterClass.ConfigView

/** Material 3 Expressive with the wallpaper's dynamic colors, light or dark as the system is. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun KopuzTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val colors = if (isSystemInDarkTheme()) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
    MaterialExpressiveTheme(colorScheme = colors, motionScheme = MotionScheme.expressive(), content = content)
}

/** Whether Now Playing casts the playing cover behind itself. */
fun coverCast(view: ConfigView?): Boolean = view?.config?.coverArtBackground == true
