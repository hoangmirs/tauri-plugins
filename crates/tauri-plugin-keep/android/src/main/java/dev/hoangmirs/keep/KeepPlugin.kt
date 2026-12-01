package dev.hoangmirs.keep

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.provider.Settings
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.android.installreferrer.api.InstallReferrerClient
import com.android.installreferrer.api.InstallReferrerStateListener
import com.google.android.gms.auth.blockstore.Blockstore
import com.google.android.gms.auth.blockstore.BlockstoreClient
import com.google.android.gms.auth.blockstore.DeleteBytesRequest
import com.google.android.gms.auth.blockstore.RetrieveBytesRequest
import com.google.android.gms.auth.blockstore.StoreBytesData
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.common.api.CommonStatusCodes
import com.google.android.gms.tasks.Tasks
import com.google.android.play.core.integrity.IntegrityManagerFactory
import com.google.android.play.core.integrity.StandardIntegrityException
import com.google.android.play.core.integrity.StandardIntegrityManager.PrepareIntegrityTokenRequest
import com.google.android.play.core.integrity.StandardIntegrityManager.StandardIntegrityTokenProvider
import com.google.android.play.core.integrity.StandardIntegrityManager.StandardIntegrityTokenRequest
import com.google.android.play.core.integrity.model.StandardIntegrityErrorCode
import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

@InvokeArg
class KeyArgs {
  lateinit var key: String
}

@InvokeArg
class SetArgs {
  lateinit var key: String
  lateinit var value: String
}

@InvokeArg
class CheckArgs {
  /** `sha256(challenge)`, base64, from the Rust side. */
  lateinit var hash: String
  var cloudProjectNumber: Long = 0
}

/** Values in Block Store, the device mark's raw value, the Play install
 *  referrer and the Play Integrity check. */
@TauriPlugin
class KeepPlugin(private val activity: Activity) : Plugin(activity) {
  private val prefs = activity.getSharedPreferences("dev.hoangmirs.keep", Context.MODE_PRIVATE)
  private var provider: StandardIntegrityTokenProvider? = null

  /** One thread, so two writes of a key never mix their chunks. */
  private val store = Executors.newSingleThreadExecutor()
  private val blockstore by lazy { Blockstore.getClient(activity.applicationContext) }

  @Command
  fun get(invoke: Invoke) {
    val args = invoke.parseArgs(KeyArgs::class.java)
    onStore(invoke, nothing = { invoke.resolve(value(null)) }) {
      val keys = Chunks.keysOf(args.key, BlockstoreClient.MAX_ENTRY_COUNT)
      val found = Tasks.await(blockstore.retrieveBytes(RetrieveBytesRequest.Builder().setKeys(keys).build()))
      val entries = found.blockstoreDataMap.mapValues { it.value.bytes }
      invoke.resolve(value(Chunks.unpack(args.key, entries)))
    }
  }

  /** The chunks first and the header last, then the chunks no longer used.
   *  Each with cloud backup: without it, a reinstall finds nothing. */
  @Command
  fun set(invoke: Invoke) {
    val args = invoke.parseArgs(SetArgs::class.java)
    onStore(invoke, nothing = { invoke.resolve() }) {
      val entries =
        try {
          Chunks.pack(args.key, args.value, BlockstoreClient.MAX_SIZE, BlockstoreClient.MAX_ENTRY_COUNT)
        } catch (e: Chunks.TooLarge) {
          invoke.reject("too large for Block Store")
          return@onStore
        }
      for ((name, bytes) in entries.entries.sortedBy { it.key == args.key }) {
        val data = StoreBytesData.Builder().setKey(name).setBytes(bytes).setShouldBackupToCloud(true).build()
        Tasks.await(blockstore.storeBytes(data))
      }
      val unused = Chunks.keysOf(args.key, BlockstoreClient.MAX_ENTRY_COUNT) - entries.keys
      Tasks.await(blockstore.deleteBytes(DeleteBytesRequest.Builder().setKeys(unused).build()))
      invoke.resolve()
    }
  }

  @Command
  fun remove(invoke: Invoke) {
    val args = invoke.parseArgs(KeyArgs::class.java)
    onStore(invoke, nothing = { invoke.resolve() }) {
      val keys = Chunks.keysOf(args.key, BlockstoreClient.MAX_ENTRY_COUNT)
      Tasks.await(blockstore.deleteBytes(DeleteBytesRequest.Builder().setKeys(keys).build()))
      invoke.resolve()
    }
  }

  /** Runs `work` off the main thread. A phone with no Play services, or one
   *  too old for Block Store, keeps nothing and answers `nothing`: the app then
   *  runs as on a platform with no store, and a purchase never waits on it. */
  private fun onStore(invoke: Invoke, nothing: () -> Unit, work: () -> Unit) {
    store.execute {
      if (GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(activity) != ConnectionResult.SUCCESS) {
        nothing()
        return@execute
      }
      try {
        work()
      } catch (e: ExecutionException) {
        val cause = e.cause
        if (cause is ApiException && cause.statusCode == CommonStatusCodes.API_NOT_CONNECTED) {
          nothing()
        } else {
          invoke.reject("Block Store refused (${cause?.message ?: e.message})")
        }
      } catch (e: Exception) {
        invoke.reject("Block Store refused (${e.message})")
      }
    }
  }

