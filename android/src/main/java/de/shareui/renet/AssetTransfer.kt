package de.shareui.renet

import android.app.Activity
import android.content.ClipData
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.provider.OpenableColumns
import android.widget.Toast
import androidx.core.content.FileProvider
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream

internal object AssetTransfer {
	const val REQUEST_IMPORT_ASSETS: Int = 4107

	private val PNG_MAGIC: ByteArray = byteArrayOf(
		0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A
	)
	private val ZIP_MAGIC_LOCAL: ByteArray = byteArrayOf(0x50, 0x4B, 0x03, 0x04)
	private val ZIP_MAGIC_EMPTY: ByteArray = byteArrayOf(0x50, 0x4B, 0x05, 0x06)
	private val ZIP_MAGIC_SPANNED: ByteArray = byteArrayOf(0x50, 0x4B, 0x07, 0x08)
	private val WV_MAGIC: ByteArray = byteArrayOf(0x77, 0x76, 0x70, 0x6B)
	private val OGG_MAGIC: ByteArray = byteArrayOf(0x4F, 0x67, 0x67, 0x53)

	private data class ZipImportResult(val extracted: Int, val error: String)

	private val importing: AtomicBoolean = AtomicBoolean(false)
	private val importFinished: AtomicBoolean = AtomicBoolean(false)
	private val progressPermille: AtomicInteger = AtomicInteger(0)
	private val currentLabel: AtomicReference<String> = AtomicReference("")
	private val errorMessage: AtomicReference<String> = AtomicReference("")

	@Volatile
	private var pendingAssetDir: String = ""

	@Volatile
	private var pendingIsAudio: Boolean = false

	fun isImporting(): Boolean = importing.get()

	fun takeImported(): Boolean = importFinished.getAndSet(false)

	fun getProgressPermille(): Int = progressPermille.get()

	fun getLabel(): String = currentLabel.get()

	fun takeError(): String = errorMessage.getAndSet("")

