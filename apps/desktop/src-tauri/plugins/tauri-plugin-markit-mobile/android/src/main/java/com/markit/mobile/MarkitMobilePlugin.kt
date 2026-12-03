package com.markit.mobile

import android.Manifest
import android.app.Activity
import android.content.ContentValues
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Base64
import androidx.core.app.ActivityCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.arthenica.ffmpegkit.FFmpegKit
import com.arthenica.ffmpegkit.FFprobeKit
import com.arthenica.ffmpegkit.ReturnCode
import java.io.BufferedInputStream
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.Executors

@InvokeArg
class GetFileNameArgs {
  lateinit var uri: String
}

@InvokeArg
class StageContentUriArgs {
  lateinit var uri: String
  lateinit var destPath: String
}

@InvokeArg
class PreviewContentUriArgs {
  lateinit var uri: String
  var maxDimension: Int = 1000
}

@InvokeArg
class ExportFilesArgs {
  lateinit var paths: Array<String>
  lateinit var mimeTypes: Array<String>
}

@InvokeArg
class ShareFilesArgs {
  lateinit var paths: Array<String>
  lateinit var mimeTypes: Array<String>
}

@InvokeArg
class BeginProcessingArgs {
  var total: Int = 0
}

@InvokeArg
class UpdateProcessingArgs {
  var done: Int = 0
  var total: Int = 0
}

@InvokeArg
class NotifyBatchCompleteArgs {
  var succeeded: Int = 0
  var total: Int = 0
}

@InvokeArg
class ProbeVideoArgs {
  lateinit var path: String
}

@InvokeArg
class WatermarkVideoArgs {
  lateinit var args: Array<String>
  var durationSecs: Double = 0.0
  lateinit var progress: Channel
}

@TauriPlugin
class MarkitMobilePlugin(private val activity: Activity) : Plugin(activity) {

  // Tauri's Android bridge invokes a plugin `@Command` directly on
  // whatever thread the Rust side's JNI call came in on, with no
  // threading of its own — confirmed the hard way: the Select Photos
  // screen mounts a thumbnail for every selected file at once, each
  // requesting a preview, and with several real HEIC photos in one batch
  // the resulting pile of concurrent full-resolution `BitmapFactory`
  // decodes starved the main thread long enough to trigger a genuine
  // ANR ("Input dispatching timed out"). Every command that does real
  // file IO or image decoding runs through this small, bounded pool
  // instead, so a burst of requests queues up rather than fighting the
  // UI thread for CPU. `Invoke.resolve`/`reject` are designed to be
  // called asynchronously like this — that's the whole reason they're
  // methods rather than a return value.
  private val executor = Executors.newFixedThreadPool(3)

  // ISOBMFF `ftyp` box brands that mark a file as HEIC/HEIF (the format
  // iPhones save photos in) — mirrors `markit_core`'s own byte-level
  // sniff. Checked here, in Kotlin, rather than round-tripping bytes to
  // Rust just to ask: a `content://` URI from the system Photo Picker's
  // `picker_get_content` compat URIs (confirmed on-device, both emulator
  // and physical device) can only be opened for ONE real read — opening
  // a second `InputStream` for the same URI (even moments later, even to
  // read just a few bytes) fails with "could not open input stream" every
  // time. `stageContentUri`/`previewContentUri` below read each URI's
  // stream exactly once, sniff the format from its first 12 bytes, and
  // branch from there — no second open, ever.
  private val heicBrands = setOf("heic", "heix", "hevc", "hevx", "heim", "heis", "hevm", "hevs", "mif1", "msf1")

  private fun sniffIsHeic(header: ByteArray, length: Int = header.size): Boolean {
    if (length < 12) return false
    if (header[4] != 'f'.code.toByte() || header[5] != 't'.code.toByte() ||
      header[6] != 'y'.code.toByte() || header[7] != 'p'.code.toByte()
    ) {
      return false
    }
    return String(header, 8, 4, Charsets.US_ASCII) in heicBrands
  }

