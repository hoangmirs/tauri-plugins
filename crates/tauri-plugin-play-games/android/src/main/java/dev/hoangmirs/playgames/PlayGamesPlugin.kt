package dev.hoangmirs.playgames

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.games.GamesClientStatusCodes
import com.google.android.gms.games.PlayGames
import com.google.android.gms.games.SnapshotsClient
import com.google.android.gms.games.snapshot.Snapshot
import com.google.android.gms.games.snapshot.SnapshotMetadata
import com.google.android.gms.games.snapshot.SnapshotMetadataChange
import com.google.android.gms.tasks.Tasks
import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors

@InvokeArg
class StartArgs {
  var on: Boolean = false
}

@InvokeArg
class ReadArgs {
  lateinit var name: String
}

@InvokeArg
class WriteArgs {
  lateinit var name: String
  lateinit var text: String
  var tag: String? = null
}

/** The Play Games sign-in and one saved game per name. */
@TauriPlugin
class PlayGamesPlugin(private val activity: Activity) : Plugin(activity) {
  /** One thread, so a read and a write of one save never cross. */
  private val work = Executors.newSingleThreadExecutor()
  private val signIn by lazy { PlayGames.getGamesSignInClient(activity) }
  private val snapshots by lazy { PlayGames.getSnapshotsClient(activity) }

  /** A conflict `read` reported, by save name: the next `write` of that name
   *  settles it with the text the app merged. */
  private val conflicts = mutableMapOf<String, SnapshotsClient.SnapshotConflict>()

  private val usable =
    GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(activity) == ConnectionResult.SUCCESS
  private val started get() = StartProvider.started

  /** Whether Play Games starts at the next launch (`StartProvider`). */
  @Command
  fun start(invoke: Invoke) {
    val args = invoke.parseArgs(StartArgs::class.java)
    work.execute {
      StartProvider.want(activity, args.on)
      invoke.resolve()
    }
  }

  private val ready get() = usable && started

  @Command
  fun status(invoke: Invoke) {
    if (!usable) return invoke.resolve(state("none"))
    if (!started) return invoke.resolve(state("off"))
    run(invoke) { invoke.resolve(state(if (Tasks.await(signIn.isAuthenticated).isAuthenticated) "in" else "out")) }
  }

  /** Shows the sign-in. A player who closes it stays out. */
  @Command
  fun connect(invoke: Invoke) {
    if (!usable) return invoke.resolve(state("none"))
    if (!started) return invoke.resolve(state("off"))
    run(invoke) { invoke.resolve(state(if (Tasks.await(signIn.signIn()).isAuthenticated) "in" else "out")) }
  }

  @Command
  fun read(invoke: Invoke) {
    val args = invoke.parseArgs(ReadArgs::class.java)
    if (!ready) return invoke.resolve(found(null, null, null))
    run(invoke) {
      // A save never written is an error from Play Games, not an empty answer.
      val opened = try {
        Tasks.await(snapshots.open(args.name, false, SnapshotsClient.RESOLUTION_POLICY_MANUAL))
      } catch (e: ExecutionException) {
        val code = (e.cause as? ApiException)?.statusCode
        if (code == GamesClientStatusCodes.SNAPSHOT_NOT_FOUND) return@run invoke.resolve(found(null, null, null))
        throw e
      }
      if (opened.isConflict) {
        val conflict = opened.conflict!!
        conflicts[args.name] = conflict
        val mine = conflict.snapshot
        invoke.resolve(
          found(textOf(mine), mine.metadata.lastModifiedTimestamp, textOf(conflict.conflictingSnapshot), tagOf(mine.metadata)),
        )
        return@run
      }
      val snapshot = opened.data
      if (snapshot == null) return@run invoke.resolve(found(null, null, null))
      val text = textOf(snapshot)
      val at = snapshot.metadata.lastModifiedTimestamp
      val tag = tagOf(snapshot.metadata)
      snapshots.discardAndClose(snapshot)
      invoke.resolve(found(text, at, null, tag))
    }
  }

  /** Settles the conflict `read` reported, or opens the save and writes it
   *  over the copy whose `tag` the app read. A conflict found here was not
   *  merged, so it goes back to the app. */
  @Command
  fun write(invoke: Invoke) {
    val args = invoke.parseArgs(WriteArgs::class.java)
    if (!ready) return invoke.reject("no saved games on this phone")
    run(invoke) {
      val bytes = args.text.toByteArray(Charsets.UTF_8)
      val held = conflicts.remove(args.name)
      if (held != null) {
        val contents = held.resolutionSnapshotContents
        contents.writeBytes(bytes)
        val next = maxOf(countOf(held.snapshot.metadata), countOf(held.conflictingSnapshot.metadata)) + 1
        val change = SnapshotMetadataChange.Builder().setProgressValue(next).build()
        val settled = Tasks.await(snapshots.resolveConflict(held.conflictId, held.snapshot.metadata.snapshotId, change, contents))
        if (settled.isConflict) {
          conflicts[args.name] = settled.conflict!!
          return@run invoke.reject("conflict")
        }
        val snapshot = settled.data!!
        val at = snapshot.metadata.lastModifiedTimestamp
        val tag = tagOf(snapshot.metadata)
        snapshots.discardAndClose(snapshot)
        return@run invoke.resolve(written(at, tag))
      }
      val opened = Tasks.await(snapshots.open(args.name, true, SnapshotsClient.RESOLUTION_POLICY_MANUAL))
      if (opened.isConflict) {
        conflicts[args.name] = opened.conflict!!
        return@run invoke.reject("conflict")
      }
      val snapshot = opened.data!!
      val stale =
        if (args.tag == null) snapshot.snapshotContents.readFully().isNotEmpty() else args.tag != tagOf(snapshot.metadata)
      if (stale) {
        snapshots.discardAndClose(snapshot)
        return@run invoke.reject("conflict: the save changed since it was read")
      }
      snapshot.snapshotContents.writeBytes(bytes)
      val change = SnapshotMetadataChange.Builder().setProgressValue(countOf(snapshot.metadata) + 1).build()
      val meta = Tasks.await(snapshots.commitAndClose(snapshot, change))
      invoke.resolve(written(meta.lastModifiedTimestamp, tagOf(meta)))
    }
  }

  private fun run(invoke: Invoke, body: () -> Unit) {
    work.execute {
      try {
        body()
      } catch (e: ExecutionException) {
        invoke.reject(e.cause?.message ?: e.message ?: "Play Games failed")
      } catch (e: Exception) {
        invoke.reject(e.message ?: "Play Games failed")
      }
    }
  }

  private fun textOf(snapshot: Snapshot): String = snapshot.snapshotContents.readFully().toString(Charsets.UTF_8)

  private fun state(s: String) = JSObject().put("state", s)

  /** The tag is a counter in the progress value, not the commit time, which can repeat or go back.
   *  A save written before tags has -1 there. */
  private fun countOf(meta: SnapshotMetadata): Long = maxOf(meta.progressValue, 0L)

  private fun tagOf(meta: SnapshotMetadata): String = countOf(meta).toString()

  private fun found(text: String?, at: Long?, other: String?, tag: String? = null) =
    JSObject().put("text", text).put("at", at).put("other", other).put("tag", tag)

  private fun written(at: Long, tag: String) = JSObject().put("at", at).put("tag", tag)
}
