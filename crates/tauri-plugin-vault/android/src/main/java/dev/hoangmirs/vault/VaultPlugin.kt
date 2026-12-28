package dev.hoangmirs.vault

import android.app.Activity
import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.security.GeneralSecurityException
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.ProviderException
import java.security.PublicKey
import java.security.Signature
import java.security.SignatureException
import java.security.UnrecoverableKeyException
import java.security.spec.ECGenParameterSpec
import java.security.spec.X509EncodedKeySpec
import java.util.Base64
import java.util.concurrent.Executors
import org.json.JSONObject

@InvokeArg
class KeyArgs {
  var key: String = ""
}

@InvokeArg
class SaveArgs {
  var key: String = ""
  var text: String = ""
}

@InvokeArg
class MsgArgs {
  var msg: String = ""
}

@InvokeArg
class VerifyArgs {
  var msg: String = ""
  var sig: String = ""
}

private class VaultError(message: String) : Exception(message)

private const val PROVIDER = "AndroidKeyStore"
private const val ALIAS = "vault"

// A key that stops signing gets a successor, and stays to check what it
// signed. A phone that used up this many makes no more.
private const val KEYS_MAX = 4
private const val ALGORITHM = "SHA256withECDSA"
private const val PREFS = "dev.hoangmirs.vault"
private const val MADE_IN_STRONGBOX = "strongbox"

// A value is at most 64 KiB of text, and JSON escaping can grow it several
// times. A bigger file was not written by this plugin.
private const val FILE_MAX = 1 shl 20

private val KEY_NAME = Regex("[A-Za-z0-9._-]{1,64}")

/**
 * Keeps each value in its own file under the app's private storage and signs it
 * with one Keystore key named `vault`. The key is the best the phone offers:
 * StrongBox, else the trusted environment, else software.
 *
 * A key that is there and refuses to sign gets a successor outside StrongBox,
 * named `vault.2` and so on. The newest key signs. Every key still checks the
 * values it signed.
 */
@TauriPlugin
class VaultPlugin(private val activity: Activity) : Plugin(activity) {
  private val directory = File(activity.filesDir, "vault")

  // Tauri calls a command on the UI thread. One worker keeps the slow Keystore
  // and disk work off it, and runs the calls in order, so two makeKey calls
  // cannot both find no key and replace each other's key.
  private val worker = Executors.newSingleThreadExecutor()

  private fun answer(invoke: Invoke, name: String, body: () -> JSObject) {
    worker.execute {
      val result = try {
        body()
      } catch (e: Throwable) {
        invoke.reject("$name failed: ${e.message ?: e.javaClass.simpleName}")
        return@execute
      }
      invoke.resolve(result)
    }
  }

  private fun fileFor(key: String): File {
    if (!KEY_NAME.matches(key)) throw VaultError("a key is letters, digits, '.', '-' or '_'")
    return File(directory, "$key.json")
  }

  private fun decode(text: String): ByteArray? =
    try {
      Base64.getDecoder().decode(text)
    } catch (_: IllegalArgumentException) {
      null
    }

  private fun levelAnswer(level: String?): JSObject =
    JSObject().put("level", level ?: JSONObject.NULL)

  private fun keyStore(): KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

  private fun aliasOf(number: Int): String = if (number == 1) ALIAS else "$ALIAS.$number"

  /**
   * The numbers of the keys the phone holds, the newest first. One question
   * lists every name. A question for each name could miss one of them when
   * the Keystore fails for a moment, and the next key would then replace it.
   */
  private fun keyNumbers(store: KeyStore): List<Int> {
    val held = store.aliases().toList().toSet()
    return (KEYS_MAX downTo 1).filter { aliasOf(it) in held }
  }

  // The key that signs: the newest. An entry that cannot be used is deleted
  // and counts as no key. Rejecting would leave the phone in a mirror session
  // on every start. The older keys go with it: with one of them left, the
  // values the newest signed would read as tampered, not as restored. The
  // newest goes last, so a delete that fails leaves it for the next call.
  private fun privateKey(store: KeyStore): PrivateKey? {
    val numbers = keyNumbers(store)
    val newest = numbers.firstOrNull() ?: return null
    val key = try {
      store.getKey(aliasOf(newest), null)
    } catch (_: UnrecoverableKeyException) {
      null
    }
    if (key is PrivateKey) return key
    for (number in numbers.reversed()) store.deleteEntry(aliasOf(number))
    return null
  }