  // Decoded-HEIC re-encode quality for both commands below. HEIC's own
  // compression is already lossy (it's HEVC-based), so this isn't giving
  // up meaningfully more fidelity — but it matters a lot for *size*:
  // confirmed on-device that re-encoding a real several-megabyte HEIC
  // photo as *lossless* PNG (100 was used here previously) routinely
  // produced a 20-30MB file. markit-core's own design, by its own doc
  // comment, is "HEIC has no encoder story worth having, so the
  // watermarked result is always written out as JPEG instead of
  // round-tripping the original format" — but that only works if it
  // actually sees HEIC bytes. Once this step had already turned them into
  // real PNG bytes, markit-core's own HEIC sniff correctly saw plain PNG
  // and correctly preserved PNG for the final output too, defeating that
  // whole design — not a markit-core bug, this staging step silently
  // changing the real format out from under it before markit-core ever
  // got a look.
  private val heicReencodeQuality = 92

  // Stages one picked `content://` URI into a real file at `destPath` —
  // either a straight byte-for-byte copy, or (for HEIC/HEIF, which
  // markit-core can't decode on Android — see its own doc comment) a
  // platform `BitmapFactory` decode re-encoded as JPEG (not PNG — see
  // `heicReencodeQuality`'s doc comment for why that distinction is the
  // whole point). Streams throughout (a `BufferedInputStream` wrapping
  // the one real `openInputStream`, `mark()`ed before the 12-byte sniff
  // and `reset()` back afterward so the real copy/decode sees the whole
  // file from the start) rather than buffering the full file into a
  // Kotlin byte array first — confirmed this matters on a real device: a
  // batch of real, several-megabyte photos staged visibly slower once
  // staging started reading each one fully into memory up front just to
  // sniff it.
  //
  // Reports whether it decoded HEIC, since the caller needs to know: the
  // written bytes are JPEG either way markit-core can load by content,
  // but `destPath`'s *name* is whatever the caller already chose before
  // this call — if that name still says e.g. `.heic`, exporting the
  // later watermarked result would wrongly claim a MIME type the content
  // doesn't match (confirmed on-device: MediaStore rejects the insert).
  // The caller is expected to rename to a `.jpg`-bearing path when this
  // is `true`.
  @Command
  fun stageContentUri(invoke: Invoke) {
    executor.execute {
      try {
        val args = invoke.parseArgs(StageContentUriArgs::class.java)
        val uri = Uri.parse(args.uri)
        val isHeic = activity.contentResolver.openInputStream(uri)?.use { raw ->
          val buffered = BufferedInputStream(raw, 12)
          val header = ByteArray(12)
          buffered.mark(12)
          var total = 0
          while (total < 12) {
            val n = buffered.read(header, total, 12 - total)
            if (n < 0) break
            total += n
          }
          buffered.reset()

          val heic = sniffIsHeic(header, total)
          if (heic) {
            // Same orientation loss `applyExifOrientation`'s doc comment
            // describes, but here it isn't just a preview — this is the
            // real staged file markit-core watermarks and exports, so an
            // un-corrected rotation here is permanent: there's no EXIF
            // tag left afterward for anything downstream to recover it
            // from. `buffered` has already had its 12-byte sniff header
            // marked and reset, so decoding it a second time via a fresh
            // in-memory copy for `ExifInterface` (which needs its own
            // read, separate from the bitmap decode) is simplest here —
            // staged HEIC inputs are decoded once per batch item, not
            // the repeated-per-frame hot path the preview is.
            val heicBytes = buffered.readBytes()
            val decoded = BitmapFactory.decodeByteArray(heicBytes, 0, heicBytes.size)
              ?: throw Exception("could not decode HEIC data at $uri")
            val bitmap = applyExifOrientation(heicBytes, decoded)
            File(args.destPath).outputStream().use { out ->
              bitmap.compress(Bitmap.CompressFormat.JPEG, heicReencodeQuality, out)
            }
            bitmap.recycle()
          } else {
            File(args.destPath).outputStream().use { out -> buffered.copyTo(out) }
          }
          heic
        } ?: throw Exception("could not open input stream for $uri")

        val result = JSObject()
        result.put("isHeic", isHeic)
        invoke.resolve(result)
      } catch (ex: Exception) {
        invoke.reject(ex.message ?: "failed to stage file")
      }
    }
  }

