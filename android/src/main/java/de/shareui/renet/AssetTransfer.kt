package de.shareui.renet

import android.app.Activity
import android.content.ClipData
import android.content.ContentResolver
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.provider.OpenableColumns
import androidx.core.content.FileProvider
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream

internal object AssetTransfer {
	const val REQUEST_IMPORT_ASSETS: Int = 4107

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
			} catch (e: Exception) {
				errorMessage.set(e.message ?: "Failed to open file picker")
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
			errorMessage.set("External files directory is unavailable")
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
				runImport(appContext.contentResolver, baseDir, assetDir, isAudio, uris)
			} catch (e: Exception) {
				errorMessage.set(e.message ?: "Import failed")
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
					activity.startActivity(chooser)
				}
			} catch (_: Exception) {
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
		resolver: ContentResolver,
		baseDir: File,
		assetDir: String,
		isAudio: Boolean,
		uris: List<Uri>
	) {
		val destRoot = File(baseDir, "user/assets/$assetDir")
		destRoot.mkdirs()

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
		var importedAny = false
		var firstError = ""

		for (i in uris.indices) {
			val uri = uris[i]
			val fileName = itemNames[i]
			currentLabel.set(fileName)

			if (fileName.endsWith(".zip", ignoreCase = true)) {
				val stem = fileName.substring(0, fileName.length - 4)
				val extracted = importZip(resolver, uri, destRoot, stem) {
					completedSteps++
					progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
				}
				if (extracted > 0) {
					importedAny = true
				} else if (firstError.isEmpty()) {
					firstError = "Archive '$fileName' contains no valid files"
				}
			} else if (!isAudio && fileName.endsWith(".png", ignoreCase = true)) {
				val stem = sanitizeAssetName(fileName.substring(0, fileName.length - 4), "custom")
				val outFile = File(destRoot, "$stem.png")
				resolver.openInputStream(uri)?.use { input ->
					FileOutputStream(outFile).use { output ->
						input.copyTo(output)
					}
				}
				importedAny = true
				completedSteps += stepCounts[i]
				progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
			} else {
				if (firstError.isEmpty()) {
					firstError = if (isAudio) {
						"Expected a .zip archive for audio pack"
					} else {
						"Unsupported file '$fileName' (expected .png or .zip)"
					}
				}
				completedSteps += stepCounts[i]
				progressPermille.set(((completedSteps * 1000L) / totalSteps).toInt().coerceIn(0, 999))
			}
		}

		if (!importedAny && firstError.isNotEmpty()) {
			errorMessage.set(firstError)
		}
	}

	private fun countZipEntries(resolver: ContentResolver, uri: Uri): Int {
		var count = 0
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
		return count
	}

	private fun importZip(
		resolver: ContentResolver,
		uri: Uri,
		destRoot: File,
		archiveStem: String,
		onEntryDone: () -> Unit
	): Int {
		val entryPaths = ArrayList<String>()
		resolver.openInputStream(uri)?.use { raw ->
			ZipInputStream(BufferedInputStream(raw)).use { zip ->
				var entry: ZipEntry? = zip.nextEntry
				while (entry != null) {
					if (!entry.isDirectory && !isIgnoredZipEntry(entry.name)) {
						normalizeZipEntry(entry.name)?.let { entryPaths.add(it) }
					}
					zip.closeEntry()
					entry = zip.nextEntry
				}
			}
		}
		if (entryPaths.isEmpty()) {
			return 0
		}

		val (folderName, stripPrefix) = resolveZipFolderAndPrefix(entryPaths, archiveStem)
		val targetDir = File(destRoot, folderName)
		targetDir.mkdirs()
		val targetCanonical = targetDir.canonicalPath + File.separator

		var extracted = 0
		resolver.openInputStream(uri)?.use { raw ->
			ZipInputStream(BufferedInputStream(raw)).use { zip ->
				var entry: ZipEntry? = zip.nextEntry
				while (entry != null) {
					if (!entry.isDirectory && !isIgnoredZipEntry(entry.name)) {
						val norm = normalizeZipEntry(entry.name)
						if (norm != null) {
							val rel = if (stripPrefix.isNotEmpty() && norm.startsWith(stripPrefix)) {
								norm.substring(stripPrefix.length)
							} else {
								norm
							}
							if (rel.isNotEmpty()) {
								val outFile = File(targetDir, rel)
								if (outFile.canonicalPath.startsWith(targetCanonical)) {
									outFile.parentFile?.mkdirs()
									currentLabel.set(outFile.name)
									FileOutputStream(outFile).use { output ->
										zip.copyTo(output)
									}
									extracted++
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
		return extracted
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