  @Suppress("DEPRECATION")
  private fun levelOf(key: PrivateKey): String {
    val info = try {
      KeyFactory.getInstance(key.algorithm, PROVIDER).getKeySpec(key, KeyInfo::class.java)
    } catch (_: GeneralSecurityException) {
      // Some phones cannot answer KeyInfo. Rejecting would leave this phone in
      // an error on every read, so claim the lowest level.
      return "software"
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      return when (info.securityLevel) {
        KeyProperties.SECURITY_LEVEL_STRONGBOX -> "strongbox"
        KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT,
        KeyProperties.SECURITY_LEVEL_UNKNOWN_SECURE -> "hardware"
        else -> "software"
      }
    }
    if (!info.isInsideSecureHardware) return "software"
    // Before Android 12 KeyInfo cannot tell StrongBox from the trusted
    // environment, so the level makeKey recorded decides.
    val strongBox = Build.VERSION.SDK_INT >= Build.VERSION_CODES.P &&
      activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(MADE_IN_STRONGBOX, false)
    return if (strongBox) "strongbox" else "hardware"
  }

  private fun generate(alias: String, strongBox: Boolean): PrivateKey {
    val spec = KeyGenParameterSpec.Builder(
      alias,
      KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY,
    )
      .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
      .setDigests(KeyProperties.DIGEST_SHA256)
      .setUserAuthenticationRequired(false)
    if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      spec.setIsStrongBoxBacked(true)
    }
    val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVIDER)
    generator.initialize(spec.build())
    return generator.generateKeyPair().private
  }

  private fun rememberStrongBox(made: Boolean) {
    activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
      .edit().putBoolean(MADE_IN_STRONGBOX, made).commit()
  }

  // Called only for a name that held no key before, so nothing good is lost.
  private fun removePartialKey(alias: String) {
    try {
      val store = keyStore()
      if (store.containsAlias(alias)) store.deleteEntry(alias)
    } catch (_: GeneralSecurityException) {
    } catch (_: IOException) {
    }
  }

  /**
   * Tries StrongBox first, and on any failure of that attempt tries again
   * without it. Null when both attempts fail, so the phone cannot make a key.
   */
  private fun makeNewKey(): PrivateKey? {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      val key = try {
        generate(ALIAS, strongBox = true)
      } catch (_: Exception) {
        null
      }
      if (key != null) {
        rememberStrongBox(true)
        return key
      }
      removePartialKey(ALIAS)
    }
    try {
      val key = generate(ALIAS, strongBox = false)
      rememberStrongBox(false)
      return key
    } catch (_: GeneralSecurityException) {
      return null
    } catch (_: ProviderException) {
      return null
    }
  }

  private fun signs(key: PrivateKey): Boolean =
    try {
      val signature = Signature.getInstance(ALGORITHM)
      signature.initSign(key)
      signature.update(ALIAS.toByteArray(Charsets.UTF_8))
      signature.sign()
      true
    } catch (_: Exception) {
      false
    }

  /**
   * The newest key is there and refused to sign. When it signs after all, it
   * stays: the refusal has passed, or another write made this key a moment
   * ago. Else this makes its successor outside StrongBox, the store that fails
   * on some phones, and keeps it only when it signs. The older keys stay, so
   * every value they signed still checks out. Null when the phone holds no
   * key, has used up its keys, or cannot make one that signs: the newest key
   * then stays the one that signs.
   */
  private fun makeNextKey(store: KeyStore): PrivateKey? {
    val current = privateKey(store) ?: return null
    if (signs(current)) return current
    val newest = keyNumbers(store).firstOrNull() ?: return null
    if (newest >= KEYS_MAX) return null
    val alias = aliasOf(newest + 1)
    val key = try {
      generate(alias, strongBox = false)
    } catch (_: Exception) {
      null
    }
    if (key == null || !signs(key)) {
      removePartialKey(alias)
      return null
    }
    rememberStrongBox(false)
    return key
  }

  private fun readValue(key: String): JSObject {
    val file = fileFor(key)
    val unreadable = JSObject().put("unreadable", true)
    if (file.isDirectory || file.length() > FILE_MAX) return unreadable
    val bytes = try {
      AtomicFile(file).readFully()
    } catch (_: FileNotFoundException) {
      return if (file.exists()) unreadable else JSObject()
    } catch (_: IOException) {
      return unreadable
    }
    val text = try {
      Charsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .onUnmappableCharacter(CodingErrorAction.REPORT)
        .decode(ByteBuffer.wrap(bytes))
        .toString()
    } catch (_: CharacterCodingException) {
      return unreadable
    }
    return JSObject().put("text", text)
  }

  private fun writeValue(key: String, text: String) {
    val file = fileFor(key)
    if (!directory.isDirectory && !directory.mkdirs()) {
      throw VaultError("The vault folder cannot be made")
    }
    // AtomicFile would move a directory aside as its backup.
    if (file.isDirectory) throw VaultError("The path of the value is a folder")
    val atomic = AtomicFile(file)
    val out = atomic.startWrite()
    try {
      out.write(text.toByteArray(Charsets.UTF_8))
      atomic.finishWrite(out)
    } catch (e: Exception) {
      atomic.failWrite(out)
      throw e
    }
  }

  @Command
  fun load(invoke: Invoke) {
    answer(invoke, "load") { readValue(invoke.parseArgs(KeyArgs::class.java).key) }
  }

  @Command
  fun save(invoke: Invoke) {
    answer(invoke, "save") {
      val args = invoke.parseArgs(SaveArgs::class.java)
      writeValue(args.key, args.text)
      JSObject()
    }
  }

  @Command
  fun keyLevel(invoke: Invoke) {
    answer(invoke, "keyLevel") {
      levelAnswer(privateKey(keyStore())?.let { levelOf(it) })
    }
  }

  @Command
  fun makeKey(invoke: Invoke) {
    answer(invoke, "makeKey") {
      val key = privateKey(keyStore()) ?: makeNewKey()
      levelAnswer(key?.let { levelOf(it) })
    }
  }

  @Command
  fun renewKey(invoke: Invoke) {
    answer(invoke, "renewKey") {
      levelAnswer(makeNextKey(keyStore())?.let { levelOf(it) })
    }
  }

  @Command
  fun sign(invoke: Invoke) {
    answer(invoke, "sign") {
      val args = invoke.parseArgs(MsgArgs::class.java)
      val msg = decode(args.msg) ?: throw VaultError("sign needs a base64 msg")
      val key = privateKey(keyStore()) ?: throw VaultError("sign found no key")
      val signature = Signature.getInstance(ALGORITHM)
      signature.initSign(key)
      signature.update(msg)
      JSObject().put("sig", Base64.getEncoder().encodeToString(signature.sign()))
    }
  }

  @Command
  fun verify(invoke: Invoke) {
    answer(invoke, "verify") {
      val args = invoke.parseArgs(VerifyArgs::class.java)
      val msg = decode(args.msg) ?: throw VaultError("verify needs a base64 msg")
      val store = keyStore()
      val numbers = keyNumbers(store)
      val newest = numbers.firstOrNull() ?: throw VaultError("verify found no key")
      val publicKey = store.getCertificate(aliasOf(newest))?.publicKey
        ?: throw VaultError("The Keystore holds no certificate named ${aliasOf(newest)}")
      val sig = decode(args.sig) ?: return@answer JSObject().put("ok", false)
      val ok = made(publicKey, msg, sig) || numbers.drop(1).any { olderMade(store, it, msg, sig) }
      JSObject().put("ok", ok)
    }
  }

  /** Whether `key` made `sig` over `msg`. A signature it cannot read is not its own. */
  private fun made(key: PublicKey, msg: ByteArray, sig: ByteArray): Boolean {
    val signature = Signature.getInstance(ALGORITHM)
    signature.initVerify(key)
    signature.update(msg)
    return try {
      signature.verify(sig)
    } catch (_: SignatureException) {
      false
    } catch (_: RuntimeException) {
      false
    }
  }

  /**
   * Whether the older key under `number` made `sig`. The check runs on a copy
   * of its public half, outside the Keystore: the store that no longer signs
   * with this key may not check with it either. An older key that cannot
   * answer made no signature. An error here would let a person who breaks the
   * stored value turn `tampered` into an error.
   */
  private fun olderMade(store: KeyStore, number: Int, msg: ByteArray, sig: ByteArray): Boolean =
    try {
      val held = store.getCertificate(aliasOf(number))?.publicKey
      val copy = held?.encoded?.let {
        KeyFactory.getInstance(KeyProperties.KEY_ALGORITHM_EC).generatePublic(X509EncodedKeySpec(it))
      }
      copy != null && made(copy, msg, sig)
    } catch (_: Exception) {
      false
    }
}