  // `BitmapFactory.decodeByteArray` ignores EXIF orientation entirely —
  // it hands back the raw sensor-orientation pixel grid — and
  // `Bitmap.compress` writes a plain new JPEG with no EXIF tag at all, so
  // whatever orientation the decoded bitmap is in becomes the *only*
  // orientation baked into the recompressed preview. Used by
  // `previewContentUri` below to correct that before compressing;
  // `android.media.ExifInterface` reads HEIC orientation too (supported
  // since API 28, this project's minSdk), so one helper covers both
  // branches that recompress. Returns the input bitmap unchanged (and
  // doesn't recycle it) when there's nothing to correct, which is the
  // common case — most photos are already right-side up.
  private fun applyExifOrientation(bytes: ByteArray, bitmap: Bitmap): Bitmap {
    val orientation = try {
      ExifInterface(ByteArrayInputStream(bytes)).getAttributeInt(
        ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL,
      )
    } catch (_: Exception) {
      ExifInterface.ORIENTATION_NORMAL
    }
    val matrix = Matrix()
    when (orientation) {
      ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
      ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
      ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
      ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
      ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
      ExifInterface.ORIENTATION_TRANSPOSE -> {
        matrix.postRotate(90f)
        matrix.postScale(-1f, 1f)
      }
      ExifInterface.ORIENTATION_TRANSVERSE -> {
        matrix.postRotate(270f)
        matrix.postScale(-1f, 1f)
      }
      else -> return bitmap
    }
    val rotated = Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
    if (rotated !== bitmap) bitmap.recycle()
    return rotated
  }

  // The preview-only counterpart to `stageContentUri`: returns bytes
  // instead of writing a file, downscaled (via `inSampleSize`, computed
  // from a bounds-only pass over the same in-memory byte array — no
  // second URI open needed, since `BitmapFactory.decodeByteArray` can be
  // called on one array as many times as needed) instead of full
  // resolution whenever the source is bigger than `maxDimension` needs: a
  // preview never needs more than that many pixels on a side, and both
  // decoding AND base64-encoding a real photo at full size just to
  // immediately throw most of it away was wasted CPU and memory — this
  // used to apply to HEIC only (piled up badly enough across several
  // concurrent HEIC previews to trigger a genuine ANR, confirmed
  // on-device: "Input dispatching timed out"), but the same is true of
  // any format: confirmed on-device that picking an ordinary large JPEG
  // (or one of the old pre-fix 25-30MB PNGs some users already have)
  // OOM-crashed the app right here, in `Base64.encodeToString`, because
  // the *entire original file* was being base64'd unbent. If
  // `BitmapFactory` can't even read the bounds (an exotic format it
  // doesn't recognize), falling back to the raw bytes is still correct —
  // the Rust side sniffs and decodes those by real content, not by name.
  // A video's picked `content://` URI goes through here too (the Rust/TS
  // side calls this same command regardless of media type) — but never
  // down the image branch below, which reads the *entire* file into a
  // Kotlin byte array. Confirmed on-device, before video was supported at
  // all, that doing so for an ordinary .mp4/.mov OOM-crashes the whole
  // process: the same failure mode `applyExifOrientation`'s sibling fix
  // addressed for oversized images, just triggered by a file that was
  // never an image to begin with. `MediaMetadataRetriever` reads directly
  // from the `content://` Uri via the platform's own decoder — no bytes
  // ever pass through this process' own heap except the one extracted,
  // already-downscaled frame.
  private fun extractVideoFrameJpeg(uri: Uri, maxDimension: Int): ByteArray {
    val retriever = MediaMetadataRetriever()
    try {
      retriever.setDataSource(activity, uri)
      val frame = retriever.getScaledFrameAtTime(
        0L, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, maxDimension, maxDimension,
      ) ?: retriever.frameAtTime ?: throw Exception("could not extract a frame from $uri")
      val out = ByteArrayOutputStream()
      frame.compress(Bitmap.CompressFormat.JPEG, heicReencodeQuality, out)
      frame.recycle()
      return out.toByteArray()
    } finally {
      retriever.release()
    }
  }