  private fun value(v: String?): JSObject = JSObject().apply { if (!v.isNullOrEmpty()) put("value", v) }

  /** `ANDROID_ID`: the same for this app's signing key on this device and
   *  user after a reinstall, since Android 8.0. Null when the phone gives none. */
  @SuppressLint("HardwareIds") // The point: one mark a device, kept after a reinstall.
  @Command
  fun markRaw(invoke: Invoke) {
    val id = Settings.Secure.getString(activity.contentResolver, Settings.Secure.ANDROID_ID)
    invoke.resolve(value(id))
  }

  /** The `ref` of the Play install referrer, once: after Play answers, later
   *  calls give null. A phone without Play gives null and asks again next time. */
  @Command
  fun installReferrer(invoke: Invoke) {
    if (prefs.getBoolean(READ, false)) {
      invoke.resolve(value(null))
      return
    }
    val done = AtomicBoolean(false)
    val client = InstallReferrerClient.newBuilder(activity.applicationContext).build()
    fun finish(ref: String?) {
      if (!done.compareAndSet(false, true)) return
      runCatching { client.endConnection() }
      invoke.resolve(value(ref))
    }
    try {
      client.startConnection(
        object : InstallReferrerStateListener {
          override fun onInstallReferrerSetupFinished(code: Int) {
            var ref: String? = null
            if (code == InstallReferrerClient.InstallReferrerResponse.OK) {
              ref = runCatching { Referrer.ref(client.installReferrer.installReferrer) }.getOrNull()
              prefs.edit().putBoolean(READ, true).apply()
            } else if (code == InstallReferrerClient.InstallReferrerResponse.FEATURE_NOT_SUPPORTED) {
              prefs.edit().putBoolean(READ, true).apply()
            }
            finish(ref)
          }

          override fun onInstallReferrerServiceDisconnected() {
            finish(null)
          }
        },
      )
    } catch (e: Exception) {
      finish(null)
    }
  }

  /** A Play Integrity token for the hash. `unavailable` only where Play
   *  cannot give one at all. Every other failure rejects, because it may
   *  pass on the next try. */
  @Command
  fun deviceCheck(invoke: Invoke) {
    val args = invoke.parseArgs(CheckArgs::class.java)
    if (!hasPlayStore()) {
      invoke.resolve(JSObject().put("kind", "unavailable"))
      return
    }
    withProvider(args.cloudProjectNumber, invoke) { p ->
      p.request(StandardIntegrityTokenRequest.builder().setRequestHash(args.hash).build())
        .addOnSuccessListener { response ->
          invoke.resolve(JSObject().put("kind", "integrity").put("token", response.token()))
        }
        .addOnFailureListener { e ->
          if (e is StandardIntegrityException &&
            e.errorCode == StandardIntegrityErrorCode.INTEGRITY_TOKEN_PROVIDER_INVALID
          ) {
            provider = null
          }
          fail(e, invoke)
        }
    }
  }

  private fun withProvider(project: Long, invoke: Invoke, then: (StandardIntegrityTokenProvider) -> Unit) {
    provider?.let {
      then(it)
      return
    }
    try {
      IntegrityManagerFactory.createStandard(activity.applicationContext)
        .prepareIntegrityToken(PrepareIntegrityTokenRequest.builder().setCloudProjectNumber(project).build())
        .addOnSuccessListener {
          provider = it
          then(it)
        }
        .addOnFailureListener { fail(it, invoke) }
    } catch (e: Exception) {
      fail(e, invoke)
    }
  }

  /** Whether the Play Store is on this phone. Without it, Play answers
   *  with codes such as CANNOT_BIND_TO_SERVICE that an old Play Store also
   *  gives, so the code alone cannot tell the two apart. */
  private fun hasPlayStore(): Boolean =
    runCatching { activity.packageManager.getPackageInfo(PLAY_STORE, 0) }.isSuccess

  private fun fail(e: Exception, invoke: Invoke) {
    if (!hasPlayStore() || (e is StandardIntegrityException && e.errorCode in NO_PLAY)) {
      invoke.resolve(JSObject().put("kind", "unavailable"))
    } else {
      invoke.reject("Play Integrity gave no token (${e.message})")
    }
  }

  private companion object {
    const val READ = "referrerRead"
    const val PLAY_STORE = "com.android.vending"

    /** Play cannot give a token on this phone at all, such as a phone with
     *  no Google Play. An old Play Store is not here: an update fixes it. */
    val NO_PLAY =
      setOf(
        StandardIntegrityErrorCode.API_NOT_AVAILABLE,
        StandardIntegrityErrorCode.PLAY_STORE_NOT_FOUND,
        StandardIntegrityErrorCode.PLAY_SERVICES_NOT_FOUND,
      )
  }
}