	fun openImportPicker(activity: Activity, assetDir: String, isAudio: Boolean) {
		if (importing.get()) {
			return
		}
		pendingAssetDir = assetDir
		pendingIsAudio = isAudio

		val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
			addCategory(Intent.CATEGORY_OPENABLE)
			putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
			type = "*/*"
		}
		activity.runOnUiThread {
			try {
				activity.startActivityForResult(intent, REQUEST_IMPORT_ASSETS)
			} catch (_: Exception) {
				errorMessage.set(activity.getString(R.string.asset_import_picker_error))
				importFinished.set(true)
			}
		}
	}

	fun handleActivityResult(activity: Activity, resultCode: Int, data: Intent?) {
		if (resultCode != Activity.RESULT_OK || data == null) {
			return
		}
		val uris = collectUris(data)
		if (uris.isEmpty()) {
			return
		}
		val assetDir = pendingAssetDir
		val isAudio = pendingIsAudio
		val appContext = activity.applicationContext
		val baseDir = appContext.getExternalFilesDir(null)
		if (baseDir == null || assetDir.isEmpty()) {
			errorMessage.set(appContext.getString(R.string.asset_import_storage_error))
			importFinished.set(true)
			return
		}

		importing.set(true)
		importFinished.set(false)
		progressPermille.set(0)
		currentLabel.set("")
		errorMessage.set("")

		Thread {
			try {
				runImport(appContext, appContext.contentResolver, baseDir, assetDir, isAudio, uris)
			} catch (e: Exception) {
				errorMessage.set(e.message?.takeIf { it.isNotBlank() } ?: appContext.getString(R.string.asset_import_failed))
			} finally {
				progressPermille.set(1000)
				importing.set(false)
				importFinished.set(true)
			}
		}.start()
	}

	fun exportAsset(activity: Activity, sourcePath: String, displayName: String, isDir: Boolean) {
		val appContext = activity.applicationContext
		val baseDir = appContext.getExternalFilesDir(null) ?: return
		Thread {
			try {
				val src = resolvePath(baseDir, sourcePath)
				if (!src.exists()) {
					activity.runOnUiThread {
						Toast.makeText(
							appContext,
							appContext.getString(R.string.asset_export_failed, displayName),
							Toast.LENGTH_LONG
						).show()
					}
					return@Thread
				}
				val exportDir = File(appContext.cacheDir, "export")
				if (exportDir.exists()) {
					exportDir.deleteRecursively()
				}
				exportDir.mkdirs()

				val safeBase = sanitizeSegment(displayName, "asset")
				val outFile: File
				val mimeType: String
				if (isDir) {
					outFile = File(exportDir, "$safeBase.zip")
					zipDirectory(src, outFile)
					mimeType = "application/zip"
				} else {
					val ext = if (src.extension.isNotEmpty()) ".${src.extension}" else ".png"
					outFile = File(exportDir, "$safeBase$ext")
					src.copyTo(outFile, overwrite = true)
					mimeType = if (ext.equals(".png", ignoreCase = true)) "image/png" else "*/*"
				}

				val authority = "${appContext.packageName}.fileprovider"
				val uri = FileProvider.getUriForFile(appContext, authority, outFile)
				val sendIntent = Intent(Intent.ACTION_SEND).apply {
					type = mimeType
					putExtra(Intent.EXTRA_STREAM, uri)
					clipData = ClipData.newRawUri(displayName, uri)
					addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
				}
				val chooser = Intent.createChooser(sendIntent, displayName).apply {
					addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
				}
				activity.runOnUiThread {
					try {
						activity.startActivity(chooser)
					} catch (_: Exception) {
						Toast.makeText(
							appContext,
							appContext.getString(R.string.asset_export_failed, displayName),
							Toast.LENGTH_LONG
						).show()
					}
				}
			} catch (_: Exception) {
				activity.runOnUiThread {
					Toast.makeText(
						appContext,
						appContext.getString(R.string.asset_export_failed, displayName),
						Toast.LENGTH_LONG
					).show()
				}
			}
		}.start()
	}

	private fun collectUris(data: Intent): List<Uri> {
		val uris = ArrayList<Uri>()
		val clip = data.clipData
		if (clip != null) {
			for (i in 0 until clip.itemCount) {
				clip.getItemAt(i)?.uri?.let { uris.add(it) }
			}
		} else {
			data.data?.let { uris.add(it) }
		}
		return uris
	}

	private fun runImport(
		context: Context,
		resolver: ContentResolver,
		baseDir: File,
		assetDir: String,
		isAudio: Boolean,
		uris: List<Uri>
	) {
		val destRoot = File(baseDir, "user/assets/$assetDir")
		if (!destRoot.exists() && !destRoot.mkdirs()) {
			errorMessage.set(context.getString(R.string.asset_import_storage_error))
			return
		}

		val itemNames = uris.map { queryDisplayName(resolver, it) }
		val stepCounts = IntArray(uris.size)
		var totalSteps = 0
		for (i in uris.indices) {
			val name = itemNames[i]
			val steps = if (name.endsWith(".zip", ignoreCase = true)) {
				countZipEntries(resolver, uris[i]).coerceAtLeast(1)
			} else {
				1
			}
			stepCounts[i] = steps
			totalSteps += steps
		}
		if (totalSteps <= 0) {
			totalSteps = 1
		}

		var completedSteps = 0
		var firstError = ""
		val recordError = { msg: String ->
			if (firstError.isEmpty() && msg.isNotEmpty()) {
				firstError = msg
			}
		}

		for (i in uris.indices) {
			val uri = uris[i]
			val fileName = itemNames[i]
			currentLabel.set(fileName)

			if (fileName.endsWith(".zip", ignoreCase = true)) {
				when (isValidZipFile(resolver, uri)) {
					null -> {
						recordError(context.getString(R.string.asset_import_read_error, fileName))
						completedSteps += stepCounts[i]
						progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
					}
					false -> {
						recordError(context.getString(R.string.asset_import_invalid_zip, fileName))
						completedSteps += stepCounts[i]
						progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
					}
					true -> {
						val stem = fileName.substring(0, fileName.length - 4)
						val res = importZip(context, resolver, uri, fileName, destRoot, isAudio, stem) {
							completedSteps++
							progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
						}
						if (res.error.isNotEmpty()) {
							recordError(res.error)
						}
					}
				}
			} else if (!isAudio && fileName.endsWith(".png", ignoreCase = true)) {
				val err = importPng(context, resolver, uri, fileName, destRoot)
				if (err != null) {
					recordError(err)
				}
				completedSteps += stepCounts[i]
				progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
			} else {
				val header = try {
					resolver.openInputStream(uri)?.use { readHeader(it, 1) }
				} catch (_: Exception) {
					null
				}
				if (header == null) {
					recordError(context.getString(R.string.asset_import_read_error, fileName))
				} else {
					val resId = if (isAudio) {
						R.string.asset_import_unsupported_audio
					} else {
						R.string.asset_import_unsupported_texture
					}
					recordError(context.getString(resId, fileName))
				}
				completedSteps += stepCounts[i]
				progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
			}
		}

		if (firstError.isNotEmpty()) {
			errorMessage.set(firstError)
		}
	}

	private fun readHeader(input: InputStream, maxLen: Int): ByteArray {
		val buf = ByteArray(maxLen)
		var total = 0
		while (total < maxLen) {
			val n = input.read(buf, total, maxLen - total)
			if (n <= 0) {
				break
			}
			total += n
		}
		return if (total == maxLen) buf else buf.copyOf(total)
	}

	private fun matchesMagic(header: ByteArray, magic: ByteArray): Boolean {
		if (header.size < magic.size) {
			return false
		}
		for (i in magic.indices) {
			if (header[i] != magic[i]) {
				return false
			}
		}
		return true
	}

	private fun isZipMagic(header: ByteArray): Boolean {
		return matchesMagic(header, ZIP_MAGIC_LOCAL) ||
			matchesMagic(header, ZIP_MAGIC_EMPTY) ||
			matchesMagic(header, ZIP_MAGIC_SPANNED)
	}

	private fun isValidZipFile(resolver: ContentResolver, uri: Uri): Boolean? {
		return try {
			val stream = resolver.openInputStream(uri) ?: return null
			stream.use { input ->
				val header = readHeader(input, 4)
				isZipMagic(header)
			}
		} catch (_: Exception) {
			null
		}
	}

	private fun importPng(
		context: Context,
		resolver: ContentResolver,
		uri: Uri,
		fileName: String,
		destRoot: File
	): String? {
		val stem = sanitizeAssetName(fileName.substring(0, fileName.length - 4), "custom")
		val outFile = File(destRoot, "$stem.png")
		return try {
			val stream = resolver.openInputStream(uri)
				?: return context.getString(R.string.asset_import_read_error, fileName)
			stream.use { input ->
				val header = readHeader(input, PNG_MAGIC.size)
				if (!matchesMagic(header, PNG_MAGIC)) {
					return context.getString(R.string.asset_import_invalid_png, fileName)
				}
				try {
					FileOutputStream(outFile).use { output ->
						output.write(header)
						input.copyTo(output)
					}
				} catch (e: IOException) {
					outFile.delete()
					throw e
				}
			}
			null
		} catch (_: Exception) {
			outFile.delete()
			context.getString(R.string.asset_import_read_error, fileName)
		}
	}

	private fun expectedZipEntryMagic(relPath: String, isAudio: Boolean): ByteArray? {
		return if (isAudio) {
			when {
				relPath.endsWith(".wv", ignoreCase = true) -> WV_MAGIC
				relPath.endsWith(".opus", ignoreCase = true) -> OGG_MAGIC
				else -> null
			}
		} else {
			if (relPath.endsWith(".png", ignoreCase = true)) PNG_MAGIC else null
		}
	}

	private fun countZipEntries(resolver: ContentResolver, uri: Uri): Int {
		var count = 0
		try {
			resolver.openInputStream(uri)?.use { raw ->
				ZipInputStream(BufferedInputStream(raw)).use { zip ->
					var entry: ZipEntry? = zip.nextEntry
					while (entry != null) {
						if (!entry.isDirectory && !isIgnoredZipEntry(entry.name)) {
							count++
						}
						zip.closeEntry()
						entry = zip.nextEntry
					}
				}
			}
		} catch (_: Exception) {
			return 1
		}
		return count
	}

	private fun importZip(
		context: Context,
		resolver: ContentResolver,
		uri: Uri,
		fileName: String,
		destRoot: File,
		isAudio: Boolean,
		archiveStem: String,
		onEntryDone: () -> Unit
	): ZipImportResult {
		val entryPaths = ArrayList<String>()
		var sawUnsupportedOrInvalid = false
		try {
			val stream = resolver.openInputStream(uri)
				?: return ZipImportResult(0, context.getString(R.string.asset_import_read_error, fileName))
			stream.use { raw ->
				ZipInputStream(BufferedInputStream(raw)).use { zip ->
					var entry: ZipEntry? = zip.nextEntry
					while (entry != null) {
						if (!entry.isDirectory && !isIgnoredZipEntry(entry.name)) {
							val norm = normalizeZipEntry(entry.name)
							if (norm != null) {
								if (expectedZipEntryMagic(norm, isAudio) != null) {
									entryPaths.add(norm)
								} else {
									sawUnsupportedOrInvalid = true
								}
							}
						}
						zip.closeEntry()
						entry = zip.nextEntry
					}
				}
			}
		} catch (_: Exception) {
			return ZipImportResult(0, context.getString(R.string.asset_import_invalid_zip, fileName))
		}
		if (entryPaths.isEmpty()) {
			val err = if (sawUnsupportedOrInvalid) {
				val resId = if (isAudio) {
					R.string.asset_import_invalid_audio_zip_entry
				} else {
					R.string.asset_import_invalid_texture_zip_entry
				}
				context.getString(resId, fileName)
			} else {
				context.getString(R.string.asset_import_archive_empty, fileName)
			}
			return ZipImportResult(0, err)
		}

		val (folderName, stripPrefix) = resolveZipFolderAndPrefix(entryPaths, archiveStem)
		val targetDir = File(destRoot, folderName)
		val targetDirExisted = targetDir.exists()
		val targetCanonical = targetDir.canonicalPath + File.separator

		var extracted = 0
		try {
			val stream = resolver.openInputStream(uri)
				?: return ZipImportResult(0, context.getString(R.string.asset_import_read_error, fileName))
			stream.use { raw ->
				ZipInputStream(BufferedInputStream(raw)).use { zip ->
					var entry: ZipEntry? = zip.nextEntry
					while (entry != null) {
						if (!entry.isDirectory && !isIgnoredZipEntry(entry.name)) {
							val norm = normalizeZipEntry(entry.name)
							if (norm != null) {
								val magic = expectedZipEntryMagic(norm, isAudio)
								val rel = if (stripPrefix.isNotEmpty() && norm.startsWith(stripPrefix)) {
									norm.substring(stripPrefix.length)
								} else {
									norm
								}
								if (magic == null) {
									sawUnsupportedOrInvalid = true
								} else if (rel.isNotEmpty()) {
									val outFile = File(targetDir, rel)
									if (outFile.canonicalPath.startsWith(targetCanonical)) {
										val header = readHeader(zip, magic.size)
										if (!matchesMagic(header, magic)) {
											sawUnsupportedOrInvalid = true
										} else {
											if (!targetDir.exists()) {
												targetDir.mkdirs()
											}
											outFile.parentFile?.mkdirs()
											currentLabel.set(outFile.name)
											try {
												FileOutputStream(outFile).use { output ->
													output.write(header)
													zip.copyTo(output)
												}
												extracted++
											} catch (e: IOException) {
												outFile.delete()
												throw e
											}
										}
									}
								}
							}
							onEntryDone()
						}
						zip.closeEntry()
						entry = zip.nextEntry
					}
				}
			}
		} catch (_: Exception) {
			if (extracted == 0 && !targetDirExisted && targetDir.exists()) {
				targetDir.deleteRecursively()
			}
			return ZipImportResult(extracted, context.getString(R.string.asset_import_invalid_zip, fileName))
		}

		if (extracted == 0 && !targetDirExisted && targetDir.exists()) {
			targetDir.deleteRecursively()
		}
		val err = if (sawUnsupportedOrInvalid) {
			val resId = if (isAudio) {
				R.string.asset_import_invalid_audio_zip_entry
			} else {
				R.string.asset_import_invalid_texture_zip_entry
			}
			context.getString(resId, fileName)
		} else if (extracted == 0) {
			context.getString(R.string.asset_import_archive_empty, fileName)
		} else {
			""
		}
		return ZipImportResult(extracted, err)
	}

	private fun resolveZipFolderAndPrefix(entryPaths: List<String>, archiveStem: String): Pair<String, String> {
		var commonTop: String? = null
		var allHaveTop = true
		for (p in entryPaths) {
			val slash = p.indexOf('/')
			if (slash <= 0) {
				allHaveTop = false
				break
			}
			val top = p.substring(0, slash)
			if (commonTop == null) {
				commonTop = top
			} else if (commonTop != top) {
				allHaveTop = false
				break
			}
		}
		return if (allHaveTop && commonTop != null) {
			val safeFolder = sanitizeAssetName(commonTop, sanitizeAssetName(archiveStem, "pack"))
			Pair(safeFolder, "$commonTop/")
		} else {
			val safeFolder = sanitizeAssetName(archiveStem, "pack")
			Pair(safeFolder, "")
		}
	}

	private fun isIgnoredZipEntry(rawName: String): Boolean {
		val norm = rawName.replace('\\', '/').trimStart('/')
		return norm.startsWith("__MACOSX/") || norm.endsWith("/.DS_Store") || norm == ".DS_Store"
	}

	private fun normalizeZipEntry(rawName: String): String? {
		val norm = rawName.replace('\\', '/').trimStart('/')
		if (norm.isEmpty()) {
			return null
		}
		val parts = norm.split('/')
		val cleaned = ArrayList<String>(parts.size)
		for (part in parts) {
			if (part.isEmpty() || part == ".") {
				continue
			}
			if (part == "..") {
				return null
			}
			cleaned.add(part)
		}
		return if (cleaned.isEmpty()) null else cleaned.joinToString("/")
	}

	private fun sanitizeAssetName(raw: String, fallback: String): String {
		val cleaned = sanitizeSegment(raw, fallback)
		return if (cleaned.equals("default", ignoreCase = true)) {
			"custom_default"
		} else {
			cleaned
		}
	}

	private fun sanitizeSegment(raw: String, fallback: String): String {
		val sb = StringBuilder()
		for (ch in raw) {
			if (ch != '/' && ch != '\\' && ch != '\u0000' && ch != ':') {
				sb.append(ch)
			}
		}
		val trimmed = sb.toString().trim().trim('.')
		return if (trimmed.isEmpty()) fallback else trimmed.take(48)
	}

	private fun queryDisplayName(resolver: ContentResolver, uri: Uri): String {
		var cursor: Cursor? = null
		try {
			cursor = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
			if (cursor != null && cursor.moveToFirst()) {
				val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
				if (idx >= 0) {
					val name = cursor.getString(idx)
					if (!name.isNullOrBlank()) {
						return name
					}
				}
			}
		} catch (_: Exception) {
		} finally {
			cursor?.close()
		}
		val seg = uri.lastPathSegment ?: "asset"
		val slash = seg.lastIndexOf('/')
		return if (slash >= 0 && slash + 1 < seg.length) seg.substring(slash + 1) else seg
	}

	private fun resolvePath(baseDir: File, path: String): File {
		val direct = File(path)
		return if (direct.isAbsolute) direct else File(baseDir, path)
	}

	private fun zipDirectory(srcDir: File, outZip: File) {
		ZipOutputStream(BufferedOutputStream(FileOutputStream(outZip))).use { zip ->
			val baseLen = srcDir.canonicalPath.length + 1
			fun addRec(dir: File) {
				val children = dir.listFiles() ?: return
				for (child in children) {
					if (child.isDirectory) {
						addRec(child)
					} else if (child.isFile) {
						val rel = child.canonicalPath.substring(baseLen).replace(File.separatorChar, '/')
						zip.putNextEntry(ZipEntry(rel))
						FileInputStream(child).use { input ->
							input.copyTo(zip)
						}
						zip.closeEntry()
					}
				}
			}
			addRec(srcDir)
		}
	}
}
