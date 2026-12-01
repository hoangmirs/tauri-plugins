package dev.hoangmirs.playgames

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.android.gms.games.PlayGamesSdk

/** Starts Play Games as the app opens, before any activity, but only when the
 *  app asked for it at an earlier launch (`start`). Play Games started later
 *  answers every call with DEVELOPER_ERROR (10), and started at all it signs
 *  the player in by itself, which can show Google's sheets. It replaces the
 *  library's own provider, which always starts it. */
class StartProvider : ContentProvider() {
  override fun onCreate(): Boolean {
    val context = context ?: return false
    if (!wanted(context)) return false
    if (GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(context) != ConnectionResult.SUCCESS) return false
    PlayGamesSdk.initialize(context)
    started = true
    return false
  }

  override fun query(uri: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
  override fun getType(uri: Uri): String? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, s: String?, a: Array<String>?) = 0
  override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 0

  companion object {
    private const val PREFS = "dev.hoangmirs.playgames"
    private const val START = "start"

    /** Whether Play Games started at this launch. */
    @Volatile
    var started = false
      private set

    fun wanted(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(START, false)

    /** commit, not apply: an app closed right after would lose an apply. */
    fun want(context: Context, on: Boolean) {
      context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(START, on).commit()
    }
  }
}