  @Command
  fun previewContentUri(invoke: Invoke) {
    executor.execute {
      try {
        val args = invoke.parseArgs(PreviewContentUriArgs::class.java)
        val uri = Uri.parse(args.uri)
        val mimeType = activity.contentResolver.getType(uri)
        if (mimeType != null && mimeType.startsWith("video/")) {
          val result = JSObject()
          result.put("bytesBase64", Base64.encodeToString(extractVideoFrameJpeg(uri, args.maxDimension), Base64.NO_WRAP))
          invoke.resolve(result)
          return@execute
        }
        val bytes = activity.contentResolver.openInputStream(uri)?.use { it.readBytes() }
          ?: throw Exception("could not open input stream for $uri")

        val isHeic = sniffIsHeic(bytes)
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)

        var sampleSize = 1
        val largestSide = maxOf(bounds.outWidth, bounds.outHeight)
        while (largestSide / sampleSize > args.maxDimension * 2) sampleSize *= 2

        val resultBytes = if (isHeic || (sampleSize > 1 && largestSide > 0)) {
          val decoded = BitmapFactory.decodeByteArray(
            bytes, 0, bytes.size,
            BitmapFactory.Options().apply { inSampleSize = sampleSize },
          ) ?: throw Exception("could not decode image data at $uri")
          val bitmap = applyExifOrientation(bytes, decoded)

          // JPEG, not PNG — see `heicReencodeQuality`'s doc comment.
          // Doesn't cost this preview any real fidelity (the Rust side
          // decodes whatever comes back and re-encodes it again anyway,
          // already downscaled to `maxDimension`) and keeps the
          // already-downscaled bitmap from needlessly inflating again on
          // its way across the IPC bridge.
          val out = ByteArrayOutputStream()
          bitmap.compress(Bitmap.CompressFormat.JPEG, heicReencodeQuality, out)
          bitmap.recycle()
          out.toByteArray()
        } else {
          // Already small enough (or an unrecognized format): sending it
          // unchanged avoids a pointless decode/recompress round-trip —
          // and this path needs no orientation fix, since it still
          // carries its own original EXIF tag straight through.
          bytes
        }

        val result = JSObject()
        result.put("bytesBase64", Base64.encodeToString(resultBytes, Base64.NO_WRAP))
        invoke.resolve(result)
      } catch (ex: Exception) {
        invoke.reject(ex.message ?: "failed to preview file")
      }
    }
  }

  // `content://` URIs from the file picker don't carry a usable extension
  // in the URI itself (e.g. ".../document/image%3A1000000123") — markit's
  // batch dispatch picks image vs. video by extension, so staging a
  // picked file under its real display name recovers one. Note this name
  // (and its extension) can't be trusted for *format* detection, though —
  // see `sniffIsHeic`'s doc comment — only for a plausible staged
  // filename; `uri.lastPathSegment` falls back to a bare numeric id on
  // providers that don't expose DISPLAY_NAME at all.
  @Command
  fun getFileName(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(GetFileNameArgs::class.java)
      val uri = Uri.parse(args.uri)
      var name: String? = null
      activity.contentResolver.query(uri, null, null, null, null)?.use { cursor ->
        val nameIndex = cursor.getColumnIndex(android.provider.OpenableColumns.DISPLAY_NAME)
        if (nameIndex >= 0 && cursor.moveToFirst()) {
          name = cursor.getString(nameIndex)
        }
      }

      val result = JSObject()
      result.put("name", name ?: uri.lastPathSegment ?: "")
      invoke.resolve(result)
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "failed to read file name")
    }
  }

  // There's no "pick an output folder" on Android (see the plan this
  // plugin implements) — watermarked results are staged in the app's
  // private cache, then copied here into the device's Pictures/Movies via
  // MediaStore (split by the file's real media type — see below), the
  // Android equivalent of "Show in folder" for a user who wants to
  // actually find their results afterward.
  @Command
  fun exportFiles(invoke: Invoke) {
    try {
      // Scoped storage (and MediaStore writes needing no permission at
      // all) only exists from Android 10 (API 29) on. On API 28 — the
      // oldest we support — a MediaStore insert still needs this legacy
      // runtime permission granted, which this plugin doesn't prompt for
      // (that needs an activity-result callback, a bigger lift than this
      // one shrinking slice of devices currently justifies). Fail with a
      // clear reason rather than risk a SecurityException crash.
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q &&
        ContextCompat.checkSelfPermission(activity, Manifest.permission.WRITE_EXTERNAL_STORAGE)
        != PackageManager.PERMISSION_GRANTED
      ) {
        throw Exception(
          "saving photos on Android 9 needs Storage permission granted in Settings for this app"
        )
      }

      val args = invoke.parseArgs(ExportFilesArgs::class.java)
      val resolver = activity.contentResolver

      for (i in args.paths.indices) {
        val file = File(args.paths[i])
        if (!file.exists()) {
          throw Exception("file does not exist: ${args.paths[i]}")
        }
        val mimeType = args.mimeTypes.getOrElse(i) { "image/jpeg" }
        // MediaStore enforces that an inserted item's collection matches
        // its media type — confirmed on-device that inserting a video's
        // MIME type into the Images collection is rejected outright
        // ("MIME type video/mp4 cannot be inserted into .../images/media;
        // expected MIME type under image/*"). The relative-path base must
        // follow the same split: Pictures/ for images, Movies/ for video.
        val isVideo = mimeType.startsWith("video/")
        val collection = if (isVideo) {
          MediaStore.Video.Media.EXTERNAL_CONTENT_URI
        } else {
          MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        }
        val relativeDir = if (isVideo) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES

        val values = ContentValues().apply {
          put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
          put(MediaStore.MediaColumns.MIME_TYPE, mimeType)
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$relativeDir/Markit")
          }
        }

        val itemUri = resolver.insert(collection, values)
          ?: throw Exception("failed to create a Photos entry for ${file.name}")

        resolver.openOutputStream(itemUri)?.use { out ->
          file.inputStream().use { input -> input.copyTo(out) }
        } ?: throw Exception("failed to open an output stream for ${file.name}")

        // Pre-Android-10 (API < 29): RELATIVE_PATH doesn't exist, so the
        // entry above landed wherever MediaStore defaults to rather than
        // a Markit/ subfolder. Not worth the legacy MediaStore.DATA +
        // WRITE_EXTERNAL_STORAGE dance just to control the subfolder name
        // on devices this old — the photo is still saved and visible.
      }

      // A bare `invoke.resolve()` sends the literal string "null" as the
      // response body, which fails to deserialize into Rust's `Empty`
      // struct (serde expects `{}` for a struct, not `null`) — confirmed
      // on-device as a silent `Uncaught (in promise)` failure with no
      // visible symptom in the UI. Resolving with an empty object fixes it.
      invoke.resolve(JSObject())
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "failed to export files")
    }
  }

  // Share uses `content://` URIs through the FileProvider Tauri's own
  // Android template already declares (`${applicationId}.fileprovider` in
  // AndroidManifest.xml, with `res/xml/file_paths.xml` covering the whole
  // app cache dir) — no extra manifest wiring needed for this.
  @Command
  fun shareFiles(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(ShareFilesArgs::class.java)
      val uris = ArrayList<Uri>()
      for (path in args.paths) {
        val file = File(path)
        if (!file.exists()) throw Exception("file does not exist: $path")
        uris.add(FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", file))
      }
      val commonMimeType = args.mimeTypes.toSet().singleOrNull() ?: "*/*"
      val intent = Intent(if (uris.size == 1) Intent.ACTION_SEND else Intent.ACTION_SEND_MULTIPLE).apply {
        type = commonMimeType
        if (uris.size == 1) {
          putExtra(Intent.EXTRA_STREAM, uris[0])
        } else {
          putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
        }
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      activity.startActivity(Intent.createChooser(intent, "Share watermarked photos"))
      invoke.resolve(JSObject())
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "failed to share files")
    }
  }

  // Starts `MarkitBatchService` so the OS keeps the process alive — with a
  // visible progress notification where the user has granted that — while
  // a batch runs, even if the app is backgrounded or its task swiped from
  // Recents. Doesn't request POST_NOTIFICATIONS (API 33+): the batch itself
  // doesn't depend on it, since a missing notification permission only
  // suppresses the notification's visibility, not the foreground state
  // that keeps the process running — see `updateProcessingNotification`.
  @Command
  fun beginProcessingForeground(invoke: Invoke) {
    try {
      // Declaring POST_NOTIFICATIONS in the manifest (API 33+) only lets
      // the app ask for it — it still defaults to denied until actually
      // requested at runtime. Confirmed on-device that without this call
      // neither this progress notification nor the later "batch
      // complete" one ever showed, silently: `NotificationManagerCompat`
      // just no-ops when the permission isn't granted, no exception, no
      // visible symptom short of the notification never appearing. Fired
      // here, right as a batch starts, rather than at app launch — the
      // system prompt means something in this context ("let us tell you
      // when this finishes") instead of being a cold, out-of-nowhere ask.
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
        ContextCompat.checkSelfPermission(activity, Manifest.permission.POST_NOTIFICATIONS)
        != PackageManager.PERMISSION_GRANTED
      ) {
        ActivityCompat.requestPermissions(activity, arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
      }

      val args = invoke.parseArgs(BeginProcessingArgs::class.java)
      val intent = Intent(activity, MarkitBatchService::class.java)
      intent.putExtra(MarkitBatchService.EXTRA_TOTAL, args.total)
      ContextCompat.startForegroundService(activity, intent)
      invoke.resolve(JSObject())
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "failed to start the processing notification")
    }
  }

  @Command
  fun updateProcessingNotification(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(UpdateProcessingArgs::class.java)
      val notification = MarkitBatchService.buildNotification(activity, args.done, args.total)
      NotificationManagerCompat.from(activity).notify(MarkitBatchService.NOTIFICATION_ID, notification)
      invoke.resolve(JSObject())
    } catch (ex: SecurityException) {
      // POST_NOTIFICATIONS not granted — the batch keeps running either
      // way, it just isn't visible in the notification shade.
      invoke.resolve(JSObject())
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "failed to update the processing notification")
    }
  }

  @Command
  fun endProcessingForeground(invoke: Invoke) {
    try {
      activity.stopService(Intent(activity, MarkitBatchService::class.java))
      invoke.resolve(JSObject())
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "failed to stop the processing notification")
    }
  }

  // Posted after a batch finishes, whether or not the user is still
  // looking at the app — this is the actual point of "Run in
  // background": without it, the ongoing progress notification just
  // disappears (`endProcessingForeground` above removes it) with nothing
  // telling the user the batch is done, and no way back to it short of
  // digging through the app's own "Recent batches" list from Home.
  // Tapping this notification reopens the app directly.
  @Command
  fun showBatchCompleteNotification(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(NotifyBatchCompleteArgs::class.java)
      val notification = MarkitBatchService.buildCompletionNotification(activity, args.succeeded, args.total)
      NotificationManagerCompat.from(activity).notify(MarkitBatchService.COMPLETE_NOTIFICATION_ID, notification)
      invoke.resolve(JSObject())
    } catch (ex: SecurityException) {
      // POST_NOTIFICATIONS not granted — same best-effort fallback as
      // updateProcessingNotification above.
      invoke.resolve(JSObject())
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "failed to show the batch-complete notification")
    }
  }

  // Mirrors desktop's `Ffmpeg::probe` (which shells out to `ffprobe` and
  // scrapes its JSON output) — but reads `MediaInformation`'s typed
  // fields directly, since FFprobeKit is a linked library here, not a
  // subprocess with stdout to parse.
  @Command
  fun probeVideo(invoke: Invoke) {
    executor.execute {
      try {
        val args = invoke.parseArgs(ProbeVideoArgs::class.java)
        val session = FFprobeKit.getMediaInformation(args.path)
        val info = session.mediaInformation
          ?: throw Exception("ffprobe could not read ${args.path}: ${session.failStackTrace}")
        val videoStream = info.streams?.firstOrNull { it.type == "video" }
          ?: throw Exception("no video stream in ${args.path}")
        val hasAudio = info.streams?.any { it.type == "audio" } ?: false

        val result = JSObject()
        result.put("width", videoStream.width?.toString()?.toIntOrNull() ?: 0)
        result.put("height", videoStream.height?.toString()?.toIntOrNull() ?: 0)
        result.put("durationSecs", info.duration?.toDoubleOrNull() ?: 0.0)
        // `JSObject.put` with a null value drops the key entirely rather
        // than writing JSON `null` — fine here, since Rust's `Option<u64>`
        // treats a missing field the same as an explicit `null`.
        result.put("bitrate", (info.bitrate ?: videoStream.bitrate)?.toLongOrNull())
        result.put("hasAudio", hasAudio)
        invoke.resolve(result)
      } catch (ex: Exception) {
        invoke.reject(ex.message ?: "failed to probe video")
      }
    }
  }

  // Runs the exact ffmpeg argument list Rust already built (via
  // `markit_video::build_ffmpeg_args` — same filter-graph/bitrate/audio
  // logic desktop's subprocess path uses) through FFmpegKit instead of
  // spawning a subprocess — Android's W^X hardening blocks executing any
  // binary an app stages into its own storage, confirmed on-device, so a
  // bundled ffmpeg binary isn't an option here the way it is on desktop.
  // `args` already ends with the output path; nothing else is appended.
  @Command
  fun watermarkVideo(invoke: Invoke) {
    executor.execute {
      try {
        val parsed = invoke.parseArgs(WatermarkVideoArgs::class.java)
        val durationMs = (parsed.durationSecs * 1000.0).coerceAtLeast(1.0)
        // FFmpegKit's statistics callback can report `time` jumping
        // backward in the same muxing scenario desktop's own progress
        // parsing documents (audio stream-copied alongside freshly
        // encoded video) — clamp to the highest fraction seen so far,
        // same fix, same reason.
        var highest = 0f
        // `executeWithArgumentsAsync` returns immediately — there's no
        // synchronous "wait for it" method on the session, so a
        // `CountDownLatch` released from the complete callback is what
        // actually blocks this (already background-executor) thread
        // until ffmpeg is done, before resolving/rejecting the invoke.
        val latch = java.util.concurrent.CountDownLatch(1)
        var finishedSession: com.arthenica.ffmpegkit.FFmpegSession? = null
        FFmpegKit.executeWithArgumentsAsync(
          parsed.args,
          { session ->
            finishedSession = session
            latch.countDown()
          },
          { },
          { stats ->
            val fraction = (stats.time / durationMs).toFloat().coerceIn(0f, 1f)
            highest = maxOf(highest, fraction)
            // `Channel.send` expects a `JSObject`, not a bare primitive —
            // see `mobile.rs`'s `on_message`, which reads this same key.
            parsed.progress.send(JSObject().apply { put("fraction", highest) })
          },
        )
        latch.await()
        val session = finishedSession ?: throw Exception("ffmpeg session never completed")
        if (!ReturnCode.isSuccess(session.returnCode)) {
          throw Exception("ffmpeg failed: ${session.allLogsAsString}")
        }
        invoke.resolve(JSObject())
      } catch (ex: Exception) {
        invoke.reject(ex.message ?: "failed to watermark video")
      }
    }
  }
}
